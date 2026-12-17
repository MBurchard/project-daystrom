use std::panic::AssertUnwindSafe;
use std::sync::atomic::{AtomicPtr, Ordering::Relaxed};

use log::{debug, info, warn};

use crate::hook::safety::HookInfo;
use crate::hooks::tracker;
use crate::il2cpp::api::Il2CppApi;
use crate::il2cpp::compatibility;
use crate::il2cpp::compatibility_manifest as manifest;
use crate::il2cpp::resolver;
use crate::il2cpp::types::*;
use crate::profile_store::{self, PrefString};

// ---- Original function pointers -------------------------------------------

// String
static ORIGINAL_SET_STRING: AtomicPtr<()> = AtomicPtr::new(std::ptr::null_mut());
static ORIGINAL_GET_STRING_2: AtomicPtr<()> = AtomicPtr::new(std::ptr::null_mut());
static ORIGINAL_GET_STRING_1: AtomicPtr<()> = AtomicPtr::new(std::ptr::null_mut());
// Int
static ORIGINAL_SET_INT: AtomicPtr<()> = AtomicPtr::new(std::ptr::null_mut());
static ORIGINAL_GET_INT: AtomicPtr<()> = AtomicPtr::new(std::ptr::null_mut());
// Float
static ORIGINAL_SET_FLOAT: AtomicPtr<()> = AtomicPtr::new(std::ptr::null_mut());
static ORIGINAL_GET_FLOAT: AtomicPtr<()> = AtomicPtr::new(std::ptr::null_mut());
// HasKey / DeleteKey
static ORIGINAL_HAS_KEY: AtomicPtr<()> = AtomicPtr::new(std::ptr::null_mut());
static ORIGINAL_DELETE_KEY: AtomicPtr<()> = AtomicPtr::new(std::ptr::null_mut());

// ---- Hook safety tracking -------------------------------------------------

static HOOK_SET: HookInfo = HookInfo::new("PlayerPrefs.SetString");
static HOOK_GET2: HookInfo = HookInfo::new("PlayerPrefs.GetString/2");
static HOOK_GET1: HookInfo = HookInfo::new("PlayerPrefs.GetString/1");
static HOOK_SET_INT: HookInfo = HookInfo::new("PlayerPrefs.SetInt");
static HOOK_GET_INT: HookInfo = HookInfo::new("PlayerPrefs.GetInt");
static HOOK_SET_FLOAT: HookInfo = HookInfo::new("PlayerPrefs.SetFloat");
static HOOK_GET_FLOAT: HookInfo = HookInfo::new("PlayerPrefs.GetFloat");
static HOOK_HAS_KEY: HookInfo = HookInfo::new("PlayerPrefs.HasKey");
static HOOK_DELETE_KEY: HookInfo = HookInfo::new("PlayerPrefs.DeleteKey");

// ---- HasKey suppress list --------------------------------------------------
//
// Keys that the game polls repeatedly but never exist. Suppressing the debug
// log for these avoids noise without changing behaviour.

/// Exact keys to suppress.
const HASKEY_SUPPRESS: &[&str] = &[
    "IsFirstTimeInNewbiesChat",
    "NX01/NX01OngoingTutorialFlag",
    "StarbaseDamageSeen",
    "account_local_data",
    "auto_speedup_confirm_menu_popup_key",
    "chat_forcelandscape",
    "completed_missions_count_for_permission_dialog",
    "hailing_frequencies_no_items_message_next_show_time",
    "hailing_frequencies_send_receive_enabled",
    "hailing_frequencies_show_popup_on_tap_and_hold",
    "initial_experience_completed",
    "intro_video_seen",
    "loading_screen_tips_key",
    "locale_debug_mode",
    "mission/away_team_unlock",
    "mission/daily_goals_unlock",
    "mission/holodeck",
    "DCE_LAST_EVENT_KEY",
    "GalaxyMiningToggleInfoSeen",
    "MM_daily_milestone_time",
    "MiningPVPWarning",
    "reported_players",
    "visit_galaxy_first_time",
    "slide_show_seen",
    "rtc_proxy",
    "shop/artifact_unlock",
    "shop/away_team_unlock",
    "shop/consumable_unlock",
    "shop/territory_unlock",
];

/// Key prefixes to suppress (without uid).
const HASKEY_SUPPRESS_PREFIX: &[&str] = &[
    "Fleet/",
    "FleetCommander/",
    "HailingFrequencies/",
    "Minigames/",
    "Playgami.",
    "PlcPopupBundleKeyPrefix_",
    "QualityManager/",
    "options/",
    "research/",
    "SP.",
    "ToastInventoryObserver_",
    "retry_",
    "factions_",
    "hud_unlock/",
];

/// Returns `true` if the HASKEY MISS log should be suppressed for this key.
///
/// Checks both the raw key and, for uid-prefixed keys (`{uid}:suffix`),
/// the suffix after the colon.
fn haskey_suppressed(key: &str) -> bool {
    is_suppressed(key) || key.split_once(':').is_some_and(|(_, suffix)| is_suppressed(suffix))
}

fn is_suppressed(key: &str) -> bool {
    HASKEY_SUPPRESS.contains(&key) || HASKEY_SUPPRESS_PREFIX.iter().any(|&p| key.starts_with(p))
}

// ---- Log helpers ----------------------------------------------------------

/// Maximum length for string values in log output. Longer values are truncated with an ellipsis.
const LOG_VALUE_MAX_LEN: usize = 80;

/// Truncate a string value for log output, appending "..." if it exceeds [`LOG_VALUE_MAX_LEN`].
///
/// Truncates at a valid UTF-8 character boundary to avoid panics on multibyte characters.
fn truncate_value(s: &str) -> std::borrow::Cow<'_, str> {
    if s.len() <= LOG_VALUE_MAX_LEN {
        std::borrow::Cow::Borrowed(s)
    } else {
        // Find the last char boundary at or before LOG_VALUE_MAX_LEN.
        let end = s.floor_char_boundary(LOG_VALUE_MAX_LEN);
        std::borrow::Cow::Owned(format!("{}...", &s[..end]))
    }
}

/// Prepare a string value for log output: credentials are masked, everything else is truncated.
fn log_value(value: &PrefString) -> String {
    match value {
        PrefString::Plain(plain) => truncate_value(plain).into_owned(),
        PrefString::Secret(secret) => secret.to_string(),
    }
}

// ---- Set-hook dispatch helper ---------------------------------------------

/// Dispatch the result of a `catch_unwind` in a PlayerPrefs set hook.
///
/// If the key was routed (`Ok(true)`), the value is already stored and the original is not called.
/// If unrouted (`Ok(false)`), the original is called to persist via plist/Registry.
/// On panic (`Err`), the error is recorded and the original is called as fallback to prevent data loss.
fn dispatch_set(result: std::thread::Result<bool>, hook: &HookInfo, call_original: impl FnOnce()) {
    match result {
        Ok(true) => {}
        Ok(false) => call_original(),
        Err(_) => {
            hook.record_error();
            call_original();
        }
    }
}

// ---- IL2CPP function signatures -------------------------------------------
//
// Static C# methods have no `this` pointer. IL2CPP appends a `MethodInfo*` as
// the last argument.

/// `static void SetString(string key, string value)`
type SetStringFn = unsafe extern "C" fn(*mut Il2CppString, *mut Il2CppString, *const MethodInfo);

/// `static string GetString(string key, string defaultValue)`
type GetString2Fn = unsafe extern "C" fn(*mut Il2CppString, *mut Il2CppString, *const MethodInfo) -> *mut Il2CppString;

/// `static string GetString(string key)`
type GetString1Fn = unsafe extern "C" fn(*mut Il2CppString, *const MethodInfo) -> *mut Il2CppString;

/// `static void SetInt(string key, int value)`
type SetIntFn = unsafe extern "C" fn(*mut Il2CppString, i32, *const MethodInfo);

/// `static int GetInt(string key, int defaultValue)`
type GetIntFn = unsafe extern "C" fn(*mut Il2CppString, i32, *const MethodInfo) -> i32;

/// `static void SetFloat(string key, float value)`
type SetFloatFn = unsafe extern "C" fn(*mut Il2CppString, f32, *const MethodInfo);

/// `static float GetFloat(string key, float defaultValue)`
type GetFloatFn = unsafe extern "C" fn(*mut Il2CppString, f32, *const MethodInfo) -> f32;

/// `static bool HasKey(string key)`
type HasKeyFn = unsafe extern "C" fn(*mut Il2CppString, *const MethodInfo) -> i32;

/// `static void DeleteKey(string key)`
type DeleteKeyFn = unsafe extern "C" fn(*mut Il2CppString, *const MethodInfo);

/// Convert an `Il2CppString` pointer to a displayable string for logging.
fn display_string(ptr: *const Il2CppString) -> String {
    if ptr.is_null() {
        return "<null>".to_string();
    }
    unsafe { Il2CppString::decode(ptr) }.unwrap_or_else(|| "<invalid>".to_string())
}

/// Create an `Il2CppString` from a Rust string using the IL2CPP API.
///
/// Returns null if the API is not available.
fn make_il2cpp_string(value: &str) -> *mut Il2CppString {
    let Some(api) = super::il2cpp_init::IL2CPP_API.get() else {
        return std::ptr::null_mut();
    };
    let c_str = std::ffi::CString::new(value).unwrap_or_default();
    unsafe { (api.string_new)(c_str.as_ptr()) }
}

/// Whether the Registry fallthrough is blocked (NewAccount or Known profile mode).
///
/// When blocked, hooks return empty/default values instead of calling the original
/// PlayerPrefs function for keys not in the store.
fn registry_blocked() -> bool {
    profile_store::should_block_registry()
}

// ---- Hook callbacks -------------------------------------------------------

/// Hook for `PlayerPrefs.SetString(string key, string value)`.
///
/// Routed keys are written to the profile store only (Registry untouched).
/// Unrouted keys pass through to the original and are logged for analysis.
/// In panic, it always falls back to the original to prevent data loss.
extern "C" fn hook_set_string(key: *mut Il2CppString, value: *mut Il2CppString, method_info: *const MethodInfo) {
    let orig_ptr = ORIGINAL_SET_STRING.load(Relaxed);
    if orig_ptr.is_null() {
        return;
    }
    let original: SetStringFn = unsafe { std::mem::transmute(orig_ptr) };

    // Trace-only: pass through everything, log matched keys
    if super::is_trace_only() {
        unsafe { original(key, value, method_info) };
        let k = display_string(key);
        let v = PrefString::from_game(&k, display_string(value));
        let tv = log_value(&v);
        super::trace_log("SET_STRING", &k, &format!("= \"{tv}\""));
        return;
    }

    if !HOOK_SET.is_active() {
        unsafe { original(key, value, method_info) };
        return;
    }

    // Try to determine if the key is routed BEFORE doing anything else.
    // If our logic panics at any point, the catch_unwind returns false,
    // and we fall through to calling the original (safe fallback).
    let handled = std::panic::catch_unwind(AssertUnwindSafe(|| {
        let k = display_string(key);
        let v = PrefString::from_game(&k, display_string(value));

        if profile_store::is_routed(&k) {
            let known = profile_store::record(&k, v.expose());
            if super::should_log("SET_STRING", &k) {
                let tv = log_value(&v);
                debug!(target: "PlayerPrefs", "STORE SET \"{k}\" = \"{tv}\" (known={known})");
            }
            return true; // handled, don't call original
        }
        false // not handled, the caller should call original
    }));

    dispatch_set(handled, &HOOK_SET, || unsafe { original(key, value, method_info) });
}

/// Hook for `PlayerPrefs.GetString(string key, string defaultValue)`.
///
/// Routed keys with a stored value are returned directly from the profile
/// store without touching the Registry. Unknown routed keys fall through
/// to the original and are captured for next time.
extern "C" fn hook_get_string_2(
    key: *mut Il2CppString,
    default_value: *mut Il2CppString,
    method_info: *const MethodInfo,
) -> *mut Il2CppString {
    let orig_ptr = ORIGINAL_GET_STRING_2.load(Relaxed);
    if orig_ptr.is_null() {
        return default_value;
    }
    let original: GetString2Fn = unsafe { std::mem::transmute(orig_ptr) };

    // Trace-only: pass through everything, log matched keys
    if super::is_trace_only() {
        let result = unsafe { original(key, default_value, method_info) };
        let k = display_string(key);
        let v = PrefString::from_game(&k, display_string(result));
        let tv = log_value(&v);
        super::trace_log("GET_STRING/2", &k, &format!("-> \"{tv}\""));
        return result;
    }

    if HOOK_GET2.is_active() {
        let result = std::panic::catch_unwind(AssertUnwindSafe(|| {
            let k = display_string(key);

            // Try store first
            if let Some(stored) = profile_store::get(&k) {
                if super::should_log("GET_STRING", &k) {
                    let tv = log_value(&stored);
                    debug!(target: "PlayerPrefs", "STORE HIT \"{k}\" -> \"{tv}\"");
                }
                return make_il2cpp_string(stored.expose());
            }

            // Block Registry in NewAccount/Known modes.
            // Always return "" for blocked strings, matching Unity's
            // PlayerPrefs.GetString behaviour (never null).
            if registry_blocked() {
                if super::should_log("BLOCKED", &k) {
                    debug!(target: "PlayerPrefs", "BLOCKED \"{k}\"");
                }
                return make_il2cpp_string("");
            }

            // Import mode: fall through to Registry
            let result = unsafe { original(key, default_value, method_info) };

            let v = display_string(result);
            let known = profile_store::record(&k, &v);
            if !known {
                info!(target: "PlayerPrefs", "NEW GET \"{k}\"");
            }
            result
        }));
        match result {
            Ok(ptr) => return ptr,
            Err(_) => HOOK_GET2.record_error(),
        }
    }

    unsafe { original(key, default_value, method_info) }
}

/// Hook for `PlayerPrefs.GetString(string key)` (no default parameter).
///
/// Same logic as `hook_get_string_2` but without the default value parameter.
extern "C" fn hook_get_string_1(key: *mut Il2CppString, method_info: *const MethodInfo) -> *mut Il2CppString {
    let orig_ptr = ORIGINAL_GET_STRING_1.load(Relaxed);
    if orig_ptr.is_null() {
        return std::ptr::null_mut();
    }
    let original: GetString1Fn = unsafe { std::mem::transmute(orig_ptr) };

    // Trace-only: pass through everything, log matched keys
    if super::is_trace_only() {
        let result = unsafe { original(key, method_info) };
        let k = display_string(key);
        let v = PrefString::from_game(&k, display_string(result));
        let tv = log_value(&v);
        super::trace_log("GET_STRING/1", &k, &format!("-> \"{tv}\""));
        return result;
    }

    if HOOK_GET1.is_active() {
        let result = std::panic::catch_unwind(AssertUnwindSafe(|| {
            let k = display_string(key);

            if let Some(stored) = profile_store::get(&k) {
                return make_il2cpp_string(stored.expose());
            }

            if registry_blocked() {
                return make_il2cpp_string("");
            }

            let result = unsafe { original(key, method_info) };

            let v = display_string(result);
            let known = profile_store::record(&k, &v);
            if !known {
                info!(target: "PlayerPrefs", "NEW GET \"{k}\"");
            }
            result
        }));
        match result {
            Ok(ptr) => return ptr,
            Err(_) => HOOK_GET1.record_error(),
        }
    }

    unsafe { original(key, method_info) }
}

// ---- Int/Float/HasKey/DeleteKey profile-store hooks -----------------------

/// Hook for `PlayerPrefs.SetInt(string key, int value)`.
extern "C" fn hook_set_int(key: *mut Il2CppString, value: i32, method_info: *const MethodInfo) {
    let orig_ptr = ORIGINAL_SET_INT.load(Relaxed);
    if orig_ptr.is_null() {
        return;
    }
    let original: SetIntFn = unsafe { std::mem::transmute(orig_ptr) };

    // Trace-only: pass through everything, log matched keys
    if super::is_trace_only() {
        unsafe { original(key, value, method_info) };
        let k = display_string(key);
        super::trace_log("SET_INT", &k, &format!("= {value}"));
        return;
    }

    if !HOOK_SET_INT.is_active() {
        unsafe { original(key, value, method_info) };
        return;
    }

    let handled = std::panic::catch_unwind(AssertUnwindSafe(|| {
        let k = display_string(key);
        if profile_store::is_routed(&k) {
            let known = profile_store::record_int(&k, value);
            if super::should_log("SET_INT", &k) {
                debug!(target: "PlayerPrefs", "STORE SET_INT \"{k}\" = {value} (known={known})");
            }
            return true;
        }
        false
    }));

    dispatch_set(handled, &HOOK_SET_INT, || unsafe { original(key, value, method_info) });
}

/// Hook for `PlayerPrefs.GetInt(string key, int defaultValue)`.
extern "C" fn hook_get_int(key: *mut Il2CppString, default_value: i32, method_info: *const MethodInfo) -> i32 {
    let orig_ptr = ORIGINAL_GET_INT.load(Relaxed);
    if orig_ptr.is_null() {
        return default_value;
    }
    let original: GetIntFn = unsafe { std::mem::transmute(orig_ptr) };

    // Trace-only: pass through everything, log matched keys
    if super::is_trace_only() {
        let result = unsafe { original(key, default_value, method_info) };
        let k = display_string(key);
        super::trace_log("GET_INT", &k, &format!("-> {result}"));
        return result;
    }

    if HOOK_GET_INT.is_active() {
        let result = std::panic::catch_unwind(AssertUnwindSafe(|| {
            let k = display_string(key);

            if let Some(stored) = profile_store::get_int(&k) {
                if super::should_log("GET_INT", &k) {
                    debug!(target: "PlayerPrefs", "STORE HIT_INT \"{k}\" -> {stored}");
                }
                return stored;
            }

            if registry_blocked() {
                if super::should_log("BLOCKED_INT", &k) {
                    debug!(target: "PlayerPrefs", "BLOCKED_INT \"{k}\" -> default {default_value}");
                }
                return default_value;
            }

            let result = unsafe { original(key, default_value, method_info) };

            let known = profile_store::record_int(&k, result);
            if !known {
                info!(target: "PlayerPrefs", "NEW GET_INT \"{k}\"");
            }
            result
        }));
        match result {
            Ok(val) => return val,
            Err(_) => HOOK_GET_INT.record_error(),
        }
    }

    unsafe { original(key, default_value, method_info) }
}

/// Hook for `PlayerPrefs.SetFloat(string key, float value)`.
extern "C" fn hook_set_float(key: *mut Il2CppString, value: f32, method_info: *const MethodInfo) {
    let orig_ptr = ORIGINAL_SET_FLOAT.load(Relaxed);
    if orig_ptr.is_null() {
        return;
    }
    let original: SetFloatFn = unsafe { std::mem::transmute(orig_ptr) };

    // Trace-only: pass through everything, log matched keys
    if super::is_trace_only() {
        unsafe { original(key, value, method_info) };
        let k = display_string(key);
        super::trace_log("SET_FLOAT", &k, &format!("= {value}"));
        return;
    }

    if !HOOK_SET_FLOAT.is_active() {
        unsafe { original(key, value, method_info) };
        return;
    }

    let handled = std::panic::catch_unwind(AssertUnwindSafe(|| {
        let k = display_string(key);
        if profile_store::is_routed(&k) {
            let known = profile_store::record_float(&k, value);
            if super::should_log("SET_FLOAT", &k) {
                debug!(target: "PlayerPrefs", "STORE SET_FLOAT \"{k}\" = {value} (known={known})");
            }
            return true;
        }
        false
    }));

    dispatch_set(handled, &HOOK_SET_FLOAT, || unsafe { original(key, value, method_info) });
}

/// Hook for `PlayerPrefs.GetFloat(string key, float defaultValue)`.
extern "C" fn hook_get_float(key: *mut Il2CppString, default_value: f32, method_info: *const MethodInfo) -> f32 {
    let orig_ptr = ORIGINAL_GET_FLOAT.load(Relaxed);
    if orig_ptr.is_null() {
        return default_value;
    }
    let original: GetFloatFn = unsafe { std::mem::transmute(orig_ptr) };

    // Trace-only: pass through everything, log matched keys
    if super::is_trace_only() {
        let result = unsafe { original(key, default_value, method_info) };
        let k = display_string(key);
        super::trace_log("GET_FLOAT", &k, &format!("-> {result}"));
        return result;
    }

    if HOOK_GET_FLOAT.is_active() {
        let result = std::panic::catch_unwind(AssertUnwindSafe(|| {
            let k = display_string(key);

            if let Some(stored) = profile_store::get_float(&k) {
                return stored;
            }

            if registry_blocked() {
                return default_value;
            }

            let result = unsafe { original(key, default_value, method_info) };

            let known = profile_store::record_float(&k, result);
            if !known {
                info!(target: "PlayerPrefs", "NEW GET_FLOAT \"{k}\"");
            }
            result
        }));
        match result {
            Ok(val) => return val,
            Err(_) => HOOK_GET_FLOAT.record_error(),
        }
    }

    unsafe { original(key, default_value, method_info) }
}

/// Hook for `PlayerPrefs.HasKey(string key)`.
///
/// If the key is routed and exists in the store, it returns `true` without
/// touching the Registry. Otherwise, falls through to the original.
extern "C" fn hook_has_key(key: *mut Il2CppString, method_info: *const MethodInfo) -> i32 {
    let orig_ptr = ORIGINAL_HAS_KEY.load(Relaxed);
    if orig_ptr.is_null() {
        return 0;
    }
    let original: HasKeyFn = unsafe { std::mem::transmute(orig_ptr) };

    // Trace-only: pass through everything, log matched keys
    if super::is_trace_only() {
        let result = unsafe { original(key, method_info) };
        let k = display_string(key);
        super::trace_log("HAS_KEY", &k, &format!("-> {result}"));
        return result;
    }

    if HOOK_HAS_KEY.is_active() {
        let result = std::panic::catch_unwind(AssertUnwindSafe(|| {
            let k = display_string(key);

            if profile_store::is_routed(&k) {
                let exists = profile_store::get(&k).is_some()
                    || profile_store::get_int(&k).is_some()
                    || profile_store::get_float(&k).is_some();
                if exists {
                    if super::should_log("HAS_KEY", &k) {
                        debug!(target: "PlayerPrefs", "HASKEY HIT \"{k}\"");
                    }
                    return 1;
                }
                // Key is routed but not in store. For primary profiles
                // (Import/Known+primary), fall through to plist/Registry.
                if !registry_blocked() {
                    let found = unsafe { original(key, method_info) };
                    if found == 0 && !haskey_suppressed(&k) {
                        debug!(target: "PlayerPrefs", "HASKEY MISS \"{k}\"");
                    }
                    return found;
                }
                if !haskey_suppressed(&k) {
                    debug!(target: "PlayerPrefs", "HASKEY MISS \"{k}\"");
                }
                return 0;
            }

            // Unrouted (Phase 1): fall through to plist/Registry
            let found = unsafe { original(key, method_info) };
            if found == 0 && !haskey_suppressed(&k) {
                debug!(target: "PlayerPrefs", "HASKEY MISS \"{k}\"");
            }
            found
        }));
        match result {
            Ok(val) => return val,
            Err(_) => HOOK_HAS_KEY.record_error(),
        }
    }

    unsafe { original(key, method_info) }
}

/// Hook for `PlayerPrefs.DeleteKey(string key)`.
///
/// Removes the key from the profile store. Also calls the original to keep
/// the Registry in sync (harmless and prevents stale values if the mod is removed).
extern "C" fn hook_delete_key(key: *mut Il2CppString, method_info: *const MethodInfo) {
    let orig_ptr = ORIGINAL_DELETE_KEY.load(Relaxed);
    if !orig_ptr.is_null() {
        let original: DeleteKeyFn = unsafe { std::mem::transmute(orig_ptr) };
        unsafe { original(key, method_info) };
    }

    // Trace-only: log matched keys, no store interaction
    if super::is_trace_only() {
        let k = display_string(key);
        super::trace_log("DELETE", &k, "");
        return;
    }

    if HOOK_DELETE_KEY.is_active() {
        let caught = std::panic::catch_unwind(AssertUnwindSafe(|| {
            let k = display_string(key);
            profile_store::delete(&k);
            debug!(target: "PlayerPrefs", "DELETE \"{k}\"");
        }));
        if caught.is_err() {
            HOOK_DELETE_KEY.record_error();
        }
    }
}

// ---- Hook installation ----------------------------------------------------

/// Install a single hook, storing the original function pointer.
///
/// Logs success or failure without blocking other hooks.
fn install_single(
    class: *mut Il2CppClass,
    api: &Il2CppApi,
    method_name: &str,
    param_count: i32,
    display_name: &str,
    replacement: *const (),
    original: &AtomicPtr<()>,
) {
    tracker::install_resolved_hook_if_missing(
        api,
        class,
        method_name,
        param_count,
        display_name,
        replacement,
        original,
    );
}

/// Install PlayerPrefs.GetString and SetString logging hooks.
///
/// Called from `install_all_hooks()` after IL2CPP is initialized. Uses the IL2CPP
/// reflection API to resolve the methods, so no hardcoded RVAs are needed.
pub fn install(api: &Il2CppApi) {
    if !compatibility::is_enabled(manifest::PLAYER_PREFS) {
        return;
    }

    let Some(class) = resolver::resolve_class(api, "UnityEngine.CoreModule", "UnityEngine", "PlayerPrefs") else {
        warn!(target: "PlayerPrefs", "PlayerPrefs class not found, hooks skipped");
        return;
    };

    install_single(
        class,
        api,
        "SetString",
        2,
        "PlayerPrefs.SetString",
        hook_set_string as *const (),
        &ORIGINAL_SET_STRING,
    );

    install_single(
        class,
        api,
        "GetString",
        2,
        "PlayerPrefs.GetString/2",
        hook_get_string_2 as *const (),
        &ORIGINAL_GET_STRING_2,
    );

    install_single(
        class,
        api,
        "GetString",
        1,
        "PlayerPrefs.GetString/1",
        hook_get_string_1 as *const (),
        &ORIGINAL_GET_STRING_1,
    );

    install_single(
        class,
        api,
        "SetInt",
        2,
        "PlayerPrefs.SetInt",
        hook_set_int as *const (),
        &ORIGINAL_SET_INT,
    );

    install_single(
        class,
        api,
        "GetInt",
        2,
        "PlayerPrefs.GetInt",
        hook_get_int as *const (),
        &ORIGINAL_GET_INT,
    );

    install_single(
        class,
        api,
        "SetFloat",
        2,
        "PlayerPrefs.SetFloat",
        hook_set_float as *const (),
        &ORIGINAL_SET_FLOAT,
    );

    install_single(
        class,
        api,
        "GetFloat",
        2,
        "PlayerPrefs.GetFloat",
        hook_get_float as *const (),
        &ORIGINAL_GET_FLOAT,
    );

    install_single(
        class,
        api,
        "HasKey",
        1,
        "PlayerPrefs.HasKey",
        hook_has_key as *const (),
        &ORIGINAL_HAS_KEY,
    );

    install_single(
        class,
        api,
        "DeleteKey",
        1,
        "PlayerPrefs.DeleteKey",
        hook_delete_key as *const (),
        &ORIGINAL_DELETE_KEY,
    );
}

// ---- Tests ----------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncate_short_string_unchanged() {
        let s = "hello";
        let result = truncate_value(s);
        assert_eq!(&*result, "hello");
        assert!(matches!(result, std::borrow::Cow::Borrowed(_)));
    }

    #[test]
    fn truncate_exact_boundary_unchanged() {
        let s = "a".repeat(LOG_VALUE_MAX_LEN);
        let result = truncate_value(&s);
        assert_eq!(result.len(), LOG_VALUE_MAX_LEN);
        assert!(!result.ends_with("..."));
    }

    #[test]
    fn truncate_long_string_adds_ellipsis() {
        let s = "a".repeat(LOG_VALUE_MAX_LEN + 20);
        let result = truncate_value(&s);
        assert!(result.ends_with("..."));
        assert_eq!(result.len(), LOG_VALUE_MAX_LEN + 3); // 80 chars + "..."
    }

    #[test]
    fn truncate_empty_string() {
        assert_eq!(&*truncate_value(""), "");
    }

    #[test]
    fn truncate_multibyte_at_boundary() {
        // 78 ASCII bytes + a 4-byte emoji = 82 bytes total.
        // Truncation at byte 80 would split the emoji; floor_char_boundary backs up to 78.
        let s = format!("{}{}", "a".repeat(78), "\u{1F30D}"); // 🌍
        assert_eq!(s.len(), 82);
        let result = truncate_value(&s);
        assert!(result.ends_with("..."));
        assert!(!result.contains('\u{FFFD}')); // no replacement chars
        assert_eq!(&result[..78], "a".repeat(78));
    }

    #[test]
    fn log_value_masks_credentials() {
        let credential = PrefString::from_game("accounts/3/adhoc_password", "credential".to_string());
        assert!(!log_value(&credential).contains("credential"));
        let plain = PrefString::from_game("accounts/3/primary_source", "scopely_id".to_string());
        assert_eq!(log_value(&plain), "scopely_id");
    }

    #[test]
    fn log_value_truncates_plain_values() {
        let long = PrefString::from_game("DownloadCacheHistoryV2", "a".repeat(LOG_VALUE_MAX_LEN + 20));
        let logged = log_value(&long);
        assert!(logged.ends_with("..."));
    }
}
