//! Auto-open chat sidebar on game start.
//!
//! Waits for `ChatManager.LocalAllianceSyncedEventHandler` before opening. The alliance sync arrives a few seconds
//! after the chat preview is shown, and a sidebar opened earlier stays bound to the cached alliance history until the
//! player switches tabs. Players without an alliance never receive the sync, so [`FALLBACK_TIMEOUT`] after
//! `AboutToShow` opens the sidebar anyway.
//!
//! Hooks:
//! - `UIFrameManager.OnEnable` captures the manager instance for sidebar resize.
//! - `ChatPreviewController.AboutToShow` captures the controller for the click simulation.
//! - `ChatPreviewController.Update` checks the open conditions each frame.
//! - `ChatManager.LocalAllianceSyncedEventHandler` marks the alliance chat as ready.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};

use log::debug;

use crate::hook::safety::HookInfo;
use crate::hooks::tracker;
use crate::il2cpp::api::Il2CppApi;
use crate::il2cpp::compatibility;
use crate::il2cpp::compatibility_manifest as manifest;
use crate::il2cpp::{invoke, resolver, types::*};

// ---- Constants ------------------------------------------------------------

/// Dynamically resolved offset of `_focusedPanel` (ChatChannelCategory, i32) on ChatPreviewController.
static OFFSET_FOCUSED_PANEL: AtomicUsize = AtomicUsize::new(0);

/// `ChatChannelCategory.Alliance` — the default tab for auto-open.
const TAB_ALLIANCE: i32 = 2;

/// Fallback width when GetMaxSideFrameWidth is not available.
/// Intentionally larger than any screen, so the game clamps it to its actual maximum.
const FALLBACK_WIDTH: f32 = 2000.0;

/// Fallback timeout after `AboutToShow`. If the alliance sync never fires (no alliance, chat server unreachable),
/// the sidebar opens after this delay.
const FALLBACK_TIMEOUT: Duration = Duration::from_secs(10);

// ---- State ----------------------------------------------------------------

/// Tracked UIFrameManager instance (set by the OnEnable hook).
/// FIXME: This cached UI object is used later for live restore/resize. Add lifecycle clearing or replace it with
/// a current-instance lookup if the dump exposes one.
static FRAME_MGR: AtomicPtr<Il2CppObject> = AtomicPtr::new(std::ptr::null_mut());

/// Tracked ChatPreviewController instance (set by the AboutToShow hook).
/// FIXME: This cached UI object is used later for live restore. Add lifecycle clearing or replace it with a
/// current-instance lookup if the dump exposes one.
static CHAT_PREVIEW: AtomicPtr<Il2CppObject> = AtomicPtr::new(std::ptr::null_mut());

/// Resolved method info for `ChatPreviewController.OnSidePanelButtonClicked()`.
static CLICK_FN: AtomicPtr<MethodInfo> = AtomicPtr::new(std::ptr::null_mut());

/// Resolved method info for `UIFrameManager.ResizeSideFrame(float)`.
static RESIZE_FN: AtomicPtr<MethodInfo> = AtomicPtr::new(std::ptr::null_mut());

/// Resolved method info for `UIFrameManager.GetMaxSideFrameWidth() -> float`.
static MAX_WIDTH_FN: AtomicPtr<MethodInfo> = AtomicPtr::new(std::ptr::null_mut());

/// Original function pointer for `UIFrameManager.OnEnable()`.
static ORIG_MGR_ENABLE: AtomicPtr<()> = AtomicPtr::new(std::ptr::null_mut());

/// Original function pointer for `ChatPreviewController.AboutToShow()`.
static ORIG_CHAT_SHOW: AtomicPtr<()> = AtomicPtr::new(std::ptr::null_mut());

/// Original function pointer for `ChatPreviewController.Update()`.
static ORIG_CHAT_UPDATE: AtomicPtr<()> = AtomicPtr::new(std::ptr::null_mut());

/// Original function pointer for `ChatManager.LocalAllianceSyncedEventHandler(AllianceProfile)`.
static ORIG_ALLIANCE_SYNCED: AtomicPtr<()> = AtomicPtr::new(std::ptr::null_mut());

/// Whether restore has been attempted (prevents double restore).
static RESTORED: AtomicBool = AtomicBool::new(false);

/// Whether `ChatManager.LocalAllianceSyncedEventHandler` has fired since game start.
static ALLIANCE_SYNCED: AtomicBool = AtomicBool::new(false);

/// The instant when `AboutToShow` first fired. Used as [`FALLBACK_TIMEOUT`] baseline.
static ABOUT_TO_SHOW_TIME: Mutex<Option<Instant>> = Mutex::new(None);

/// Whether the ChatPreviewController AboutToShow hook has been logged at least once.
static CHAT_SHOW_LOGGED: AtomicBool = AtomicBool::new(false);

/// Latest auto-open setting, updated from the main-thread settings executor.
static AUTO_OPEN_SIDEBAR: AtomicBool = AtomicBool::new(false);

/// Per-hook error tracking and deactivation state.
static HOOK_INFO: HookInfo = HookInfo::new("ChatFrame");

// ---- Type aliases ---------------------------------------------------------

type VoidFn = unsafe extern "C" fn(*mut Il2CppObject);
type ObjectArgFn = unsafe extern "C" fn(*mut Il2CppObject, *mut Il2CppObject, *const MethodInfo);

// ---- Hooks ----------------------------------------------------------------

/// Hook for `UIFrameManager.OnEnable()`.
///
/// Captures the UIFrameManager instance for later use by [`try_restore`].
/// UIFrameManager has no Awake/OnDestroy, so OnEnable is the lifecycle entry point.
extern "C" fn hook_mgr_enable(this: *mut Il2CppObject) {
    let orig_ptr = ORIG_MGR_ENABLE.load(Relaxed);
    if !orig_ptr.is_null() {
        let original: VoidFn = unsafe { std::mem::transmute(orig_ptr) };
        unsafe { original(this) };
    }

    HOOK_INFO.run(|| {
        FRAME_MGR.store(this, Relaxed);
        debug!(target: "ChatFrame", "UIFrameManager instance captured");
        try_restore();
    });
}

/// Hook for `ChatPreviewController.AboutToShow()`.
///
/// Captures the ChatPreviewController instance. The actual auto-open is triggered by [`hook_chat_update`] once the
/// alliance sync has arrived or [`FALLBACK_TIMEOUT`] has elapsed.
extern "C" fn hook_chat_about_to_show(this: *mut Il2CppObject) {
    let orig_ptr = ORIG_CHAT_SHOW.load(Relaxed);
    if !orig_ptr.is_null() {
        let original: VoidFn = unsafe { std::mem::transmute(orig_ptr) };
        unsafe { original(this) };
    }

    HOOK_INFO.run(|| {
        CHAT_PREVIEW.store(this, Relaxed);
        if !CHAT_SHOW_LOGGED.swap(true, Relaxed) {
            if let Ok(mut guard) = ABOUT_TO_SHOW_TIME.lock() {
                *guard = Some(Instant::now());
            }
            debug!(target: "ChatFrame", "ChatPreviewController ready (AboutToShow)");
        }
    });
}

/// Hook for `ChatPreviewController.Update()`.
///
/// Runs each frame on the main thread and triggers the auto-open once its conditions are met. After [`RESTORED`] is
/// set, the check is a single atomic load.
extern "C" fn hook_chat_update(this: *mut Il2CppObject) {
    if !RESTORED.load(Relaxed) {
        HOOK_INFO.run(try_restore);
    }

    let orig_ptr = ORIG_CHAT_UPDATE.load(Relaxed);
    if !orig_ptr.is_null() {
        let original: VoidFn = unsafe { std::mem::transmute(orig_ptr) };
        unsafe { original(this) };
    }
}

/// Hook for `ChatManager.LocalAllianceSyncedEventHandler(AllianceProfile)`.
///
/// Marks the alliance chat as ready. The auto-open itself runs in [`hook_chat_update`], which is guaranteed to be on
/// the main thread.
extern "C" fn hook_alliance_synced(this: *mut Il2CppObject, profile: *mut Il2CppObject, method: *const MethodInfo) {
    let orig_ptr = ORIG_ALLIANCE_SYNCED.load(Relaxed);
    if !orig_ptr.is_null() {
        let original: ObjectArgFn = unsafe { std::mem::transmute(orig_ptr) };
        unsafe { original(this, profile, method) };
    }

    HOOK_INFO.run(|| {
        if !ALLIANCE_SYNCED.swap(true, Relaxed) {
            debug!(target: "ChatFrame", "Alliance synced (restored={})", RESTORED.load(Relaxed));
        }
    });
}

// ---- Restore --------------------------------------------------------------

pub(crate) fn on_settings_synced_value(auto_open_sidebar: bool) {
    AUTO_OPEN_SIDEBAR.store(auto_open_sidebar, Relaxed);
    HOOK_INFO.run(try_restore);
}

/// Attempt to auto-open the chat sidebar.
///
/// Checks four conditions:
/// - UIFrameManager instance captured
/// - ChatPreviewController instance captured
/// - Alliance chat synced, OR [`FALLBACK_TIMEOUT`] elapsed since `AboutToShow` (no alliance, no sync)
/// - auto-open sidebar setting enabled
///
/// On success, triggers `OnSidePanelButtonClicked` to open the chat through the game's normal flow, then calls
/// `ResizeSideFrame` directly on the captured `UIFrameManager` instance to maximize the width.
fn try_restore() {
    if RESTORED.load(Relaxed) {
        return;
    }
    if CHAT_PREVIEW.load(Relaxed).is_null() {
        return;
    }
    if FRAME_MGR.load(Relaxed).is_null() {
        return;
    }
    let fallback_expired = ABOUT_TO_SHOW_TIME
        .lock()
        .ok()
        .and_then(|guard| *guard)
        .is_some_and(|t| t.elapsed() >= FALLBACK_TIMEOUT);
    if !ALLIANCE_SYNCED.load(Relaxed) && !fallback_expired {
        return;
    }
    if !AUTO_OPEN_SIDEBAR.load(Relaxed) {
        debug!(target: "ChatFrame", "try_restore: all ready, waiting for settings sync");
        return;
    }

    RESTORED.store(true, Relaxed);

    let click_ptr = CLICK_FN.load(Relaxed);
    if click_ptr.is_null() {
        debug!(target: "ChatFrame", "Auto-open skipped: OnSidePanelButtonClicked not resolved");
        return;
    }

    // Set _focusedPanel to Alliance (ChatChannelCategory = 2) before the click,
    // so the sidebar opens on the Alliance chat like a manual button press would.
    let chat = CHAT_PREVIEW.load(Relaxed);
    let panel_offset = OFFSET_FOCUSED_PANEL.load(Relaxed);
    if panel_offset == 0 {
        debug!(target: "ChatFrame", "Auto-open skipped: _focusedPanel offset not resolved");
        return;
    }
    // FIXME: Direct field write into ChatPreviewController. Check the dump for a stable tab-selection API before
    // keeping this as the long-term implementation.
    unsafe {
        let ptr = (chat as *mut u8).add(panel_offset) as *mut i32;
        ptr.write(TAB_ALLIANCE);
    }

    invoke::void(click_ptr, chat, "ChatPreviewController.OnSidePanelButtonClicked");
    debug!(target: "ChatFrame", "Auto-opened chat sidebar (Alliance tab)");

    // Resize directly on the captured UIFrameManager instance.
    let mgr = FRAME_MGR.load(Relaxed);
    let resize_ptr = RESIZE_FN.load(Relaxed);
    if !resize_ptr.is_null() {
        let width = get_max_width(mgr);
        invoke::void_f32(resize_ptr, mgr, width, "UIFrameManager.ResizeSideFrame");
        debug!(target: "ChatFrame", "Applied sidebar width: {width:.0}");
    }
}

/// Query the game for the maximum sidebar width, falling back to [`FALLBACK_WIDTH`].
fn get_max_width(mgr: *mut Il2CppObject) -> f32 {
    let ptr = MAX_WIDTH_FN.load(Relaxed);
    if ptr.is_null() {
        return FALLBACK_WIDTH;
    }
    let width = invoke::f32(ptr, mgr, "UIFrameManager.GetMaxSideFrameWidth").unwrap_or(FALLBACK_WIDTH);
    if width > 0.0 { width } else { FALLBACK_WIDTH }
}

// ---- Installation ---------------------------------------------------------

/// Helper to resolve a method pointer, install a hook, and store the original.
fn install_hook(api: &Il2CppApi, class: *mut Il2CppClass, name: &str, hook_fn: *const (), original: &AtomicPtr<()>) {
    tracker::install_resolved_hook_if_missing(api, class, name, 0, name, hook_fn, original);
}

/// Install chat sidebar hooks.
///
/// Hooks `ChatManager.LocalAllianceSyncedEventHandler` first. Without the sync signal the auto-open would fall back to
/// the timeout and could bind the sidebar to stale history, so a failure here installs none of the other hooks.
/// Then hooks `UIFrameManager.OnEnable` to capture the manager instance and resolves `ResizeSideFrame` as a callable
/// function. On `ChatPreviewController`, hooks `AboutToShow` to capture the instance, hooks `Update` for the open
/// check, and resolves `OnSidePanelButtonClicked`.
pub fn install(api: &Il2CppApi) {
    if !compatibility::is_enabled(manifest::CHAT_FRAME) {
        return;
    }

    // ---- ChatManager ----
    let Some(chat_manager_class) = resolver::resolve_class(api, "Assembly-CSharp", "Digit.Prime.Chat", "ChatManager")
    else {
        log::warn!(target: "ChatFrame", "ChatManager not found, chat auto-open disabled");
        return;
    };

    if !tracker::install_resolved_hook_if_missing(
        api,
        chat_manager_class,
        "LocalAllianceSyncedEventHandler",
        1,
        "LocalAllianceSyncedEventHandler",
        hook_alliance_synced as *const (),
        &ORIG_ALLIANCE_SYNCED,
    ) {
        log::warn!(target: "ChatFrame", "Alliance sync hook unavailable, chat auto-open disabled");
        return;
    }

    // ---- UIFrameManager ----
    let Some(frame_mgr_class) = resolver::resolve_class(api, "Assembly-CSharp", "Digit.Client.UI", "UIFrameManager")
    else {
        log::warn!(target: "ChatFrame", "UIFrameManager not found");
        return;
    };

    install_hook(api, frame_mgr_class, "OnEnable", hook_mgr_enable as *const (), &ORIG_MGR_ENABLE);

    // Resolve ResizeSideFrame and GetMaxSideFrameWidth (called during restore, not hooked).
    if RESIZE_FN.load(Relaxed).is_null() {
        resolver::resolve_method_into(api, frame_mgr_class, "ResizeSideFrame", 1, &RESIZE_FN);
    }
    if MAX_WIDTH_FN.load(Relaxed).is_null() {
        resolver::resolve_method_into(api, frame_mgr_class, "GetMaxSideFrameWidth", 0, &MAX_WIDTH_FN);
    }

    // ---- ChatPreviewController ----
    let Some(chat_class) = resolver::resolve_class(api, "Assembly-CSharp", "Digit.Prime.Chat", "ChatPreviewController")
    else {
        log::warn!(target: "ChatFrame", "ChatPreviewController not found");
        return;
    };

    if OFFSET_FOCUSED_PANEL.load(Relaxed) == 0 {
        resolver::resolve_field_offset_into(api, chat_class, "_focusedPanel", &OFFSET_FOCUSED_PANEL);
    }

    install_hook(
        api,
        chat_class,
        "AboutToShow",
        hook_chat_about_to_show as *const (),
        &ORIG_CHAT_SHOW,
    );

    install_hook(api, chat_class, "Update", hook_chat_update as *const (), &ORIG_CHAT_UPDATE);

    // Resolve OnSidePanelButtonClicked (called during restore, not hooked).
    if CLICK_FN.load(Relaxed).is_null() {
        resolver::resolve_method_into(api, chat_class, "OnSidePanelButtonClicked", 0, &CLICK_FN);
    }
}
