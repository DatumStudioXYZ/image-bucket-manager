pub mod assets;
pub mod settings;
pub mod upload;

use gpui::prelude::*;
use gpui::*;

use crate::model::JobStatus;
use crate::state::{AppState, GlobalAppState, MainTab, Screen};

// Palette (dark macOS tray popover aesthetic)
pub const BG_BASE: u32 = 0x18181b;
pub const BG_SURFACE: u32 = 0x222226;
pub const BG_ELEVATED: u32 = 0x2c2c32;
pub const BORDER: u32 = 0x35353d;
pub const TEXT_PRIMARY: u32 = 0xf4f4f5;
pub const TEXT_MUTED: u32 = 0xa1a1aa;
pub const ACCENT: u32 = 0x3b82f6;
pub const GREEN: u32 = 0x22c55e;
pub const AMBER: u32 = 0xf59e0b;
pub const RED: u32 = 0xef4444;

pub fn status_color(status: JobStatus) -> Rgba {
    match status {
        JobStatus::Queued => rgb(TEXT_MUTED),
        JobStatus::Preparing => rgb(AMBER),
        JobStatus::Uploading => rgb(ACCENT),
        JobStatus::Done => rgb(GREEN),
        JobStatus::Failed => rgb(RED),
        JobStatus::Cancelled => rgb(0x71717a),
    }
}

pub struct TrayAppView {
    pub state: Entity<AppState>,
    _subscriptions: Vec<Subscription>,
}

impl TrayAppView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let state = cx.global::<GlobalAppState>().0.clone();

        let sub_state = cx.observe(&state, |_, _, cx| cx.notify());

        // Click-away dismissal when unpinned (stays open during active drag)
        let sub_activation = cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                let s = this.state.read(cx);
                if !s.pinned && !s.is_dragging_over {
                    window.remove_window();
                }
            }
        });

        Self {
            state,
            _subscriptions: vec![sub_state, sub_activation],
        }
    }

    fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let s = self.state.read(cx);
        let selected = s.selected_bucket().clone();
        let pinned = s.pinned;
        let is_settings = s.screen == Screen::Settings;
        let dropdown_open = s.dropdown_open;
        let buckets = s.buckets.clone();

        div()
            .relative()
            .flex()
            .flex_col()
            .border_b_1()
            .border_color(rgb(BORDER))
            .bg(rgb(BG_SURFACE))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_3()
                    .py_2()
                    .gap_2()
                    .child(
                        // Destination dropdown button
                        div()
                            .id("bucket-dropdown-btn")
                            .flex_1()
                            .flex()
                            .items_center()
                            .justify_between()
                            .px_2p5()
                            .py_1p5()
                            .rounded_md()
                            .bg(rgb(BG_ELEVATED))
                            .border_1()
                            .border_color(rgb(BORDER))
                            .cursor_pointer()
                            .text_sm()
                            .text_color(rgb(TEXT_PRIMARY))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.state.update(cx, |s, cx| {
                                    s.dropdown_open = !s.dropdown_open;
                                    cx.notify();
                                });
                            }))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1p5()
                                    .overflow_hidden()
                                    .child(selected.name.clone())
                                    .when_some(selected.prefix.clone(), |el, prefix| {
                                        el.child(
                                            div()
                                                .text_xs()
                                                .text_color(rgb(TEXT_MUTED))
                                                .child(format!("/{prefix}")),
                                        )
                                    }),
                            )
                            .child(div().text_xs().text_color(rgb(TEXT_MUTED)).child("▾")),
                    )
                    .child(
                        // Pin toggle
                        div()
                            .id("pin-toggle")
                            .px_2()
                            .py_1p5()
                            .rounded_md()
                            .text_xs()
                            .cursor_pointer()
                            .border_1()
                            .border_color(if pinned { rgb(ACCENT) } else { rgb(BORDER) })
                            .bg(if pinned {
                                rgb(0x1e3a5f)
                            } else {
                                rgb(BG_ELEVATED)
                            })
                            .text_color(if pinned {
                                rgb(0x93c5fd)
                            } else {
                                rgb(TEXT_MUTED)
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.state.update(cx, |s, cx| {
                                    s.pinned = !s.pinned;
                                    cx.notify();
                                });
                            }))
                            .child(if pinned { "Pinned" } else { "Pin" }),
                    )
                    .child(
                        // Settings toggle
                        div()
                            .id("settings-toggle")
                            .px_2()
                            .py_1p5()
                            .rounded_md()
                            .text_xs()
                            .cursor_pointer()
                            .border_1()
                            .border_color(if is_settings {
                                rgb(ACCENT)
                            } else {
                                rgb(BORDER)
                            })
                            .bg(if is_settings {
                                rgb(0x1e3a5f)
                            } else {
                                rgb(BG_ELEVATED)
                            })
                            .text_color(rgb(TEXT_PRIMARY))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.state.update(cx, |s, cx| {
                                    s.dropdown_open = false;
                                    s.screen = if s.screen == Screen::Settings {
                                        Screen::Main
                                    } else {
                                        Screen::Settings
                                    };
                                    cx.notify();
                                });
                            }))
                            .child(if is_settings { "Done" } else { "Settings" }),
                    ),
            )
            .when(dropdown_open, |el| {
                el.child(
                    div()
                        .flex()
                        .flex_col()
                        .mx_3()
                        .mb_2()
                        .p_1()
                        .rounded_md()
                        .bg(rgb(BG_ELEVATED))
                        .border_1()
                        .border_color(rgb(BORDER))
                        .children(buckets.into_iter().map(|b| {
                            let is_sel = b.id == selected.id;
                            let bid = b.id;
                            div()
                                .id(("bucket-opt", bid as usize))
                                .flex()
                                .items_center()
                                .justify_between()
                                .px_2()
                                .py_1p5()
                                .rounded_sm()
                                .cursor_pointer()
                                .bg(if is_sel {
                                    rgb(0x1e3a5f)
                                } else {
                                    rgb(BG_ELEVATED)
                                })
                                .hover(|h| h.bg(rgb(0x363640)))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.state.update(cx, |s, cx| {
                                        s.selected_bucket_id = bid;
                                        s.dropdown_open = false;
                                        cx.notify();
                                    });
                                }))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(rgb(TEXT_PRIMARY))
                                                .child(b.name.clone()),
                                        )
                                        .child(div().text_xs().text_color(rgb(TEXT_MUTED)).child(
                                            match &b.prefix {
                                                Some(p) => format!("{}/{}", b.bucket_name, p),
                                                None => b.bucket_name.clone(),
                                            },
                                        )),
                                )
                                .when(b.is_default, |d| {
                                    d.child(
                                        div().text_xs().text_color(rgb(ACCENT)).child("Default"),
                                    )
                                })
                        })),
                )
            })
    }

    fn render_tabs(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let active = self.state.read(cx).active_tab;
        let (completed, total, failed) = self.state.read(cx).queue_summary();

        div()
            .flex()
            .items_center()
            .justify_between()
            .px_3()
            .py_1p5()
            .border_b_1()
            .border_color(rgb(BORDER))
            .bg(rgb(BG_BASE))
            .child(
                div()
                    .flex()
                    .gap_1()
                    .child(self.tab_button(
                        "Upload",
                        MainTab::Upload,
                        active == MainTab::Upload,
                        cx,
                    ))
                    .child(self.tab_button(
                        "Assets",
                        MainTab::Assets,
                        active == MainTab::Assets,
                        cx,
                    )),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .when(total > 0, |el| {
                        el.child(
                            div()
                                .text_xs()
                                .text_color(rgb(TEXT_MUTED))
                                .child(format!("{completed} of {total} files complete")),
                        )
                    })
                    .when(failed > 0, |el| {
                        el.child(
                            div()
                                .px_1p5()
                                .py_0p5()
                                .rounded_sm()
                                .bg(rgb(0x451a1a))
                                .text_xs()
                                .text_color(rgb(0xfca5a5))
                                .child(format!("{failed} failed")),
                        )
                    }),
            )
    }

    fn tab_button(
        &self,
        label: &'static str,
        tab: MainTab,
        active: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .id(label)
            .px_2p5()
            .py_1()
            .rounded_md()
            .text_xs()
            .cursor_pointer()
            .bg(if active {
                rgb(BG_ELEVATED)
            } else {
                rgb(BG_BASE)
            })
            .text_color(if active {
                rgb(TEXT_PRIMARY)
            } else {
                rgb(TEXT_MUTED)
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.state.update(cx, |s, cx| {
                    s.active_tab = tab;
                    cx.notify();
                });
            }))
            .child(label)
    }
}

impl Render for TrayAppView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (screen, active_tab) = {
            let s = self.state.read(cx);
            (s.screen, s.active_tab)
        };

        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(rgb(BG_BASE))
            .text_color(rgb(TEXT_PRIMARY))
            .child(self.render_header(cx))
            .when(screen == Screen::Main, |el| el.child(self.render_tabs(cx)))
            .child(
                div()
                    .flex_1()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .child(match screen {
                        Screen::Settings => settings::render_settings(self, cx).into_any_element(),
                        Screen::Main => match active_tab {
                            MainTab::Upload => {
                                upload::render_upload_tab(self, cx).into_any_element()
                            }
                            MainTab::Assets => {
                                assets::render_assets_tab(self, cx).into_any_element()
                            }
                        },
                    }),
            )
    }
}
