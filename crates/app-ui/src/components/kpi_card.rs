//! 统一 KPI 卡片容器（严格对齐 `DESIGN.md`：`1px` 细边框、`12px` 圆角、零霓虹阴影）。

use gpui::{AnyElement, FontWeight, Hsla, IntoElement, ParentElement, Styled, div, px};
use gpui_component::Icon;
use gpui_kit_assets::IconName;

use crate::theme::Palette;

pub struct KpiCardProps<'a> {
    pub label: &'a str,
    pub hero: String,
    pub unit: &'a str,
    pub icon: IconName,
    pub icon_color: Hsla,
    pub icon_bg: Hsla,
    pub badge: Option<AnyElement>,
    pub rows: Vec<(&'a str, String)>,
    pub footer: Option<AnyElement>,
}

pub fn render_kpi_card(props: KpiCardProps<'_>, palette: &Palette) -> AnyElement {
    let mut card = div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .p(px(14.))
        .rounded(px(12.))
        .bg(palette.card)
        .border_1()
        .border_color(palette.border)
        .min_w_0();

    // 顶部标题行 + 34×34 图标块
    card = card.child(
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(10.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .min_w_0()
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(palette.fg_muted)
                            .child(props.label.to_string()),
                    )
                    .children(props.badge),
            )
            .child(
                div()
                    .size(px(34.))
                    .rounded(px(9.))
                    .bg(props.icon_bg)
                    .border_1()
                    .border_color(props.icon_color.opacity(0.28))
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_shrink_0()
                    .child(Icon::new(props.icon).size(px(17.)).text_color(props.icon_color)),
            ),
    );

    // 主指标大数字（等宽 tabular-nums 防抖动）
    card = card.child(
        div()
            .flex()
            .items_baseline()
            .gap(px(5.))
            .child(
                div()
                    .text_size(px(28.))
                    .line_height(px(30.))
                    .font_weight(FontWeight::BOLD)
                    .font_family(crate::theme::MONO_FONT_FAMILY)
                    .text_color(palette.fg)
                    .child(props.hero),
            )
            .child(
                div()
                    .text_size(px(13.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(palette.fg_muted)
                    .child(props.unit.to_string()),
            ),
    );

    // 紧凑键值明细行
    if !props.rows.is_empty() {
        let mut kv = div().flex().flex_col().gap(px(4.));
        for (k, v) in props.rows {
            kv = kv.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .text_size(px(12.))
                    .child(div().text_color(palette.fg_muted).child(k.to_string()))
                    .child(
                        div()
                            .font_family(crate::theme::MONO_FONT_FAMILY)
                            .text_color(palette.fg)
                            .font_weight(FontWeight::MEDIUM)
                            .child(v),
                    ),
            );
        }
        card = card.child(kv);
    }

    if let Some(footer) = props.footer {
        card = card.child(footer);
    }

    card.into_any_element()
}
