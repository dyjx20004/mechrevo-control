//! 方案 C（`MechaHud`）专属：分段式战术 LED 电平格与四角 L 型准星角标。

use gpui::{AnyElement, Hsla, IntoElement, ParentElement, Styled, div, px};

use crate::theme::Palette;

/// 分段式彩色 LED 电平格（前 55% 战术青 → 55%–80% 琥珀 → 80%–100% 警示红）。
pub fn led_meter(ratio: f32, segments: usize, palette: &Palette, height_px: f32) -> AnyElement {
    let seg_count = segments.max(6);
    let lit = (ratio.clamp(0.0, 1.0) * seg_count as f32).round() as usize;

    let mut row = div()
        .w_full()
        .h(px(height_px))
        .flex()
        .items_center()
        .gap(px(3.));

    for i in 0..seg_count {
        let pos = (i + 1) as f32 / seg_count as f32;
        let seg_color = if pos <= 0.55 {
            palette.accent
        } else if pos <= 0.80 {
            palette.warning
        } else {
            palette.danger
        };
        let is_lit = i < lit;
        let is_tip = is_lit && i + 1 == lit;

        let mut cell = div()
            .flex_1()
            .h_full()
            .rounded(px(2.))
            .bg(if is_lit {
                seg_color
            } else {
                palette.border.opacity(if palette.is_dark { 0.48 } else { 0.65 })
            });
        if is_tip {
            cell = cell.shadow(vec![palette.glow_shadow(seg_color.opacity(0.6), 7.0)]);
        }
        row = row.child(cell);
    }

    row.into_any_element()
}

/// 在相对定位（`.relative()`）的卡片四角叠加 8px×8px L 型战术准星角标。
pub fn hud_corner_brackets(color: Hsla) -> Vec<AnyElement> {
    let len = px(9.);
    let c = color.opacity(0.82);
    vec![
        // 左上
        div()
            .absolute()
            .top(px(-1.))
            .left(px(-1.))
            .w(len)
            .h(len)
            .border_t_2()
            .border_l_2()
            .border_color(c)
            .into_any_element(),
        // 右上
        div()
            .absolute()
            .top(px(-1.))
            .right(px(-1.))
            .w(len)
            .h(len)
            .border_t_2()
            .border_r_2()
            .border_color(c)
            .into_any_element(),
        // 左下
        div()
            .absolute()
            .bottom(px(-1.))
            .left(px(-1.))
            .w(len)
            .h(len)
            .border_b_2()
            .border_l_2()
            .border_color(c)
            .into_any_element(),
        // 右下
        div()
            .absolute()
            .bottom(px(-1.))
            .right(px(-1.))
            .w(len)
            .h(len)
            .border_b_2()
            .border_r_2()
            .border_color(c)
            .into_any_element(),
    ]
}
