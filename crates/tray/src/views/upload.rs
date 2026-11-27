use gpui::prelude::*;
use gpui::*;

use crate::model::{BatchSpriteJob, FileJob, JobStatus};
use crate::views::{
    ACCENT, BG_BASE, BG_ELEVATED, BG_SURFACE, BORDER, RED, TEXT_MUTED, TEXT_PRIMARY, TrayAppView,
    status_color,
};

pub fn render_upload_tab(view: &TrayAppView, cx: &mut Context<TrayAppView>) -> impl IntoElement {
    let s = view.state.read(cx);
    let selected = s.selected_bucket().clone();
    let jobs = s.jobs.clone();
    let sprites = s.sprites.clone();
    let sim_fail = s.simulate_derivative_failure;

    div()
        .flex()
        .flex_col()
        .size_full()
        .p_3()
        .gap_3()
        // Large Finder drop zone
        .child(
            div()
                .id("finder-drop-zone")
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_1p5()
                .h(px(148.0))
                .w_full()
                .rounded_lg()
                .border_2()
                .border_dashed()
                .border_color(rgb(BORDER))
                .bg(rgb(BG_SURFACE))
                .drag_over::<ExternalPaths>(|style, _, _, _| {
                    style.border_color(rgb(ACCENT)).bg(rgb(0x1e293b))
                })
                .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                    let dropped = paths.paths().to_vec();
                    this.state.update(cx, |s, cx| {
                        s.is_dragging_over = false;
                        s.enqueue_drop(dropped);
                        cx.notify();
                    });
                }))
                .child(
                    div()
                        .text_sm()
                        .text_color(rgb(TEXT_PRIMARY))
                        .child("Drop files from Finder here"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(TEXT_MUTED))
                        .child(format!(
                            "Destination: {} · {}",
                            selected.name,
                            selected.key_for("")
                        )),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(0x71717a))
                        .child("Originals preserved · Rasters → AVIF/WebP (480/960/1440) · SVGs → batch sprite"),
                )
                .child(
                    div()
                        .mt_2()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .id("demo-mixed-drop")
                                .px_2p5()
                                .py_1()
                                .rounded_md()
                                .bg(rgb(ACCENT))
                                .text_xs()
                                .text_color(gpui::white())
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.state.update(cx, |s, cx| {
                                        s.enqueue_demo_mixed_batch();
                                        cx.notify();
                                    });
                                }))
                                .child("Simulate Mixed Drop (PDF + PNG + 2 SVGs)"),
                        )
                        .child(
                            div()
                                .id("toggle-sim-fail")
                                .px_2()
                                .py_1()
                                .rounded_md()
                                .border_1()
                                .border_color(rgb(BORDER))
                                .bg(rgb(BG_ELEVATED))
                                .text_xs()
                                .text_color(if sim_fail { rgb(0xfca5a5) } else { rgb(TEXT_MUTED) })
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.state.update(cx, |s, cx| {
                                        s.simulate_derivative_failure = !s.simulate_derivative_failure;
                                        cx.notify();
                                    });
                                }))
                                .child(if sim_fail { "Fail 1 variant: ON" } else { "Fail 1 variant: OFF" }),
                        ),
                ),
        )
        // Queue list
        .child(
            div()
                .id("upload-queue-scroll")
                .flex_1()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap_2()
                .when(jobs.is_empty() && sprites.is_empty(), |el| {
                    el.child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .py_8()
                            .text_xs()
                            .text_color(rgb(TEXT_MUTED))
                            .child("No uploads yet. Drop files above or click Simulate Mixed Drop."),
                    )
                })
                .children(sprites.into_iter().map(|sp| render_sprite_row(sp, cx)))
                .children(jobs.into_iter().map(|job| render_job_row(job, cx))),
        )
}

fn render_sprite_row(sprite: BatchSpriteJob, cx: &mut Context<TrayAppView>) -> AnyElement {
    let sid = sprite.id;
    let status = sprite.status;

    div()
        .flex()
        .flex_col()
        .gap_1()
        .p_2p5()
        .rounded_md()
        .bg(rgb(BG_SURFACE))
        .border_1()
        .border_color(rgb(0x3b3355))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .child(
                            div()
                                .px_1p5()
                                .py_0p5()
                                .rounded_sm()
                                .bg(rgb(0x312e81))
                                .text_xs()
                                .text_color(rgb(0xc7d2fe))
                                .child("SPRITE"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(TEXT_PRIMARY))
                                .child(format!(
                                    "Batch #{} Sprite ({} SVGs)",
                                    sprite.batch_id,
                                    sprite.source_svgs.len()
                                )),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .child(
                            div()
                                .text_xs()
                                .text_color(status_color(status))
                                .child(status.label()),
                        )
                        .when(status.is_active(), |el| {
                            el.child(action_chip("Cancel", ("cancel-sp", sid as usize), cx.listener(
                                move |this, _, _, cx| {
                                    this.state.update(cx, |s, cx| {
                                        s.cancel_sprite(sid);
                                        cx.notify();
                                    });
                                },
                            )))
                        })
                        .when(status == JobStatus::Failed || status == JobStatus::Cancelled, |el| {
                            el.child(action_chip("Retry", ("retry-sp", sid as usize), cx.listener(
                                move |this, _, _, cx| {
                                    this.state.update(cx, |s, cx| {
                                        s.retry_sprite(sid);
                                        cx.notify();
                                    });
                                },
                            )))
                        }),
                ),
        )
        .child(
            div()
                .text_xs()
                .text_color(rgb(TEXT_MUTED))
                .child(format!("{} · {}", sprite.destination_name, sprite.key)),
        )
        .child(render_progress_bar(sprite.progress, status))
        .into_any_element()
}

fn render_job_row(job: FileJob, cx: &mut Context<TrayAppView>) -> AnyElement {
    let job_id = job.id;
    let overall = job.overall_status();
    let has_derivatives = !job.derivatives.is_empty();
    let orig_ok_deriv_fail = job.original_succeeded_but_derivative_failed();
    let can_cancel = job.has_pending_or_active();
    let can_retry = job.has_failure() || overall == JobStatus::Cancelled;
    let dest_label = job.destination_display();
    let progress = job.overall_progress();

    div()
        .flex()
        .flex_col()
        .gap_1p5()
        .p_2p5()
        .rounded_md()
        .bg(rgb(BG_SURFACE))
        .border_1()
        .border_color(if job.has_failure() {
            rgb(0x7f1d1d)
        } else {
            rgb(BORDER)
        })
        // Top row: filename, kind badge, status, actions
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .id(("expand-job", job_id as usize))
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.state.update(cx, |s, cx| {
                                s.toggle_expand(job_id);
                                cx.notify();
                            });
                        }))
                        .when(has_derivatives, |el| {
                            el.child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(TEXT_MUTED))
                                    .child(if job.expanded { "▾" } else { "▸" }),
                            )
                        })
                        .child(
                            div()
                                .px_1p5()
                                .py_0p5()
                                .rounded_sm()
                                .bg(rgb(BG_ELEVATED))
                                .text_xs()
                                .text_color(rgb(TEXT_MUTED))
                                .child(job.kind.label()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(TEXT_PRIMARY))
                                .child(job.file_name.clone()),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .child(
                            div()
                                .text_xs()
                                .text_color(status_color(overall))
                                .child(overall.label()),
                        )
                        .when(can_cancel, |el| {
                            el.child(action_chip("Cancel", ("cancel-job", job_id as usize), cx.listener(
                                move |this, _, _, cx| {
                                    this.state.update(cx, |s, cx| {
                                        s.cancel_job(job_id);
                                        cx.notify();
                                    });
                                },
                            )))
                        })
                        .when(can_retry, |el| {
                            el.child(action_chip("Retry", ("retry-job", job_id as usize), cx.listener(
                                move |this, _, _, cx| {
                                    this.state.update(cx, |s, cx| {
                                        s.retry_job(job_id);
                                        cx.notify();
                                    });
                                },
                            )))
                        }),
                ),
        )
        // Destination snapshot
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .text_xs()
                .text_color(rgb(TEXT_MUTED))
                .child(dest_label)
                .when(orig_ok_deriv_fail, |el| {
                    el.child(
                        div()
                            .text_color(rgb(0xfca5a5))
                            .child("Original uploaded · variant failed"),
                    )
                }),
        )
        // Overall progress bar
        .child(render_progress_bar(progress, overall))
        // Expandable derivatives
        .when(has_derivatives && job.expanded, |el| {
            el.child(
                div()
                    .mt_1()
                    .pl_3()
                    .border_l_2()
                    .border_color(rgb(BORDER))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .text_xs()
                            .child(div().text_color(rgb(TEXT_MUTED)).child("Original"))
                            .child(
                                div()
                                    .text_color(status_color(job.original_status))
                                    .child(job.original_status.label()),
                            ),
                    )
                    .children(job.derivatives.into_iter().map(|d| {
                        let did = d.id;
                        let dstatus = d.status;
                        div()
                            .flex()
                            .flex_col()
                            .gap_0p5()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .text_xs()
                                    .child(div().text_color(rgb(TEXT_PRIMARY)).child(d.label.clone()))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_1p5()
                                            .child(
                                                div()
                                                    .text_color(status_color(dstatus))
                                                    .child(dstatus.label()),
                                            )
                                            .when(
                                                dstatus == JobStatus::Failed
                                                    || dstatus == JobStatus::Cancelled,
                                                |btn| {
                                                    btn.child(action_chip(
                                                        "Retry",
                                                        ("retry-out", did as usize),
                                                        cx.listener(move |this, _, _, cx| {
                                                            this.state.update(cx, |s, cx| {
                                                                s.retry_output(job_id, did);
                                                                cx.notify();
                                                            });
                                                        }),
                                                    ))
                                                },
                                            ),
                                    ),
                            )
                            .when_some(d.error, |err_el, msg| {
                                err_el.child(div().text_xs().text_color(rgb(RED)).child(msg))
                            })
                    })),
            )
        })
        .into_any_element()
}

fn render_progress_bar(progress: Option<f32>, status: JobStatus) -> impl IntoElement {
    let pct_text = match (progress, status) {
        (_, JobStatus::Done) => "100%".to_string(),
        (_, JobStatus::Cancelled) => "Cancelled".to_string(),
        (Some(p), _) => format!("{}%", (p * 100.0).round() as u32),
        (None, _) => "Working…".to_string(),
    };

    let fill_frac = match (progress, status) {
        (_, JobStatus::Done) => 1.0,
        (Some(p), _) => p.clamp(0.0, 1.0),
        (None, _) => 0.35, // indeterminate bar segment
    };

    div()
        .flex()
        .items_center()
        .gap_2()
        .child(
            div()
                .flex_1()
                .h(px(5.0))
                .rounded_full()
                .bg(rgb(BG_BASE))
                .overflow_hidden()
                .child(
                    div()
                        .h_full()
                        .w(relative(fill_frac))
                        .rounded_full()
                        .bg(status_color(status)),
                ),
        )
        .child(
            div()
                .w(px(56.0))
                .text_right()
                .text_xs()
                .text_color(rgb(TEXT_MUTED))
                .child(pct_text),
        )
}

fn action_chip(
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
