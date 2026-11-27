use gpui::prelude::*;
use gpui::*;

use crate::views::{
    BG_ELEVATED, BG_SURFACE, BORDER, RED, TEXT_MUTED, TEXT_PRIMARY, TrayAppView,
};

pub fn render_assets_tab(view: &TrayAppView, cx: &mut Context<TrayAppView>) -> impl IntoElement {
    let s = view.state.read(cx);
    let bucket = s.selected_bucket().clone();
    let assets = s
        .assets_by_bucket
        .get(&bucket.id)
        .cloned()
        .unwrap_or_default();

    div()
        .flex()
        .flex_col()
        .size_full()
        .p_3()
        .gap_2p5()
        // Toolbar
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(TEXT_MUTED))
                        .child(format!("Browse-only · {}", bucket.bucket_name)),
                )
                .child(
                    div()
                        .flex()
                        .gap_1p5()
                        .child(
                            div()
                                .id("assets-sim-error")
                                .px_2()
                                .py_1()
                                .rounded_md()
                                .bg(rgb(BG_ELEVATED))
                                .border_1()
                                .border_color(rgb(BORDER))
                                .text_xs()
                                .text_color(rgb(TEXT_MUTED))
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.state.update(cx, |s, cx| {
                                        s.toggle_assets_load_error();
                                        cx.notify();
                                    });
                                }))
                                .child("Toggle Error"),
                        )
                        .child(
                            div()
                                .id("assets-refresh")
                                .px_2()
                                .py_1()
                                .rounded_md()
                                .bg(rgb(BG_ELEVATED))
                                .border_1()
                                .border_color(rgb(BORDER))
                                .text_xs()
                                .text_color(rgb(TEXT_PRIMARY))
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.state.update(cx, |s, cx| {
                                        s.refresh_assets();
                                        cx.notify();
                                    });
                                }))
                                .child("Refresh"),
                        ),
                ),
        )
        // Load error banner
        .when_some(assets.load_error.clone(), |el, err| {
            el.child(
                div()
                    .p_3()
                    .rounded_md()
                    .bg(rgb(0x3b1818))
                    .border_1()
                    .border_color(rgb(RED))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(0xfca5a5))
                            .child("Could not load bucket assets"),
                    )
                    .child(div().text_xs().text_color(rgb(TEXT_MUTED)).child(err)),
            )
        })
        // Asset list
        .when(assets.load_error.is_none(), |el| {
            let empty = assets.originals.is_empty() && assets.sprites.is_empty();
            el.child(
                div()
                    .id("assets-scroll")
                    .flex_1()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .when(empty, |e| {
                        e.child(
                            div()
                                .flex()
                                .flex_col()
                                .items_center()
                                .justify_center()
                                .py_10()
                                .gap_1()
                                .child(
                                    div()
                                        .text_sm()
                                        .text_color(rgb(TEXT_PRIMARY))
                                        .child("No uploaded assets in this bucket yet"),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(TEXT_MUTED))
                                        .child("Drop files in the Upload tab to see them appear here."),
                                ),
                        )
                    })
                    // Sprites (listed once per batch)
                    .children(assets.sprites.into_iter().map(|sp| {
                        div()
                            .flex()
                            .items_center()
                            .gap_2p5()
                            .p_2p5()
                            .rounded_md()
                            .bg(rgb(BG_SURFACE))
                            .border_1()
                            .border_color(rgb(0x3b3355))
                            .child(
                                div()
                                    .size(px(36.0))
                                    .rounded_md()
                                    .bg(rgb(0x312e81))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_xs()
                                    .text_color(rgb(0xc7d2fe))
                                    .child("SVG"),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(TEXT_PRIMARY))
                                            .child(sp.name),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(TEXT_MUTED))
                                            .child(format!(
                                                "{} · {} symbols",
                                                sp.batch_label, sp.symbol_count
                                            )),
                                    ),
                            )
                    }))
                    // Originals with grouped AVIF/WebP variants
                    .children(assets.originals.into_iter().map(|orig| {
                        div()
                            .flex()
                            .flex_col()
                            .gap_1p5()
                            .p_2p5()
                            .rounded_md()
                            .bg(rgb(BG_SURFACE))
                            .border_1()
                            .border_color(rgb(BORDER))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2p5()
                                    .child(
                                        // Thumbnail placeholder
                                        div()
                                            .size(px(36.0))
                                            .rounded_md()
                                            .bg(rgb(BG_ELEVATED))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_xs()
                                            .text_color(rgb(TEXT_MUTED))
                                            .child(orig.kind.label()),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .flex()
                                            .flex_col()
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(rgb(TEXT_PRIMARY))
                                                    .child(orig.name),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(rgb(TEXT_MUTED))
                                                    .child(orig.size_label),
                                            ),
                                    ),
                            )
                            .when(!orig.variants.is_empty(), |v_el| {
                                v_el.child(
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .gap_1()
                                        .pl_1()
                                        .children(orig.variants.into_iter().map(|v| {
                                            div()
                                                .px_1p5()
                                                .py_0p5()
                                                .rounded_sm()
                                                .bg(rgb(BG_ELEVATED))
                                                .text_xs()
                                                .text_color(rgb(TEXT_MUTED))
                                                .child(format!("{} ({})", v.label, v.size_label))
                                        })),
                                )
                            })
                    })),
            )
        })
}
