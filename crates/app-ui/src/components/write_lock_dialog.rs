//! 写入锁模态弹窗：硬只读一键复制启动命令；可写软锁支持快捷确认或口令验证。

use gpui::{
    AnyElement, App, ClipboardItem, Entity, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Styled, Window, div, px,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::{Input, InputState};
use gpui_component::{Icon, Sizable as _};
use gpui_kit_assets::IconName;
use hw_core::UNLOCK_CONFIRMATION;

use crate::state::AppStore;
use crate::theme::{MONO_FONT_FAMILY, Palette};

pub enum WriteLockDialogEvent {
    Close,
    ConfirmUnlockQuick,
    ConfirmUnlockWithInput,
    ToggleManualInput,
    CopiedCommand,
    LockNow,
}

fn build_allow_write_cmd() -> String {
    let exe = std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "mechrevo-control.exe".to_string());
    format!("& \"{exe}\" --allow-write")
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
    let confirm_quick_fn = on_event.clone();
    let confirm_input_fn = on_event.clone();
    let toggle_manual_fn = on_event.clone();
    let copy_fn = on_event.clone();
    let lock_fn = on_event.clone();

    let mut body = div().flex().flex_col().gap(px(14.));
    if is_hard {
        let cmd = build_allow_write_cmd();
        let cmd_for_copy = cmd.clone();
        body = body
            .child(
                div()
                    .text_size(px(13.))
                    .line_height(px(20.))
                    .text_color(palette.fg_muted)
                    .child("当前处于安全只读模式，所有硬件写入在底层已拦截，可放心监控温度、转速与功耗。如需切换性能模式或调节风扇曲线，请退出后用以下命令启动："),
            )
            .child(
                div()
                    .p(px(12.))
                    .rounded(px(10.))
                    .bg(palette.surface)
                    .border_1()
                    .border_color(palette.border)
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(
                        div()
                            .font_family(MONO_FONT_FAMILY)
                            .text_size(px(11.0))
                            .text_color(palette.accent)
                            .whitespace_nowrap()
                            .overflow_x_hidden()
                            .child(cmd),
                    )
                    .child(
                        div().flex().justify_end().child(
                            Button::new("wl-copy-cmd")
                                .xsmall()
                                .secondary()
                                .icon(IconName::Copy)
                                .label("一键复制启动命令")
                                .on_click(move |_, window, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                        cmd_for_copy.clone(),
                                    ));
                                    copy_fn(WriteLockDialogEvent::CopiedCommand, window, cx);
                                }),
                        ),
                    ),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(palette.fg_subtle)
                    .child("提示：带 --allow-write 启动后仍默认锁定，可在顶栏一键确认解锁；写完后随时可重新锁定。"),
            );
    } else if is_ro {
        let pid_ok = store
            .health
            .as_ref()
            .is_some_and(|h| h.project_id == Some(0x19));
        let no_conflict = !store.has_oem_conflict();
        let show_manual = !store.quick_unlock_mode || store.manual_unlock_shown;

        let checks = div()
            .p(px(12.))
            .rounded(px(10.))
            .bg(palette.surface)
            .border_1()
            .border_color(palette.border)
            .flex()
            .flex_col()
            .gap(px(7.))
            .child(check_row(
                pid_ok,
                "机型校验通过（翼龙 15 Pro · GM5HG0A）",
                palette,
            ))
            .child(check_row(
                no_conflict,
                if no_conflict {
                    "未检测到原厂控制台抢写进程"
                } else {
                    "检测到原厂控制台正在运行，解锁后仍会拦截写入"
                },
                palette,
            ))
            .child(check_row(
                true,
                "高温风扇安全红线已启用（≥85°C 低于 75% 禁止写入）",
                palette,
            ));

        body = body.child(checks);

        if show_manual {
            body = body
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(palette.fg_muted)
                        .child(format!("请输入确认口令 {UNLOCK_CONFIRMATION} 以解锁控制：")),
                )
                .child(Input::new(input_state).cleanable(true));
        } else {
            body = body.child(
                div()
                    .text_size(px(12.5))
                    .text_color(palette.fg_muted)
                    .child("已启用快捷解锁模式，内部仍走完整安全门禁与操作审计记录。"),
            );
        }

        if store.quick_unlock_mode {
            let toggle_label = if show_manual {
                "切换回快捷一键确认"
            } else {
                "切换到口令验证"
            };
            body = body.child(
                div().flex().justify_start().child(
                    Button::new("wl-toggle-manual")
                        .ghost()
                        .xsmall()
                        .label(toggle_label)
                        .on_click(move |_, window, cx| {
                            toggle_manual_fn(WriteLockDialogEvent::ToggleManualInput, window, cx);
                        }),
                ),
            );
        }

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
                .line_height(px(20.))
                .text_color(palette.fg_muted)
                .child("当前处于已解锁可写状态，性能模式、功耗墙、风扇曲线与电池策略均可修改。完成配置后建议重新锁定以防误操作。"),
        );
    }

    let mut footer = div()
        .flex()
        .items_center()
        .justify_end()
        .gap(px(8.))
        .pt(px(2.))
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
            let show_manual = !store.quick_unlock_mode || store.manual_unlock_shown;
            if show_manual {
                footer = footer.child(
                    Button::new("wl-confirm-input")
                        .primary()
                        .label("验证并解锁")
                        .on_click(move |_, window, cx| {
                            confirm_input_fn(
                                WriteLockDialogEvent::ConfirmUnlockWithInput,
                                window,
                                cx,
                            );
                        }),
                );
            } else {
                footer = footer.child(
                    Button::new("wl-confirm-quick")
                        .primary()
                        .label("确认解锁硬件控制")
                        .on_click(move |_, window, cx| {
                            confirm_quick_fn(
                                WriteLockDialogEvent::ConfirmUnlockQuick,
                                window,
                                cx,
                            );
                        }),
                );
            }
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
        "开启硬件控制模式"
    } else if is_ro {
        "解锁硬件控制"
    } else {
        "写入权限管理"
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
                    .w(px(560.))
                    .p(px(24.))
                    .rounded(px(16.))
                    .bg(palette.card)
                    .border_1()
                    .border_color(palette.border_strong)
                    .flex()
                    .flex_col()
                    .gap(px(16.))
                    .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .child(
                                div()
                                    .size(px(34.))
                                    .rounded(px(10.))
                                    .bg(if is_hard {
                                        palette.accent_soft
                                    } else if is_ro {
                                        palette.warning_soft
                                    } else {
                                        palette.success_soft
                                    })
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        Icon::new(if is_ro {
                                            IconName::Lock
                                        } else {
                                            IconName::LockOpen
                                        })
                                        .size(px(17.))
                                        .text_color(if is_hard {
                                            palette.accent
                                        } else if is_ro {
                                            palette.warning
                                        } else {
                                            palette.success
                                        }),
                                    ),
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

fn check_row(ok: bool, text: &'static str, palette: &Palette) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .text_size(px(12.5))
        .child(
            Icon::new(if ok {
                IconName::CircleCheck
            } else {
                IconName::TriangleAlert
            })
            .size(px(15.))
            .text_color(if ok { palette.success } else { palette.warning })
            .flex_shrink_0(),
        )
        .child(div().text_color(palette.fg).child(text))
        .into_any_element()
}
