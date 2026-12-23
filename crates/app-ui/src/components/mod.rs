pub mod banner;
pub mod fan_curve_canvas;
pub mod kpi_card;
#[allow(dead_code)]
pub mod led_meter;
pub mod osd;
pub mod radial_gauge;
pub mod segmented_slider;
pub mod sparkline;
#[allow(dead_code)]
pub mod stepped_slider;
pub mod toast;
pub mod write_lock_dialog;

use gpui::{AnyElement, IntoElement, ParentElement, Styled, div, px};
use crate::theme::Palette;

/// 协议核实状态徽标（VERIFIED / UNVERIFIED / INFERRED）。
pub fn protocol_badge(label: &'static str, kind: BadgeTone, palette: &Palette) -> AnyElement {
    let (fg, bg) = match kind {
        BadgeTone::Success => (palette.success, palette.success_soft),
        BadgeTone::Warning => (palette.warning, palette.warning_soft),
        BadgeTone::Danger => (palette.danger, palette.danger_soft),
        BadgeTone::Accent => (palette.accent, palette.accent_soft),
        BadgeTone::Neutral => (palette.fg_muted, palette.card_hover),
    };
    div()
        .px(px(7.))
        .py(px(2.))
        .rounded(px(999.))
        .bg(bg)
        .border_1()
        .border_color(fg.opacity(0.32))
        .text_size(px(11.))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(fg)
        .whitespace_nowrap()
        .child(label)
        .into_any_element()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BadgeTone {
    Success,
    Warning,
    Danger,
    Accent,
    Neutral,
}
