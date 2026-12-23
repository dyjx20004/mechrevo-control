//! 统一 Bento KPI 卡片容器（适配 3 套皮肤：立体微渐变、顶部光带、`MechaHud` 战术角标）。

use gpui::{
    AnyElement, FontWeight, Hsla, IntoElement, ParentElement, Styled, div, linear_color_stop,
    linear_gradient, px,
};
use gpui_component::Icon;
use gpui_kit_assets::IconName;

use crate::components::led_meter::hud_corner_brackets;
use crate::theme::{MONO_FONT_FAMILY, Palette, UiSkin};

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
    let radius = px(palette.card_radius);
    let mut card = div()
        .relative()
        .flex()
        .flex_col()
        .gap(px(10.))
        .p(px(16.))
        .rounded(radius)
        .bg(palette.card_gradient())
        .border_1()
        .border_color(if palette.skin == UiSkin::CyberGlass {
            props.icon_color.opacity(0.28)
        } else {
            palette.border
        })
        .min_w_0()
        .overflow_hidden();

    if palette.skin == UiSkin::CyberGlass {
        card = card.shadow(vec![palette.glow_shadow(props.icon_color.opacity(0.12), 16.0)]);
    }

    // 顶部 2px 模式/指标发光色带（缩进至圆角切点内侧，避免 GPUI 矩形裁切导致两角凸出）
    let bar_inset = px(palette.card_radius.max(6.0));
    card = card.child(
        div()
            .absolute()
            .top_0()
            .left(bar_inset)
            .right(bar_inset)
            .h(px(2.))
            .rounded_b(px(2.))
            .bg(linear_gradient(
                90.0,
                linear_color_stop(props.icon_color.opacity(0.85), 0.0),
                linear_color_stop(palette.accent_secondary.opacity(0.35), 1.0),
            )),
    );

    if palette.skin == UiSkin::MechaHud {
        card = card.children(hud_corner_brackets(props.icon_color));
    }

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
                            .rounded(px(if palette.skin == UiSkin::MechaHud { 4. } else { 8. }))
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
