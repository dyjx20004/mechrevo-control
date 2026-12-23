//! 键盘与热键视图：分项解锁 `0x078C` 背光开关与 0–4 档亮度，保持 RGB 只读拦截 + WMI 热键与 OSD 开关。

use gpui::{AnyElement, App, FontWeight, IntoElement, ParentElement, Styled, div, px};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::switch::Switch;
use gpui_component::{Disableable as _, Icon, Sizable as _};
use gpui_kit_assets::IconName;
use hw_core::HotkeyStatus;

use crate::components::{BadgeTone, protocol_badge};
use crate::state::{AppStore, format_hotkey_event};
use crate::theme::{MONO_FONT_FAMILY, Palette};

pub enum KeyboardQuickAction {
    ToggleOsd(bool),
    SetKeyboardBasic { enabled: bool, brightness: u8 },
}

pub fn render_keyboard_quick<F>(store: &AppStore, palette: &Palette, on_action: F) -> AnyElement
where
    F: Fn(KeyboardQuickAction, &mut App) + Clone + 'static,
{
    let st = store.state.as_ref();
    let geek = store.geek_mode;
    let can_write = store.can_write();
    let busy = store.is_busy("keyboard_basic");
    let ctrl_enabled = can_write && !busy;

    let cur_enabled = st.is_some_and(|s| s.keyboard.enabled);
    let cur_brightness = st.map(|s| s.keyboard.brightness).unwrap_or(0).min(4);

    let kb_enabled = st
        .map(|s| if s.keyboard.enabled { "已开启" } else { "已关闭" })
        .unwrap_or("--");
    let kb_bright = st
        .map(|s| format!("{} / 4 档", s.keyboard.brightness))
        .unwrap_or_else(|| "--".to_string());
    let kb_rgb = st
        .map(|s| {
            format!(
                "R {} · G {} · B {}",
                s.keyboard.rgb_levels.r, s.keyboard.rgb_levels.g, s.keyboard.rgb_levels.b
            )
        })
        .unwrap_or_else(|| "--".to_string());

    let mut kb_metrics = div()
        .flex()
        .gap(px(12.))
        .child(metric_tile("背光状态", kb_enabled.to_string(), palette))
        .child(metric_tile("亮度档位", kb_bright, palette))
        .child(metric_tile("单区 RGB 读数（只读）", kb_rgb, palette));

    if geek && let Some(s) = st {
        kb_metrics = kb_metrics
            .child(metric_tile("0x078C 原始值", s.keyboard.raw_hex.clone(), palette))
            .child(metric_tile(
                "0x0767 触发位",
                format!("0x{:02X}", s.keyboard.trigger_raw_0x0767),
                palette,
            ));
    }

    let toggle_cb = on_action.clone();
    let mut level_buttons = div().flex().items_center().gap(px(8.)).flex_wrap();
    let levels: [(u8, &'static str); 5] = [
        (0, "0 (关)"),
        (1, "1 档"),
        (2, "2 档"),
        (3, "3 档"),
        (4, "4 档"),
    ];
    for (lvl, label) in levels {
        let cb = on_action.clone();
        let active = if lvl == 0 {
            !cur_enabled || cur_brightness == 0
        } else {
            cur_enabled && cur_brightness == lvl
        };
        let target_enabled = lvl != 0;
        let target_brightness = lvl;
        level_buttons = level_buttons.child(
            if active {
                Button::new(("kb-lvl", lvl as usize)).primary()
            } else {
                Button::new(("kb-lvl", lvl as usize)).secondary()
            }
            .small()
            .label(label)
            .disabled(!ctrl_enabled || st.is_none())
            .on_click(move |_, _, cx| {
                cb(
                    KeyboardQuickAction::SetKeyboardBasic {
                        enabled: target_enabled,
                        brightness: target_brightness,
                    },
                    cx,
                );
            }),
        );
    }

    let kb_controls = div()
        .p(px(14.))
        .rounded(px(10.))
        .bg(palette.surface)
        .border_1()
        .border_color(palette.border)
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .flex_wrap()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(palette.fg)
                                .child("背光总开关"),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(palette.fg_subtle)
                                .child(if can_write {
                                    "直接控制 0x078C Bit1（开关已实机验证通过）"
                                } else {
                                    "请先在顶栏点击「解锁控制」后再调节开关与亮度"
                                }),
                        ),
                )
                .child(
                    Switch::new("kb-power-switch")
                        .checked(cur_enabled)
                        .disabled(!ctrl_enabled || st.is_none())
                        .label(if cur_enabled { "开启" } else { "关闭" })
                        .on_change(move |checked, _, cx| {
                            toggle_cb(
                                KeyboardQuickAction::SetKeyboardBasic {
                                    enabled: *checked,
                                    brightness: cur_brightness,
                                },
                                cx,
                            );
                        }),
                ),
        )
        .child(
            div()
                .pt(px(10.))
                .border_t_1()
                .border_color(palette.border.opacity(0.65))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .flex_wrap()
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.fg)
                        .child("亮度档位（0–4 档）"),
                )
                .child(level_buttons),
        );

    let kb_card = div()
        .w_full()
        .p(px(20.))
        .rounded(px(palette.card_radius))
        .bg(palette.card_gradient())
        .border_1()
        .border_color(palette.border)
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(
                            div()
                                .size(px(34.))
                                .rounded(px(9.))
                                .bg(palette.accent_soft)
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(
                                    Icon::new(IconName::Keyboard)
                                        .size(px(17.))
                                        .text_color(palette.accent),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(1.))
                                .child(
                                    div()
                                        .text_size(px(15.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(palette.fg)
                                        .child("单区键盘背光"),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(palette.fg_muted)
                                        .child("0x078C 开关与 0–4 档亮度已开放；RGB 调色保持只读拦截"),
                                ),
                        ),
                )
                .child(protocol_badge("已验证 0x078C", BadgeTone::Success, palette)),
        )
        .child(kb_metrics)
        .child(kb_controls)
        .child(
            div()
                .px(px(12.))
                .py(px(10.))
                .rounded(px(10.))
                .bg(palette.surface)
                .border_1()
                .border_color(palette.border)
                .text_size(px(12.))
                .text_color(palette.fg_muted)
                .child("0x078C 开关与 0–4 档亮度已解锁（亮度档位可在暗光环境下手动微调复核）；单区 RGB 调色（0x0769–0x076B）暂未生效，仍由护栏保持只读拦截。"),
        );

    let (hk_label, hk_tone, hk_desc) = match &store.hotkey_status {
        HotkeyStatus::Listening => ("监听中", BadgeTone::Success, "已接入系统热键通道，按键事件会实时同步"),
        HotkeyStatus::Connecting => ("连接中", BadgeTone::Accent, "正在后台建立热键事件订阅..."),
        HotkeyStatus::Unavailable(msg) => ("已降级", BadgeTone::Warning, msg.as_str()),
        HotkeyStatus::Stopped => ("已停止", BadgeTone::Neutral, "热键监听服务已停止"),
    };
    let last_event = store
        .last_hotkey
        .map(|ev| {
            let ts = store.last_hotkey_time.as_deref().unwrap_or("");
            format!("{} · {}", format_hotkey_event(ev), ts)
        })
        .unwrap_or_else(|| "暂无按键触发记录".to_string());

    let osd_cb = on_action.clone();
    let hotkey_card = div()
        .w_full()
        .p(px(20.))
        .rounded(px(palette.card_radius))
        .bg(palette.card_gradient())
        .border_1()
        .border_color(palette.border)
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(Icon::new(IconName::Sparkles).size(px(18.)).text_color(palette.violet))
                        .child(
                            div()
                                .text_size(px(15.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(palette.fg)
                                .child("WMI 热键与 OSD 轻提示"),
                        ),
                )
                .child(protocol_badge(hk_label, hk_tone, palette)),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(16.))
                .flex_wrap()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(palette.fg_muted)
                                .child(hk_desc.to_string()),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .font_family(MONO_FONT_FAMILY)
                                .text_color(palette.fg_subtle)
                                .child(format!("最近事件: {last_event}")),
                        ),
                )
                .child(
                    Switch::new("kb-osd-switch")
                        .checked(store.osd_enabled)
                        .label("开启热键 OSD 轻提示")
                        .on_change(move |checked, _, cx| {
                            osd_cb(KeyboardQuickAction::ToggleOsd(*checked), cx);
                        }),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .pt(px(8.))
                .border_t_1()
                .border_color(palette.border.opacity(0.65))
                .child(hotkey_row("Fn + 性能模式键", "循环切换办公 / 均衡 / 狂暴模式", "实时同步界面与托盘", palette))
                .child(hotkey_row("一键强冷键", "开启或关闭全速风扇散热", "同步强冷状态指示", palette))
                .child(hotkey_row("键盘亮度键", "调整单区背光亮度 0–4 档", "弹出档位 OSD 提示", palette))
                .child(hotkey_row("Win 键锁 / Fn 锁", "游戏防误触锁定与功能键模式切换", "弹出锁定状态提示", palette)),
        );

    div()
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(kb_card)
        .child(hotkey_card)
        .into_any_element()
}

fn metric_tile(label: &'static str, value: String, palette: &Palette) -> AnyElement {
    div()
        .flex_1()
        .min_w_0()
        .p(px(14.))
        .rounded(px(10.))
        .bg(palette.surface)
        .border_1()
        .border_color(palette.border)
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(div().text_size(px(11.5)).text_color(palette.fg_subtle).child(label))
        .child(
            div()
                .font_family(MONO_FONT_FAMILY)
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(palette.fg)
                .truncate()
                .child(value),
        )
        .into_any_element()
}

fn hotkey_row(
    key: &'static str,
    desc: &'static str,
    behavior: &'static str,
    palette: &Palette,
) -> AnyElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .px(px(10.))
        .py(px(7.))
        .rounded(px(8.))
        .bg(palette.surface)
        .border_1()
        .border_color(palette.border.opacity(0.65))
        .text_size(px(12.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(
                    div()
                        .px(px(8.))
                        .py(px(2.))
                        .rounded(px(6.))
                        .bg(palette.card_hover)
                        .font_family(MONO_FONT_FAMILY)
                        .text_size(px(11.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.fg)
                        .child(key),
                )
                .child(div().text_color(palette.fg_muted).child(desc)),
        )
        .child(div().text_color(palette.fg_subtle).child(behavior))
        .into_any_element()
}
