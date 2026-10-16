//! Restore reachable window bounds across monitor and display-scale changes.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Duration;

use crate::settings::{self, WindowSettings};
use crate::use_log;

use_log!("WindowGeometry");

const DRAG_WIDTH: f64 = 120.0;
const DRAG_HEIGHT: f64 = 32.0;
const HEADER_CONTROLS_WIDTH: f64 = 96.0;

/// Desktop bounds use points on macOS and physical pixels on other platforms.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Bounds {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

/// Number of desktop coordinate units per saved logical pixel.
#[derive(Clone, Copy, Debug)]
struct Placement {
    bounds: Bounds,
    scale: f64,
}

#[derive(Clone, Copy, Debug)]
struct Screen {
    area: Bounds,
    scale: f64,
}

#[derive(Clone, Copy)]
struct PendingShow {
    placement: Placement,
    focus: bool,
    generation: u64,
}

static PENDING_SHOW: Mutex<Option<PendingShow>> = Mutex::new(None);
static NEXT_GENERATION: AtomicU64 = AtomicU64::new(0);

/// Restore saved geometry before presenting the initially hidden main window.
pub fn restore(window: &tauri::WebviewWindow) {
    present(window, settings::get_window_settings().as_ref(), false);
}

/// Recover a disconnected-monitor position whenever the user requests the window.
pub fn show(window: &tauri::WebviewWindow) {
    present(window, None, true);
}

/// Save final native geometry without persisting intermediate asynchronous restore events.
pub fn geometry_changed(window: &tauri::WebviewWindow) {
    let pending = *PENDING_SHOW.lock().unwrap();
    if let Some(pending) = pending {
        if read_placement(window).is_ok_and(|current| bounds_match(current.bounds, pending.placement.bounds)) {
            finish_pending(window, pending.generation);
        }
    } else {
        save(window);
    }
}

/// Plan in desktop coordinates, keeping saved logical sizes independent of monitor DPI.
fn present(window: &tauri::WebviewWindow, saved: Option<&WindowSettings>, focus: bool) {
    let planned = read_placement(window).and_then(|current| {
        let monitors = window.available_monitors().map_err(|error| error.to_string())?;
        let screens = monitors.iter().map(screen).collect::<Vec<_>>();
        let primary = window.primary_monitor().ok().flatten().map(|monitor| screen(&monitor));
        let primary_index = primary
            .and_then(|primary| screens.iter().position(|screen| screen.area == primary.area))
            .unwrap_or(0);
        plan(saved, current, &screens, primary_index).ok_or_else(|| "no usable monitor work area".to_string())
    });
    match planned {
        Ok(placement) => apply(window, placement, focus),
        Err(error) => {
            log_warn!("Could not validate window geometry: {error}");
            show_now(window, focus);
        }
    }
}

/// Translate Tauri's per-monitor physical coordinates into the platform's desktop coordinate space.
fn screen(monitor: &tauri::Monitor) -> Screen {
    let area = monitor.work_area();
    let divisor = if cfg!(target_os = "macos") { monitor.scale_factor() } else { 1.0 };
    Screen {
        area: Bounds {
            x: f64::from(area.position.x) / divisor,
            y: f64::from(area.position.y) / divisor,
            width: f64::from(area.size.width) / divisor,
            height: f64::from(area.size.height) / divisor,
        },
        scale: monitor.scale_factor() / divisor,
    }
}

/// Read native geometry in the same coordinate space as monitor work areas.
fn read_placement(window: &tauri::WebviewWindow) -> Result<Placement, String> {
    let scale = window.scale_factor().map_err(|error| error.to_string())?;
    let position = window.outer_position().map_err(|error| error.to_string())?;
    let size = window.inner_size().map_err(|error| error.to_string())?;
    let divisor = if cfg!(target_os = "macos") { scale } else { 1.0 };
    let placement = Placement {
        bounds: Bounds {
            x: f64::from(position.x) / divisor,
            y: f64::from(position.y) / divisor,
            width: f64::from(size.width) / divisor,
            height: f64::from(size.height) / divisor,
        },
        scale: scale / divisor,
    };
    if valid_bounds(placement.bounds) && placement.scale.is_finite() && placement.scale > 0.0 {
        Ok(placement)
    } else {
        Err("invalid native window geometry".to_string())
    }
}

/// Preserve reachable positions, otherwise centre a fitting window on the primary work area.
fn plan(saved: Option<&WindowSettings>, current: Placement, screens: &[Screen], primary: usize) -> Option<Placement> {
    let fallback = screens
        .get(primary)
        .filter(|screen| valid_screen(**screen))
        .or_else(|| screens.iter().find(|screen| valid_screen(**screen)))?;
    let mut logical = Bounds {
        x: current.bounds.x / current.scale,
        y: current.bounds.y / current.scale,
        width: current.bounds.width / current.scale,
        height: current.bounds.height / current.scale,
    };
    if let Some(saved) = saved {
        if let (Some(x), Some(y)) = (saved.x, saved.y) {
            logical.x = f64::from(x);
            logical.y = f64::from(y);
        }
        if let Some(width) = saved.width.filter(|width| *width > 0) {
            logical.width = f64::from(width);
        }
        if let Some(height) = saved.height.filter(|height| *height > 0) {
            logical.height = f64::from(height);
        }
        for screen in screens.iter().filter(|screen| valid_screen(**screen)) {
            let placement = Placement {
                bounds: Bounds {
                    x: logical.x * screen.scale,
                    y: logical.y * screen.scale,
                    width: logical.width * screen.scale,
                    height: logical.height * screen.scale,
                },
                scale: screen.scale,
            };
            if reachable(placement.bounds, *screen) {
                return Some(placement);
            }
        }
    } else if screens.iter().any(|screen| reachable(current.bounds, *screen)) {
        return Some(current);
    }

    let width = (logical.width * fallback.scale).min(fallback.area.width);
    let height = (logical.height * fallback.scale).min(fallback.area.height);
    Some(Placement {
        bounds: Bounds {
            x: fallback.area.x + (fallback.area.width - width) / 2.0,
            y: fallback.area.y + (fallback.area.height - height) / 2.0,
            width,
            height,
        },
        scale: fallback.scale,
    })
}

/// Require a usable strip of the header, excluding the controls on its right-hand side.
fn reachable(bounds: Bounds, screen: Screen) -> bool {
    if !valid_bounds(bounds) || !valid_screen(screen) {
        return false;
    }
    let drag_width = (bounds.width - HEADER_CONTROLS_WIDTH * screen.scale).max(0.0);
    let visible_width = (bounds.x + drag_width).min(screen.area.x + screen.area.width) - bounds.x.max(screen.area.x);
    drag_width > 0.0
        && visible_width >= (DRAG_WIDTH * screen.scale).min(drag_width)
        && bounds.y >= screen.area.y
        && bounds.y + (DRAG_HEIGHT * screen.scale).min(bounds.height) <= screen.area.y + screen.area.height
}

fn valid_bounds(bounds: Bounds) -> bool {
    [bounds.x, bounds.y, bounds.width, bounds.height]
        .iter()
        .all(|value| value.is_finite())
        && bounds.width > 0.0
        && bounds.height > 0.0
}

fn valid_screen(screen: Screen) -> bool {
    valid_bounds(screen.area) && screen.scale.is_finite() && screen.scale > 0.0
}

/// Apply size before position because macOS resizing can also move the window's top edge.
fn apply(window: &tauri::WebviewWindow, placement: Placement, focus: bool) {
    *PENDING_SHOW.lock().unwrap() = None;
    if read_placement(window).is_ok_and(|current| bounds_match(current.bounds, placement.bounds)) {
        show_now(window, focus);
        return;
    }
    let generation = NEXT_GENERATION.fetch_add(1, Relaxed);
    *PENDING_SHOW.lock().unwrap() = Some(PendingShow { placement, focus, generation });
    let bounds = placement.bounds;
    let result = if cfg!(target_os = "macos") {
        window
            .set_size(tauri::LogicalSize::new(bounds.width, bounds.height))
            .and_then(|()| window.set_position(tauri::LogicalPosition::new(bounds.x, bounds.y)))
    } else {
        window
            .set_size(tauri::PhysicalSize::new(
                bounds.width.round() as u32,
                bounds.height.round() as u32,
            ))
            .and_then(|()| {
                window.set_position(tauri::PhysicalPosition::new(bounds.x.round() as i32, bounds.y.round() as i32))
            })
    };
    if let Err(error) = result {
        log_warn!("Could not apply window geometry: {error}");
        finish_pending(window, generation);
        return;
    }
    geometry_changed(window);
    if PENDING_SHOW.lock().unwrap().is_none() {
        return;
    }

    // Native constraints or an unchanged position may suppress the expected move event.
    let window = window.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(300)).await;
        let show_window = window.clone();
        if let Err(error) = window.run_on_main_thread(move || finish_pending(&show_window, generation)) {
            log_warn!("Could not finish presenting the window: {error}");
        }
    });
}

fn bounds_match(actual: Bounds, expected: Bounds) -> bool {
    (actual.x - expected.x).abs() <= 1.0
        && (actual.y - expected.y).abs() <= 1.0
        && (actual.width - expected.width).abs() <= 1.0
        && (actual.height - expected.height).abs() <= 1.0
}

/// Consume only the matching restore request, allowing newer requests to finish independently.
fn finish_pending(window: &tauri::WebviewWindow, generation: u64) {
    let pending = {
        let mut pending = PENDING_SHOW.lock().unwrap();
        if !pending.as_ref().is_some_and(|pending| pending.generation == generation) {
            return;
        }
        pending.take().unwrap()
    };
    show_now(window, pending.focus);
}

fn show_now(window: &tauri::WebviewWindow, focus: bool) {
    let _ = window.show();
    if focus {
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
    save(window);
}

/// Keep the existing logical-pixel settings format after native geometry has settled.
fn save(window: &tauri::WebviewWindow) {
    if window.is_minimized().unwrap_or(false) {
        return;
    }
    if let Ok(placement) = read_placement(window) {
        let bounds = placement.bounds;
        settings::save_window_state(
            (bounds.x / placement.scale).round() as i32,
            (bounds.y / placement.scale).round() as i32,
            (bounds.width / placement.scale).round() as u32,
            (bounds.height / placement.scale).round() as u32,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(x: f64, y: f64, width: f64, height: f64, scale: f64) -> Screen {
        Screen {
            area: Bounds { x, y, width, height },
            scale,
        }
    }

    fn current() -> Placement {
        Placement {
            bounds: Bounds {
                x: 100.0,
                y: 100.0,
                width: 1024.0,
                height: 768.0,
            },
            scale: 1.0,
        }
    }

    fn saved(x: i32, y: i32, width: u32, height: u32) -> WindowSettings {
        WindowSettings {
            x: Some(x),
            y: Some(y),
            width: Some(width),
            height: Some(height),
        }
    }

    #[test]
    fn recovers_the_saved_laptop_case_and_fits_the_work_area() {
        let screens = [screen(0.0, 24.0, 1440.0, 876.0, 1.0)];
        let result = plan(Some(&saved(-1144, 34, 1144, 878)), current(), &screens, 0).unwrap();
        assert_eq!(
            result.bounds,
            Bounds {
                x: 148.0,
                y: 24.0,
                width: 1144.0,
                height: 876.0
            }
        );
    }

    #[test]
    fn keeps_negative_coordinates_on_a_connected_monitor() {
        let screens = [screen(0.0, 24.0, 1440.0, 876.0, 1.0), screen(-1920.0, 0.0, 1920.0, 1080.0, 1.0)];
        let result = plan(Some(&saved(-1144, 34, 1144, 878)), current(), &screens, 0).unwrap();
        assert_eq!(
            result.bounds,
            Bounds {
                x: -1144.0,
                y: 34.0,
                width: 1144.0,
                height: 878.0
            }
        );
    }

    #[test]
    fn keeps_a_window_on_a_monitor_above_the_primary_display() {
        let screens = [screen(0.0, 24.0, 1440.0, 876.0, 1.0), screen(0.0, -1080.0, 1920.0, 1080.0, 1.0)];
        let result = plan(Some(&saved(100, -1000, 1144, 878)), current(), &screens, 0).unwrap();
        assert_eq!(result.bounds.y, -1000.0);
    }

    #[test]
    fn rescues_windows_with_only_the_body_or_controls_visible() {
        let screens = [screen(0.0, 24.0, 1440.0, 876.0, 1.0)];
        for state in [saved(100, -100, 1144, 878), saved(-1080, 34, 1144, 878), saved(1420, 34, 1144, 878)] {
            let result = plan(Some(&state), current(), &screens, 0).unwrap();
            assert_eq!(result.bounds.x, 148.0);
            assert_eq!(result.bounds.y, 24.0);
        }
    }

    #[test]
    fn keeps_a_partially_offscreen_window_with_an_accessible_header() {
        let screens = [screen(0.0, 24.0, 1440.0, 876.0, 1.0)];
        let result = plan(Some(&saved(-200, 34, 1144, 878)), current(), &screens, 0).unwrap();
        assert_eq!(result.bounds.x, -200.0);
    }

    #[test]
    fn restores_saved_coordinates_using_the_target_monitors_scale() {
        let screens = [screen(0.0, 0.0, 1920.0, 1080.0, 1.0), screen(3840.0, 0.0, 2560.0, 1440.0, 2.0)];
        let result = plan(Some(&saved(2000, 40, 800, 600)), current(), &screens, 0).unwrap();
        assert_eq!(
            result.bounds,
            Bounds {
                x: 4000.0,
                y: 80.0,
                width: 1600.0,
                height: 1200.0
            }
        );
        assert_eq!(result.scale, 2.0);
    }

    #[test]
    fn recovers_live_geometry_after_a_monitor_with_different_dpi_is_removed() {
        let screens = [screen(0.0, 24.0, 1440.0, 876.0, 1.0)];
        let live = Placement {
            bounds: Bounds {
                x: -2288.0,
                y: 68.0,
                width: 2288.0,
                height: 1756.0,
            },
            scale: 2.0,
        };
        let result = plan(None, live, &screens, 0).unwrap();
        assert_eq!(
            result.bounds,
            Bounds {
                x: 148.0,
                y: 24.0,
                width: 1144.0,
                height: 876.0
            }
        );
    }

    #[test]
    fn keeps_live_geometry_on_a_connected_scaled_monitor() {
        let screens = [screen(0.0, 0.0, 1920.0, 1080.0, 1.0), screen(3840.0, 0.0, 2560.0, 1440.0, 2.0)];
        let live = Placement {
            bounds: Bounds {
                x: 4000.0,
                y: 80.0,
                width: 1600.0,
                height: 1200.0,
            },
            scale: 2.0,
        };
        let result = plan(None, live, &screens, 0).unwrap();
        assert_eq!(result.bounds, live.bounds);
        assert_eq!(result.scale, live.scale);
    }

    #[test]
    fn uses_the_primary_work_area_and_ignores_unusable_monitors() {
        let screens = [screen(0.0, 0.0, 0.0, 0.0, 1.0), screen(1920.0, 50.0, 1280.0, 720.0, 1.0)];
        let result = plan(Some(&saved(-5000, -5000, 3000, 2000)), current(), &screens, 1).unwrap();
        assert_eq!(result.bounds, screens[1].area);
        assert!(plan(None, current(), &[], 0).is_none());
    }

    #[test]
    fn keeps_default_geometry_and_ignores_saved_zero_sizes() {
        let screens = [screen(0.0, 24.0, 1440.0, 876.0, 1.0)];
        let result = plan(Some(&saved(100, 100, 0, 0)), current(), &screens, 0).unwrap();
        assert_eq!(result.bounds, current().bounds);
        assert_eq!(plan(None, current(), &screens, 0).unwrap().bounds, current().bounds);
    }
}
