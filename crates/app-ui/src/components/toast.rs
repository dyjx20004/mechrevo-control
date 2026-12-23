//! 右上角语义色 Toast 提示栈（4 秒自动消退）。

use gpui::{AnyElement, App, FontWeight, IntoElement, ParentElement, Styled, div, px};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::{IconName, Sizable as _};

use crate::state::{ToastItem, ToastLevel};
use crate::theme::Palette;

pub fn render_toasts<F>(
    toasts: &[ToastItem],
    palette: &Palette,
    on_dismiss: F,
) -> Option<AnyElement>
where
    F: Fn(u64, &mut App) + Clone + 'static,
{
    if toasts.is_empty() {
        return None;
    }

    let mut stack = div()
        .absolute()
        .top(px(68.))
        .right(px(20.))
        .w(px(360.))
        .flex()
        .flex_col()
        .gap(px(8.));

    for item in toasts {
        let color = match item.level {
            ToastLevel::Info => palette.accent,
            ToastLevel::Success => palette.success,
            ToastLevel::Warning => palette.warning,
            ToastLevel::Error => palette.danger,
        };
        let id = item.id;
        let dismiss = on_dismiss.clone();
        stack = stack.child(
            div()
                .w_full()
                .flex()
                .items_start()
                .justify_between()
                .gap(px(10.))
                .px(px(12.))
                .py(px(10.))
                .rounded(px(10.))
                .bg(palette.card)
                .border_1()
                .border_color(palette.border_strong)
                .border_l_4()
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .items_start()
                        .gap(px(8.))
                        .min_w_0()
                        .child(
                            div()
                                .mt(px(5.))
                                .size(px(8.))
                                .rounded(px(999.))
                                .bg(color)
                                .flex_shrink_0(),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(12.5))
                                .line_height(px(18.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(palette.fg)
                                .child(item.message.clone()),
                        ),
                )
                .child(
                    Button::new(("toast-close", id as usize))
                        .ghost()
                        .xsmall()
                        .flex_shrink_0()
                        .icon(IconName::Close)
                        .on_click(move |_, _, cx| dismiss(id, cx)),
                ),
        );
    }

    Some(stack.into_any_element())
}
