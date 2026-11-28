use gpui::prelude::*;
use gpui::*;

use crate::model::TestOutcome;
use crate::views::{
    ACCENT, BG_ELEVATED, BG_SURFACE, BORDER, GREEN, RED, TEXT_MUTED, TEXT_PRIMARY, TrayAppView,
};

pub fn render_settings(view: &TrayAppView, cx: &mut Context<TrayAppView>) -> impl IntoElement {
    let s = view.state.read(cx);
    let buckets = s.buckets.clone();
    let editing_id = s.editing_bucket_id;

    div()
        .flex()
        .flex_col()
        .size_full()
        .p_3()
        .gap_3()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_sm()
                                .text_color(rgb(TEXT_PRIMARY))
                                .child("Buckets Settings"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(TEXT_MUTED))
                                .child("Connected to S3 / R2 bucket backend"),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .child(
                            div()
                                .id("add-bucket-btn")
                                .px_2p5()
                                .py_1()
                                .rounded_md()
                                .bg(rgb(ACCENT))
                                .text_xs()
                                .text_color(gpui::white())
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.state.update(cx, |s, cx| {
                                        s.add_bucket();
                                        cx.notify();
                                    });
                                }))
                                .child("+ Add"),
                        )
                        .child(
                            div()
                                .id("quit-app-btn")
                                .px_2()
                                .py_1()
                                .rounded_md()
                                .bg(rgb(BG_ELEVATED))
                                .border_1()
                                .border_color(rgb(BORDER))
                                .text_xs()
                                .text_color(rgb(RED))
                                .cursor_pointer()
                                .on_click(|_, _, cx| cx.quit())
                                .child("Quit"),
                        ),
                ),
        )
        .child(
            div()
                .id("settings-scroll")
                .flex_1()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap_2()
                .children(buckets.into_iter().map(|b| {
                    let bid = b.id;
                    let is_editing = editing_id == Some(bid);

                    div()
                        .flex()
                        .flex_col()
                        .gap_1p5()
                        .p_2p5()
                        .rounded_md()
                        .bg(rgb(BG_SURFACE))
                        .border_1()
                        .border_color(if b.is_default {
                            rgb(ACCENT)
                        } else {
                            rgb(BORDER)
                        })
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1p5()
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(rgb(TEXT_PRIMARY))
                                                .child(b.name.clone()),
                                        )
                                        .when(b.is_default, |d| {
                                            d.child(
                                                div()
                                                    .px_1p5()
                                                    .py_0p5()
                                                    .rounded_sm()
                                                    .bg(rgb(0x1e3a5f))
                                                    .text_xs()
                                                    .text_color(rgb(0x93c5fd))
                                                    .child("Default"),
                                            )
                                        }),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .gap_1()
                                        .child(settings_btn(
                                            if is_editing { "Close" } else { "Edit" },
                                            ("edit-b", bid as usize),
                                            cx.listener(move |this, _, _, cx| {
                                                this.state.update(cx, |s, cx| {
                                                    s.editing_bucket_id =
                                                        if s.editing_bucket_id == Some(bid) {
                                                            None
                                                        } else {
                                                            Some(bid)
                                                        };
                                                    cx.notify();
                                                });
                                            }),
                                        ))
                                        .when(!b.is_default, |el| {
                                            el.child(settings_btn(
                                                "Set default",
                                                ("def-b", bid as usize),
                                                cx.listener(move |this, _, _, cx| {
                                                    this.state.update(cx, |s, cx| {
                                                        s.set_default_bucket(bid);
                                                        cx.notify();
                                                    });
                                                }),
                                            ))
                                        })
                                        .child(settings_btn(
                                            "Test",
                                            ("test-b", bid as usize),
                                            cx.listener(move |this, _, _, cx| {
                                                this.state.update(cx, |s, cx| {
                                                    s.test_bucket_connection(bid, cx);
                                                });
                                            }),
                                        )),
                                ),
                        )
                        .child(div().text_xs().text_color(rgb(TEXT_MUTED)).child(format!(
                            "Bucket: {} · Region: {} · Prefix: {}",
                            b.bucket_name,
                            b.region,
                            b.prefix.as_deref().unwrap_or("(none)")
                        )))
                        .when_some(b.last_test.clone(), |el, outcome| {
                            let (color, text) = match outcome {
                                TestOutcome::Testing => (rgb(TEXT_MUTED), "Testing…".to_string()),
                                TestOutcome::Ok(msg) => (rgb(GREEN), msg),
                                TestOutcome::Failed(msg) => (rgb(RED), msg),
                            };
                            el.child(div().text_xs().text_color(color).child(text))
                        })
                        .when(is_editing, |el| {
                            el.child(
                                div()
                                    .mt_1()
                                    .p_2()
                                    .rounded_sm()
                                    .bg(rgb(BG_ELEVATED))
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .text_xs()
                                    .child(field_row(
                                        "Endpoint",
                                        b.endpoint.as_deref().unwrap_or("AWS S3 default"),
                                    ))
                                    .child(field_row("Access Key ID", &b.access_key_id))
                                    .child(field_row("Secret Key", &b.secret_masked))
                                    .child(field_row(
                                        "Session Token",
                                        b.session_token.as_deref().unwrap_or("(not set)"),
                                    ))
                                    .child(
                                        div()
                                            .mt_1()
                                            .flex()
                                            .gap_1p5()
                                            .child(settings_btn(
                                                "Cycle Prefix",
                                                ("cyc-pref", bid as usize),
                                                cx.listener(move |this, _, _, cx| {
                                                    this.state.update(cx, |s, cx| {
                                                        s.cycle_bucket_prefix(bid);
                                                        cx.notify();
                                                    });
                                                }),
                                            ))
                                            .child(settings_btn(
                                                "Toggle Session Token",
                                                ("tog-tok", bid as usize),
                                                cx.listener(move |this, _, _, cx| {
                                                    this.state.update(cx, |s, cx| {
                                                        s.toggle_bucket_session_token(bid);
                                                        cx.notify();
                                                    });
                                                }),
                                            )),
                                    ),
                            )
                        })
                })),
        )
}

fn field_row(label: &str, value: &str) -> impl IntoElement {
    div()
        .flex()
        .justify_between()
        .gap_2()
        .child(div().text_color(rgb(TEXT_MUTED)).child(label.to_string()))
        .child(div().text_color(rgb(TEXT_PRIMARY)).child(value.to_string()))
}

fn settings_btn(
    label: &'static str,
    id: (&'static str, usize),
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .px_1p5()
        .py_0p5()
        .rounded_sm()
        .bg(rgb(BG_ELEVATED))
        .border_1()
        .border_color(rgb(BORDER))
        .text_xs()
        .text_color(rgb(TEXT_PRIMARY))
        .cursor_pointer()
        .on_click(on_click)
        .child(label)
}
