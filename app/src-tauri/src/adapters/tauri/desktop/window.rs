//! Native window width, visibility and focus.

use gitdash_client::api::intent::Intent;
use gitdash_client::api::window::WindowIntent;
use gitdash_client::api::Client;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Arc;
use tauri::Manager;

const READY: u8 = 0;
const ASKING: u8 = 1;
const APPROVED: u8 = 2;
const EXITING: u8 = 3;

#[derive(Default)]
pub(crate) struct Termination(Arc<AtomicU8>);

impl Termination {
    fn consume(&self) -> bool {
        self.0
            .compare_exchange(APPROVED, EXITING, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }

    fn begin(&self) -> bool {
        self.0
            .compare_exchange(READY, ASKING, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }
}

/// Keep the WebView alive for any question. Only a host callback may resume exit.
pub(crate) fn defer_exit(app: &tauri::AppHandle, exiting: bool) -> bool {
    let Some(client) = app.try_state::<Client>() else {
        return false;
    };
    let termination = app.state::<Termination>();
    if exiting && termination.consume() {
        return false;
    }
    if !termination.begin() {
        return true;
    }
    let phase = termination.0.clone();
    #[cfg(desktop)]
    present(app);
    let host = app.clone();
    client.request_quit(move |allow| {
        if !allow {
            phase.store(READY, Ordering::Release);
            return true;
        }
        let approved = phase.clone();
        let app = host.clone();
        let delivered = host
            .run_on_main_thread(move || {
                approved.store(APPROVED, Ordering::Release);
                app.exit(0);
            })
            .is_ok();
        if !delivered {
            phase.store(READY, Ordering::Release);
        }
        delivered
    });
    true
}

fn corrected_logical_width(
    physical_width: u32,
    scale_factor: f64,
    min_width: Option<f64>,
    max_width: Option<f64>,
) -> Option<f64> {
    if !scale_factor.is_finite() || scale_factor <= 0.0 {
        return None;
    }

    let logical_width = f64::from(physical_width) / scale_factor;
    let mut corrected = logical_width;
    if let Some(min_width) = min_width {
        corrected = corrected.max(min_width);
    }
    if let Some(max_width) = max_width {
        corrected = corrected.min(max_width);
    }

    // A physical pixel can straddle the logical boundary on fractional-DPI displays. Do not
    // repeatedly request the same rounded native size for a sub-pixel difference.
    ((corrected - logical_width).abs() > 0.5 / scale_factor).then_some(corrected)
}

fn accepts_width_correction(fullscreen: bool, maximized: bool, minimized: bool) -> bool {
    !fullscreen && !maximized && !minimized
}

fn enforce_width(
    window: &tauri::Window,
    physical_size: tauri::PhysicalSize<u32>,
    scale_factor: f64,
) -> tauri::Result<()> {
    // Full screen, maximized and minimized are operating-system modes, not remembered normal-window
    // sizes. Their native constraints remain installed; the next normal Resized event checks the frame.
    if !accepts_width_correction(
        window.is_fullscreen()?,
        window.is_maximized()?,
        window.is_minimized()?,
    ) {
        return Ok(());
    }

    let Some(config) = window
        .config()
        .app
        .windows
        .iter()
        .find(|config| config.label == window.label())
    else {
        return Ok(());
    };
    let Some(width) = corrected_logical_width(
        physical_size.width,
        scale_factor,
        config.min_width,
        config.max_width,
    ) else {
        return Ok(());
    };
    let height = f64::from(physical_size.height) / scale_factor;
    window.set_size(tauri::LogicalSize::new(width, height))
}

/// Check once after window-state restoration and again from `handle` on every native resize.
pub(crate) fn enforce_initial_width(app: &tauri::App) -> tauri::Result<()> {
    let Some(webview_window) = app.get_webview_window("main") else {
        return Ok(());
    };
    let window = webview_window.as_ref().window();
    enforce_width(&window, window.inner_size()?, window.scale_factor()?)
}

/// The first window events come before the client has started. It starts out visible anyway.
fn send(app: &tauri::AppHandle, intent: impl Into<Intent>) {
    if let Some(client) = app.try_state::<Client>() {
        client.send(intent);
    }
}

#[cfg(desktop)]
fn report_visibility(app: &tauri::AppHandle, on: bool) {
    send(app, WindowIntent::SetWindowVisible { on });
}

#[cfg(desktop)]
pub(crate) fn present(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
        report_visibility(app, true);
    }
}

pub(crate) fn handle(window: &tauri::Window, event: &tauri::WindowEvent) {
    match event {
        tauri::WindowEvent::CloseRequested { api, .. } if window.label() == "main" => {
            if defer_exit(window.app_handle(), false) {
                api.prevent_close();
            }
        }
        tauri::WindowEvent::Resized(size) => {
            if let Ok(scale_factor) = window.scale_factor() {
                let _ = enforce_width(window, *size, scale_factor);
            }
        }
        tauri::WindowEvent::ScaleFactorChanged {
            scale_factor,
            new_inner_size,
            ..
        } => {
            let _ = enforce_width(window, *new_inner_size, *scale_factor);
        }
        _ => {}
    }

    #[cfg(desktop)]
    if let tauri::WindowEvent::Focused(true) = event {
        report_visibility(window.app_handle(), true);
    }
}

#[cfg(test)]
mod tests {
    use super::{accepts_width_correction, corrected_logical_width};

    #[test]
    fn closing_again_waits_and_only_one_exit_can_consume_approval() {
        use super::{Ordering, Termination, APPROVED, READY};
        let quit = Termination::default();
        assert!(quit.begin());
        assert!(!quit.begin());
        assert!(!quit.consume());
        quit.0.store(READY, Ordering::Release);
        assert!(quit.begin());
        quit.0.store(APPROVED, Ordering::Release);
        assert!(!quit.begin());
        assert!(quit.consume());
        assert!(!quit.consume());
    }

    #[test]
    fn width_correction_uses_logical_pixels_at_common_scale_factors() {
        assert_eq!(
            corrected_logical_width(700, 1.0, Some(840.0), Some(1440.0)),
            Some(840.0)
        );
        assert_eq!(
            corrected_logical_width(1000, 1.25, Some(840.0), Some(1440.0)),
            Some(840.0)
        );
        assert_eq!(
            corrected_logical_width(3000, 2.0, Some(840.0), Some(1440.0)),
            Some(1440.0)
        );
    }

    #[test]
    fn width_correction_leaves_boundaries_and_in_range_sizes_alone() {
        assert_eq!(
            corrected_logical_width(840, 1.0, Some(840.0), Some(1440.0)),
            None
        );
        assert_eq!(
            corrected_logical_width(2200, 2.0, Some(840.0), Some(1440.0)),
            None
        );
        assert_eq!(
            corrected_logical_width(2880, 2.0, Some(840.0), Some(1440.0)),
            None
        );
    }

    #[test]
    fn width_correction_rejects_invalid_scale_factors() {
        assert_eq!(
            corrected_logical_width(1100, 0.0, Some(840.0), Some(1440.0)),
            None
        );
        assert_eq!(
            corrected_logical_width(1100, f64::NAN, Some(840.0), Some(1440.0)),
            None
        );
    }

    #[test]
    fn width_correction_only_runs_for_a_normal_window() {
        assert!(accepts_width_correction(false, false, false));
        assert!(!accepts_width_correction(true, false, false));
        assert!(!accepts_width_correction(false, true, false));
        assert!(!accepts_width_correction(false, false, true));
    }
}
