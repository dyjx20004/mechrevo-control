//! 精密分段刻度滑块（Stepped Slider）：统一驱动全应用所有离散档位调整。

use gpui::{
    AnyElement, App, FontWeight, Hsla, InteractiveElement, IntoElement, MouseButton, ParentElement,
    Styled, div, px, relative, rgb,
};

use crate::theme::{MONO_FONT_FAMILY, Palette};

#[derive(Debug, Clone)]
pub struct StepOption {
    pub label: String,
    pub sublabel: Option<String>,
    pub accent_override: Option<Hsla>,
}

impl StepOption {
    pub fn simple(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            sublabel: None,
            accent_override: None,
        }
    }

    pub fn with_accent(mut self, color: Hsla) -> Self {
        self.accent_override = Some(color);
        self
    }

    pub fn with_sublabel(mut self, sub: impl Into<String>) -> Self {
        self.sublabel = Some(sub.into());
        self
    }
}

pub struct SteppedSliderProps<'a> {
    pub id_prefix: &'static str,
    pub title: Option<&'a str>,
    pub badge_text: Option<String>,
    pub options: Vec<StepOption>,
    pub selected_index: usize,
    pub disabled: bool,
    pub compact: bool,
}

/// 归一化刻度索引为 `0.0..=1.0` 轨道比例。
pub fn step_ratio(index: usize, count: usize) -> f32 {
    if count <= 1 {
        return 0.0;
    }
    let clamped = clamp_step_index(index, count);
    clamped as f32 / (count - 1) as f32
}

/// 将任意索引安全夹紧至合法档位区间。
pub fn clamp_step_index(index: usize, count: usize) -> usize {
    if count == 0 {
        0
    } else {
        index.min(count - 1)
    }
}

pub fn render_stepped_slider<F>(
    props: SteppedSliderProps<'_>,
    palette: &Palette,
    on_select: F,
) -> AnyElement
where
    F: Fn(usize, &mut App) + Clone + 'static,
{
    let count = props.options.len();
    let selected = clamp_step_index(props.selected_index, count);
    let active_opt = props.options.get(selected);
    let active_accent = active_opt
        .and_then(|o| o.accent_override)
        .unwrap_or(palette.accent);
    let active_sub = active_opt.and_then(|o| o.sublabel.clone());
    let badge_label = props
        .badge_text
        .or_else(|| active_opt.map(|o| o.label.clone()))
        .unwrap_or_default();

    let track_h = if props.compact { 4.0 } else { 5.0 };
    let rail_h = if props.compact { 24.0 } else { 32.0 };
    let thumb_size = if props.compact { 14.0 } else { 16.0 };
    let dot_size = if props.compact { 5.0 } else { 6.0 };
    let ratio = step_ratio(selected, count);
    let interactive = !props.disabled && count > 0;

    // 1. 可选头部行：标题 + 副说明 + 等宽强调色读数胶囊
    let header = props.title.map(|title| {
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(10.))
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap(px(8.))
                    .min_w_0()
                    .child(
                        div()
                            .text_size(px(if props.compact { 12. } else { 13. }))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(palette.fg)
                            .child(title.to_string()),
                    )
                    .children(active_sub.map(|sub| {
                        div()
                            .text_size(px(11.5))
                            .text_color(palette.fg_subtle)
                            .truncate()
                            .child(sub)
                    })),
            )
            .child(
                div()
                    .px(px(if props.compact { 7. } else { 9. }))
                    .py(px(if props.compact { 1.5 } else { 2.5 }))
                    .rounded(px(999.))
                    .bg(active_accent.opacity(if palette.is_dark { 0.16 } else { 0.12 }))
                    .font_family(MONO_FONT_FAMILY)
                    .text_size(px(if props.compact { 11. } else { 11.5 }))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(active_accent)
                    .whitespace_nowrap()
                    .child(badge_label),
            )
    });

    // 2. 精密轨道区：槽轨 + 激活填充 + 刻度圆点 + 光学滑块手柄 + 等分点击热区
    let track_bg = if palette.is_dark {
        palette.fg.opacity(0.11)
    } else {
        palette.fg.opacity(0.10)
    };
    let thumb_core: Hsla = if palette.is_dark {
        rgb(0xFAFAFA).into()
    } else {
        rgb(0xFFFFFF).into()
    };

    let side_pad = thumb_size / 2.0;

    let mut active_fill = div()
        .absolute()
        .left_0()
        .top_0()
        .bottom_0()
        .w(relative(ratio))
        .rounded(px(999.))
        .bg(active_accent);
    if palette.glow_factor > 0.0 && ratio > 0.0 {
        active_fill = active_fill.shadow(vec![palette.glow_shadow(active_accent.opacity(0.45), 10.0)]);
    }

    let mut nodes_layer = div().relative().w_full().h_full();
    for idx in 0..count {
        let r = step_ratio(idx, count);
        let is_selected = idx == selected;
        let is_passed = idx < selected;
        let dot_color = if is_passed {
            active_accent
        } else if palette.is_dark {
            palette.fg.opacity(0.28)
        } else {
            palette.fg.opacity(0.24)
        };
        if !is_selected {
            nodes_layer = nodes_layer.child(
                div()
                    .absolute()
                    .left(relative(r))
                    .top(px((rail_h - dot_size) / 2.0))
                    .ml(px(-dot_size / 2.0))
                    .size(px(dot_size))
                    .rounded(px(999.))
                    .bg(dot_color),
            );
        }
    }

    // 光学滑块手柄
    let mut thumb = div()
        .absolute()
        .left(relative(ratio))
        .top(px((rail_h - thumb_size) / 2.0))
        .ml(px(-thumb_size / 2.0))
        .size(px(thumb_size))
        .rounded(px(999.))
        .bg(thumb_core)
        .border_2()
        .border_color(active_accent);
    if palette.glow_factor > 0.0 {
        thumb = thumb.shadow(vec![palette.glow_shadow(active_accent.opacity(0.55), 12.0)]);
    }
    nodes_layer = nodes_layer.child(thumb);

    // 透明等分热区覆盖轨道（点击任意刻度段即刻切换）
    let mut hit_row = div()
        .absolute()
        .top_0()
        .bottom_0()
        .left_0()
        .right_0()
        .flex()
        .items_center();
    for idx in 0..count {
        let cb = on_select.clone();
        let mut cell = div()
            .id((props.id_prefix, idx))
            .flex_1()
            .h_full();
        if interactive {
            cell = cell
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    cb(idx, cx);
                });
        }
        hit_row = hit_row.child(cell);
    }

    let rail = div()
        .relative()
        .w_full()
        .h(px(rail_h))
        .child(
            div()
                .absolute()
                .left(px(side_pad))
                .right(px(side_pad))
                .top_0()
                .bottom_0()
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .top(px((rail_h - track_h) / 2.0))
                        .h(px(track_h))
                        .rounded(px(999.))
                        .bg(track_bg)
                        .child(active_fill),
                )
                .child(nodes_layer),
        )
        .child(hit_row);

    // 3. 底部刻度标签行（同样支持点击切换）
    let mut labels_row = div().w_full().flex().items_center().justify_between();
    for (idx, opt) in props.options.iter().enumerate() {
        let is_selected = idx == selected;
        let lbl_color = if is_selected {
            opt.accent_override.unwrap_or(palette.fg)
        } else {
            palette.fg_subtle
        };
        let justify_style = if count <= 1 {
            div().justify_start()
        } else if idx == 0 {
            div().justify_start()
        } else if idx + 1 == count {
            div().justify_end()
        } else {
            div().justify_center()
        };
        let cb = on_select.clone();
        let mut lbl = justify_style
            .id((props.id_prefix, 1000 + idx))
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .py(px(1.))
            .text_size(px(if props.compact { 10.5 } else { 11.5 }))
            .font_weight(if is_selected {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::NORMAL
            })
            .text_color(lbl_color)
            .child(div().truncate().child(opt.label.clone()));
        if interactive {
            lbl = lbl
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    cb(idx, cx);
                });
        }
        labels_row = labels_row.child(lbl);
    }

    let mut root = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(if props.compact { 2. } else { 5. }))
        .children(header)
        .child(rail)
        .child(labels_row);

    if props.disabled {
        root = root.opacity(0.45);
    }

    root.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn step_ratio_handles_edges_and_single_item() {
        assert_eq!(step_ratio(0, 0), 0.0);
        assert_eq!(step_ratio(0, 1), 0.0);
        assert_eq!(step_ratio(5, 1), 0.0);
        assert_eq!(step_ratio(0, 5), 0.0);
        assert!((step_ratio(1, 5) - 0.25).abs() < f32::EPSILON);
        assert!((step_ratio(2, 5) - 0.5).abs() < f32::EPSILON);
        assert_eq!(step_ratio(4, 5), 1.0);
        assert_eq!(step_ratio(99, 5), 1.0);
    }

    #[test]
    fn clamp_step_index_guards_out_of_bounds() {
        assert_eq!(clamp_step_index(0, 0), 0);
        assert_eq!(clamp_step_index(3, 0), 0);
        assert_eq!(clamp_step_index(2, 4), 2);
        assert_eq!(clamp_step_index(10, 4), 3);
    }
}
