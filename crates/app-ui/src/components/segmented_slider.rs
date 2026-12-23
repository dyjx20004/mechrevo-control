//! Obsidian Prism 核心复用控件：`SegmentedSlider`、`StepperPill` 与编号式机能分组头 `section_header`。

use gpui::{
    AnyElement, App, FontWeight, InteractiveElement, IntoElement, MouseButton, ParentElement,
    Styled, div, px, rgba,
};
use gpui_component::Icon;
use gpui_kit_assets::IconName;

use crate::theme::{MONO_FONT_FAMILY, Palette};

#[derive(Debug, Clone)]
pub struct SegmentOption {
    pub label: String,
    pub icon: Option<IconName>,
}

impl SegmentOption {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            icon: None,
        }
    }

    pub fn with_icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }
}

/// 分段胶囊滑块轨（Obsidian Prism 浮起滑块风格）。
pub fn segmented_slider<F>(
    id_prefix: &'static str,
    options: Vec<SegmentOption>,
    selected_idx: usize,
    disabled: bool,
    palette: &Palette,
    on_select: F,
) -> AnyElement
where
    F: Fn(usize, &mut App) + Clone + 'static,
{
    segmented_slider_opt(id_prefix, options, Some(selected_idx), disabled, palette, on_select)
}

/// 可空选中的分段胶囊滑块轨（传 `None` 时不高亮任何档位，适合预设档位等可被手动打破的选中态）。
pub fn segmented_slider_opt<F>(
    id_prefix: &'static str,
    options: Vec<SegmentOption>,
    selected_idx: Option<usize>,
    disabled: bool,
    palette: &Palette,
    on_select: F,
) -> AnyElement
where
    F: Fn(usize, &mut App) + Clone + 'static,
{
    let count = options.len();
    let clamped = selected_idx.and_then(|idx| (count > 0).then_some(idx.min(count - 1)));
    let interactive = !disabled && count > 0;
    let transparent = rgba(0x00000000);

    let mut rail = div()
        .w_full()
        .p(px(3.))
        .rounded(px(10.))
        .bg(palette.track_bg)
        .border_1()
        .border_color(palette.border)
        .flex()
        .items_center()
        .gap(px(3.));

    for (idx, opt) in options.into_iter().enumerate() {
        let active = clamped == Some(idx);
        let cb = on_select.clone();
        let fg = if active { palette.fg } else { palette.fg_muted };

        let mut item = div()
            .id((id_prefix, idx))
            .flex_1()
            .min_w_0()
            .py(px(7.))
            .px(px(10.))
            .rounded(px(7.))
            .flex()
            .items_center()
            .justify_center()
            .gap(px(6.))
            .bg(if active {
                palette.pill_active_bg
            } else {
                transparent.into()
            })
            .border_1()
            .border_color(if active {
                palette.pill_active_border
            } else {
                transparent.into()
            })
            .text_size(px(12.5))
            .font_weight(if active {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::MEDIUM
            })
            .text_color(fg)
            .children(opt.icon.map(|ic| Icon::new(ic).size(px(14.)).text_color(fg).flex_shrink_0()))
            .child(div().truncate().child(opt.label));

        if interactive && !active {
            item = item
                .hover(|s| s.text_color(palette.fg).bg(palette.card_hover.opacity(0.55)))
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, move |_, _, cx| cb(idx, cx));
        } else if interactive {
            item = item.cursor_default();
        }
        rail = rail.child(item);
    }

    if disabled {
        rail = rail.opacity(0.45);
    }
    rail.into_any_element()
}

/// 紧凑分段滑块（用于 Hero 右侧刷新率等紧凑区域）。
pub fn segmented_slider_compact<F>(
    id_prefix: &'static str,
    options: Vec<SegmentOption>,
    selected_idx: usize,
    disabled: bool,
    palette: &Palette,
    on_select: F,
) -> AnyElement
where
    F: Fn(usize, &mut App) + Clone + 'static,
{
    let count = options.len();
    let clamped = if count == 0 {
        0
    } else {
        selected_idx.min(count - 1)
    };
    let interactive = !disabled && count > 0;
    let transparent = rgba(0x00000000);

    let mut rail = div()
        .p(px(3.))
        .rounded(px(9.))
        .bg(palette.track_bg)
        .border_1()
        .border_color(palette.border)
        .flex()
        .items_center()
        .gap(px(2.));

    for (idx, opt) in options.into_iter().enumerate() {
        let active = idx == clamped;
        let cb = on_select.clone();
        let fg = if active { palette.fg } else { palette.fg_muted };

        let mut item = div()
            .id((id_prefix, idx))
            .py(px(5.))
            .px(px(10.))
            .rounded(px(6.))
            .flex()
            .items_center()
            .justify_center()
            .gap(px(5.))
            .bg(if active {
                palette.pill_active_bg
            } else {
                transparent.into()
            })
            .border_1()
            .border_color(if active {
                palette.pill_active_border
            } else {
                transparent.into()
            })
            .font_family(MONO_FONT_FAMILY)
            .text_size(px(11.5))
            .font_weight(if active {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::MEDIUM
            })
            .text_color(fg)
            .whitespace_nowrap()
            .child(opt.label);

        if interactive && !active {
            item = item
                .hover(|s| s.text_color(palette.fg).bg(palette.card_hover.opacity(0.55)))
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, move |_, _, cx| cb(idx, cx));
        }
        rail = rail.child(item);
    }

    if disabled {
        rail = rail.opacity(0.45);
    }
    rail.into_any_element()
}

/// 紧凑步进滑块胶囊：`[ - | 65 W | + ]`。
pub fn stepper_pill<D, I>(
    id_prefix: &'static str,
    value_text: String,
    can_dec: bool,
    can_inc: bool,
    palette: &Palette,
    on_dec: D,
    on_inc: I,
) -> AnyElement
where
    D: Fn(&mut App) + 'static,
    I: Fn(&mut App) + 'static,
{
    let mut dec_btn = div()
        .id((id_prefix, 0usize))
        .size(px(26.))
        .rounded(px(6.))
        .flex()
        .items_center()
        .justify_center()
        .font_family(MONO_FONT_FAMILY)
        .text_size(px(14.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(if can_dec { palette.fg } else { palette.fg_subtle });
    if can_dec {
        dec_btn = dec_btn
            .hover(|s| s.bg(palette.card_hover))
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, move |_, _, cx| on_dec(cx));
    } else {
        dec_btn = dec_btn.opacity(0.45);
    }
    dec_btn = dec_btn.child("-");

    let mut inc_btn = div()
        .id((id_prefix, 1usize))
        .size(px(26.))
        .rounded(px(6.))
        .flex()
        .items_center()
        .justify_center()
        .font_family(MONO_FONT_FAMILY)
        .text_size(px(14.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(if can_inc { palette.fg } else { palette.fg_subtle });
    if can_inc {
        inc_btn = inc_btn
            .hover(|s| s.bg(palette.card_hover))
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, move |_, _, cx| on_inc(cx));
    } else {
        inc_btn = inc_btn.opacity(0.45);
    }
    inc_btn = inc_btn.child("+");

    div()
        .p(px(3.))
        .rounded(px(9.))
        .bg(palette.track_bg)
        .border_1()
        .border_color(palette.border)
        .flex()
        .items_center()
        .gap(px(2.))
        .child(dec_btn)
        .child(
            div()
                .min_w(px(64.))
                .px(px(12.))
                .py(px(4.))
                .rounded(px(6.))
                .bg(palette.pill_active_bg)
                .border_1()
                .border_color(palette.pill_active_border)
                .flex()
                .items_center()
                .justify_center()
                .font_family(MONO_FONT_FAMILY)
                .text_size(px(12.5))
                .font_weight(FontWeight::BOLD)
                .text_color(palette.fg)
                .child(value_text),
        )
        .child(inc_btn)
        .into_any_element()
}

/// 精致编号式机能分组头：`01 / 性能模式` + 可选右侧状态/按钮。
pub fn section_header(
    index: &'static str,
    title: &'static str,
    trailing: Option<AnyElement>,
    palette: &Palette,
) -> AnyElement {
    div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .child(
            div()
                .flex()
                .items_baseline()
                .gap(px(8.))
                .child(
                    div()
                        .font_family(MONO_FONT_FAMILY)
                        .text_size(px(11.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.fg_subtle)
                        .child(format!("{index} /")),
                )
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(palette.fg)
                        .child(title),
                ),
        )
        .children(trailing)
        .into_any_element()
}
