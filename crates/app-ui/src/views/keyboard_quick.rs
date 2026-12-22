//! 键盘与热键视图：清爽的单区背光只读回显 + WMI 快捷键监听与 OSD 开关。

use gpui::{AnyElement, App, FontWeight, IntoElement, ParentElement, Styled, div, px};
use gpui_component::switch::Switch;
use gpui_component::Icon;
use gpui_kit_assets::IconName;
use hw_core::HotkeyStatus;

use crate::components::{BadgeTone, protocol_badge};
use crate::state::{AppStore, format_hotkey_event};
use crate::theme::{MONO_FONT_FAMILY, Palette};

pub enum KeyboardQuickAction {
    ToggleOsd(bool),
}

pub fn render_keyboard_quick<F>(store: &AppStore, palette: &Palette, on_action: F) -> AnyElement
where
    F: Fn(KeyboardQuickAction, &mut App) + Clone + 'static,
{
    let st = store.state.as_ref();
    let geek = store.geek_mode;

    let kb_enabled = st.map(|s| if s.keyboard.enabled { "已开启" } else { "已关闭" }).unwrap_or("--");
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
        .child(metric_tile("单区 RGB 读数", kb_rgb, palette));

    if geek && let Some(s) = st {
        kb_metrics = kb_metrics
            .child(metric_tile("0x078C 原始值", s.keyboard.raw_hex.clone(), palette))
            .child(metric_tile(
                "0x0767 触发位",
                format!("0x{:02X}", s.keyboard.trigger_raw_0x0767),
                palette,
            ));
    }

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
                                .child(Icon::new(IconName::Keyboard).size(px(17.)).text_color(palette.accent)),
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
                                        .child("当前支持实时只读回显，物理 Fn 快捷键可直接调节"),
                                ),
                        ),
                )
                .child(protocol_badge("只读回显", BadgeTone::Neutral, palette)),
        )
        .child(kb_metrics)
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
                .child("单区键盘写入协议待实机单步核实后解锁；当前已安全保持只读保护，不影响使用笔记本自带背光快捷键。"),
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
