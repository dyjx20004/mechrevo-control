//! 统一烟熏黑曜 KPI 卡片容器（无顶部彩条、极细 1px 边框）。

use gpui::{AnyElement, FontWeight, Hsla, IntoElement, ParentElement, Styled, div, px};
use gpui_component::Icon;
use gpui_kit_assets::IconName;

use crate::theme::{MONO_FONT_FAMILY, Palette};

#[allow(dead_code)]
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

#[allow(dead_code)]
pub fn render_kpi_card(props: KpiCardProps<'_>, palette: &Palette) -> AnyElement {
    let mut card = div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .p(px(16.))
        .rounded(px(palette.card_radius))
        .bg(palette.card)
        .border_1()
        .border_color(palette.border)
        .min_w_0();

    // 顶部标题与图标徽章
    card = card.child(
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .min_w_0()
                    .child(
                        div()
                            .size(px(30.))
                            .rounded(px((palette.card_radius - 2.0).max(4.0)))
                            .bg(props.icon_bg)
                            .flex()
                            .items_center()
                            .justify_center()
                            .flex_shrink_0()
                            .child(Icon::new(props.icon).size(px(16.)).text_color(props.icon_color)),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(palette.fg)
                            .truncate()
                            .child(props.label.to_string()),
                    ),
            )
            .children(props.badge),
    );

    // 主指标大数字
    card = card.child(
        div()
            .flex()
            .items_baseline()
            .gap(px(6.))
            .child(
                div()
                    .text_size(px(30.))
                    .line_height(px(34.))
                    .font_weight(FontWeight::BOLD)
                    .font_family(MONO_FONT_FAMILY)
                    .text_color(palette.fg)
                    .child(props.hero),
            )
            .child(
                div()
                    .text_size(px(12.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(palette.fg_subtle)
                    .child(props.unit.to_string()),
            ),
    );

    // 紧凑键值明细行
    if !props.rows.is_empty() {
        let mut kv = div().flex().flex_col().gap(px(5.));
        for (k, v) in props.rows {
            kv = kv.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(10.))
                    .text_size(px(12.))
                    .child(
                        div()
                            .text_color(palette.fg_muted)
                            .flex_shrink_0()
                            .child(k.to_string()),
                    )
                    .child(
                        div()
                            .font_family(MONO_FONT_FAMILY)
                            .text_color(palette.fg)
                            .font_weight(FontWeight::MEDIUM)
                            .min_w_0()
                            .truncate()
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
