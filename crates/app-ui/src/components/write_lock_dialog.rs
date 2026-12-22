//! 写入锁模态弹窗：区分硬只读（展示 `--allow-write` 命令）与软只读（口令 `UNLOCK_EC_WRITE` 解锁）。

use gpui::{
    AnyElement, App, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, Styled,
    Window, div, px,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::{Input, InputState};
use gpui_component::{Icon, IconName};
use hw_core::UNLOCK_CONFIRMATION;

use crate::state::AppStore;
use crate::theme::{MONO_FONT_FAMILY, Palette};

pub enum WriteLockDialogEvent {
    Close,
    ConfirmUnlock,
    LockNow,
}

pub fn render_write_lock_dialog<F>(
    store: &AppStore,
    input_state: &Entity<InputState>,
    palette: &Palette,
    on_event: F,
) -> Option<AnyElement>
where
    F: Fn(WriteLockDialogEvent, &mut Window, &mut App) + Clone + 'static,
{
    if !store.write_lock_dialog_open {
        return None;
    }

    let is_hard = store.is_hard_read_only();
    let is_ro = store.is_read_only();
    let close_bg = on_event.clone();
    let close_btn = on_event.clone();
    let confirm_fn = on_event.clone();
    let lock_fn = on_event.clone();

    let mut body = div().flex().flex_col().gap(px(12.));
    if is_hard {
        body = body
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(palette.fg_muted)
                    .child("当前进程以硬只读模式启动，底层 ACPIDriver 写入在 IOCTL 之前已被彻底禁用，无法在运行时解锁。"),
            )
            .child(
                div()
                    .p(px(12.))
                    .rounded(px(8.))
                    .bg(palette.surface)
                    .border_1()
                    .border_color(palette.border)
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(palette.fg_muted)
                            .child("如需对本机 GM5HG0A 进行受护栏保护的实机写入，请退出后使用以下命令启动："),
                    )
                    .child(
                        div()
                            .font_family(MONO_FONT_FAMILY)
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(palette.accent)
                            .child("mechrevo-control.exe --allow-write"),
                    ),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(palette.warning)
                    .child("提示：带 --allow-write 启动后默认仍处于软件只读锁保护态，需再次输入确认口令才会真正开放写入。"),
            );
    } else if is_ro {
        body = body
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(palette.fg_muted)
                    .child(format!(
                        "解锁后将允许向已验证白名单寄存器写入（受 ProjectID=0x19 与原厂进程冲突门禁保护）。请输入确认口令 {UNLOCK_CONFIRMATION}："
                    )),
            )
            .child(Input::new(input_state).cleanable(true));
        if let Some(err) = &store.write_lock_error {
            body = body.child(
                div()
                    .text_size(px(12.))
                    .text_color(palette.danger)
                    .child(err.clone()),
            );
        }
    } else {
        body = body.child(
            div()
                .text_size(px(13.))
                .text_color(palette.fg_muted)
                .child("当前处于已解锁可写状态。建议完成配置后立即重新锁定只读，避免误操作触碰 EC。"),
        );
    }

    let mut footer = div()
        .flex()
        .items_center()
        .justify_end()
        .gap(px(8.))
        .pt(px(4.))
        .child(
            Button::new("wl-close")
                .secondary()
                .label(if is_hard { "知道了" } else { "取消" })
                .on_click(move |_, window, cx| {
                    close_btn(WriteLockDialogEvent::Close, window, cx);
                }),
        );

    if !is_hard {
        if is_ro {
            footer = footer.child(
                Button::new("wl-confirm")
                    .danger()
                    .label("确认解锁")
                    .on_click(move |_, window, cx| {
                        confirm_fn(WriteLockDialogEvent::ConfirmUnlock, window, cx);
                    }),
            );
        } else {
            footer = footer.child(
                Button::new("wl-lock")
                    .primary()
                    .label("立即锁定只读")
                    .on_click(move |_, window, cx| {
                        lock_fn(WriteLockDialogEvent::LockNow, window, cx);
                    }),
            );
        }
    }

    let title = if is_hard {
        "硬只读模式说明"
    } else if is_ro {
        "解锁 EC 写入锁"
    } else {
        "EC 写入锁管理"
    };

    Some(
        div()
            .id("write-lock-backdrop")
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .bottom_0()
            .bg(palette.backdrop)
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(gpui::MouseButton::Left, move |_, window, cx| {
                close_bg(WriteLockDialogEvent::Close, window, cx);
            })
            .child(
                div()
                    .id("write-lock-card")
                    .w(px(460.))
                    .p(px(22.))
                    .rounded(px(16.))
                    .bg(palette.card)
                    .border_1()
                    .border_color(palette.border_strong)
                    .flex()
                    .flex_col()
                    .gap(px(16.))
                    .on_mouse_down(gpui::MouseButton::Left, |_, _, _| {})
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .child(
                                Icon::new(if is_ro {
                                    IconName::CircleAlert
                                } else {
                                    IconName::TriangleAlert
                                })
                                .size(px(20.))
                                .text_color(if is_hard {
                                    palette.accent
                                } else if is_ro {
                                    palette.warning
                                } else {
                                    palette.danger
                                }),
                            )
                            .child(
                                div()
                                    .text_size(px(16.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(palette.fg)
                                    .child(title),
                            ),
                    )
                    .child(body)
                    .child(footer),
            )
            .into_any_element(),
    )
}
