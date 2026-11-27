mod model;
mod state;
mod tray;
mod views;

use std::time::Duration;

use gpui::*;
use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconEvent};

use crate::state::{AppState, GlobalAppState};
use crate::views::TrayAppView;

const POPOVER_WIDTH: f32 = 460.0;
const POPOVER_HEIGHT: f32 = 620.0;

struct TrayHandle(#[allow(dead_code)] TrayIcon);
impl Global for TrayHandle {}

fn open_popover_window(anchor: Option<tray_icon::Rect>, cx: &mut App) {
    let (display_id, bounds) = if let Some(rect) = anchor {
        // tray-icon reports physical pixels; macOS menu bar height is ~22-24pt
        // (~44-48px on 2x Retina displays, ~22-24px on 1x displays).
        let scale = if rect.size.height > 32 { 2.0_f64 } else { 1.0_f64 };
        let logical_x = (rect.position.x / scale) as f32;
        let logical_y = (rect.position.y / scale) as f32;
        let logical_w = (rect.size.width as f64 / scale) as f32;
        let logical_h = (rect.size.height as f64 / scale) as f32;

        let displays = cx.displays();
        let target_display = displays
            .iter()
            .find(|d| {
                let b = d.bounds();
                let left = f32::from(b.origin.x);
                let top = f32::from(b.origin.y);
                let right = left + f32::from(b.size.width);
                let bottom = top + f32::from(b.size.height);
                logical_x >= left && logical_x < right && logical_y >= top && logical_y < bottom
            })
            .or_else(|| {
                displays.iter().find(|d| {
                    let b = d.bounds();
                    let left = f32::from(b.origin.x);
                    let right = left + f32::from(b.size.width);
                    logical_x >= left && logical_x < right
                })
            })
            .cloned()
            .or_else(|| cx.primary_display());

        if let Some(display) = target_display {
            let db = display.bounds();
            let disp_x = f32::from(db.origin.x);
            let disp_y = f32::from(db.origin.y);
            let disp_w = f32::from(db.size.width);

            // GPUI WindowOptions bounds are display-local when display_id is set.
            let local_x = logical_x - disp_x;
            let local_y = logical_y - disp_y;

            let x = (local_x + logical_w * 0.5 - POPOVER_WIDTH * 0.5)
                .clamp(8.0, (disp_w - POPOVER_WIDTH - 8.0).max(8.0));
            let y = (local_y + logical_h + 6.0).max(28.0);

            (
                Some(display.id()),
                Bounds::new(
                    point(px(x), px(y)),
                    size(px(POPOVER_WIDTH), px(POPOVER_HEIGHT)),
                ),
            )
        } else {
            (
                None,
                Bounds::centered(None, size(px(POPOVER_WIDTH), px(POPOVER_HEIGHT)), cx),
            )
        }
    } else {
        (
            None,
            Bounds::centered(None, size(px(POPOVER_WIDTH), px(POPOVER_HEIGHT)), cx),
        )
    };

    let _ = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            display_id,
            titlebar: None,
            kind: WindowKind::PopUp,
            is_movable: false,
            is_minimizable: false,
            is_resizable: false,
            focus: true,
            show: true,
            ..Default::default()
        },
        |window, cx| cx.new(|cx| TrayAppView::new(window, cx)),
    );
    cx.activate(true);
}

fn toggle_popover(anchor: Option<tray_icon::Rect>, cx: &mut App) {
    let windows = cx.windows();
    if let Some(existing) = windows.first() {
        let _ = existing.update(cx, |_, window, _| {
            window.remove_window();
        });
    } else {
        open_popover_window(anchor, cx);
    }
}

fn main() {
    Application::new().run(|cx: &mut App| {
        let app_state = cx.new(|_| AppState::new());
        cx.set_global(GlobalAppState(app_state.clone()));

        // Create the native macOS menu bar icon and keep it alive in a Global.
        match tray::create_tray_icon() {
            Ok(icon) => cx.set_global(TrayHandle(icon)),
            Err(err) => {
                eprintln!("Failed to create tray icon ({err}); opening fallback window.");
                open_popover_window(None, cx);
            }
        }

        // Poll tray icon click events to toggle the dropdown popover.
        cx.spawn(async move |cx| {
            let rx = TrayIconEvent::receiver();
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(35))
                    .await;
                while let Ok(event) = rx.try_recv() {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        rect,
                        ..
                    } = event
                    {
                        let _ = cx.update(|cx| toggle_popover(Some(rect), cx));
                    }
                }
            }
        })
        .detach();

        // Background simulation loop: keeps running even when the popover is closed.
        cx.spawn(async move |cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(450))
                .await;
            let _ = app_state.update(cx, |state, cx| {
                if state.tick_simulation() {
                    cx.notify();
                }
            });
        })
        .detach();
    });
}
