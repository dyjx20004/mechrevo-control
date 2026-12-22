//! 电池充电保护（3 列等宽卡片）与单区键盘背光（`UNVERIFIED` 透明锁定禁用）。

use gpui::{AnyElement, App, FontWeight, IntoElement, ParentElement, Styled, div, px};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::{Disableable as _, Icon, Sizable as _};
use gpui_kit_assets::IconName;
use hw_core::registers::BatteryMode;

use crate::components::{BadgeTone, protocol_badge};
use crate::state::AppStore;
use crate::theme::{MONO_FONT_FAMILY, Palette};

pub fn render_battery_keyboard<F>(store: &AppStore, palette: &Palette, on_set_battery: F) -> AnyElement
where
    F: Fn(BatteryMode, &mut App) + Clone + 'static,
{
    let st = store.state.as_ref();
    let cur_mode = st.and_then(|s| s.battery_mode);
    let raw_7a6 = st
        .map(|s| format!("0x{:02X}", s.battery_register_0x07a6))
        .unwrap_or_else(|| "--".to_string());
    let can_write = store.can_write();
    let busy = store.is_busy("battery_mode");

    let mut bat_cards = div().flex().gap(px(12.)).w_full();
    for (mode, title, bits, desc, icon) in [
        (
            BatteryMode::High,
            "高电量模式 High",
            "0x00 (Bit4-5)",
            "充至 100%，适合移动外出前满电准备",
            IconName::BatteryFull,
        ),
        (
            BatteryMode::Middle,
            "平衡模式 Middle",
            "0x10 (Bit4-5)",
            "维持中位电量，兼顾插电使用与寿命",
            IconName::BatteryMedium,
        ),
        (
            BatteryMode::Low,
            "养护模式 Low",
            "0x20 (Bit4-5)",
            "低截止阈值，适合长期插电桌面使用",
            IconName::BatteryLow,
        ),
    ] {
        let active = cur_mode == Some(mode);
        let cb = on_set_battery.clone();
        bat_cards = bat_cards.child(
            div()
                .flex_1()
                .min_w_0()
                .p(px(18.))
                .rounded(px(12.))
                .bg(if active { palette.accent_soft } else { palette.card })
                .border_1()
                .border_color(if active {
                    palette.accent_border
                } else {
                    palette.border
                })
                .flex()
                .flex_col()
                .gap(px(12.))
                .child(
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
                                    Icon::new(icon)
                                        .size(px(18.))
                                        .text_color(if active { palette.accent } else { palette.fg_muted }),
                                )
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(palette.fg)
                                        .whitespace_nowrap()
                                        .child(title),
                                ),
                        )
                        .children(if active {
                            Some(protocol_badge("当前", BadgeTone::Accent, palette))
                        } else {
                            None
                        }),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(palette.fg_muted)
                        .child(desc),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .pt(px(2.))
                        .child(
                            div()
                                .font_family(MONO_FONT_FAMILY)
                                .text_size(px(11.))
                                .text_color(palette.fg_subtle)
                                .child(bits),
                        )
                        .child(
                            if active {
                                Button::new(("bat-btn", mode as usize)).primary()
                            } else {
                                Button::new(("bat-btn", mode as usize)).secondary()
                            }
                            .xsmall()
                            .label(if active { "生效中" } else { "切换" })
                            .loading(busy)
                            .disabled(!can_write || busy || active)
                            .on_click(move |_, _, cx| cb(mode, cx)),
                        ),
                ),
        );
    }

    let tel = store.telemetry.as_ref();
    let bat_summary = {
        let mut parts = Vec::new();
        if let Some(p) = tel.and_then(|t| t.battery.percent) {
            parts.push(format!("电量 {p}%"));
        }
        if let Some(c) = tel.and_then(|t| t.battery_ec_temp_c) {
            parts.push(format!("{c:.1}°C"));
        }
        if let Some(cycles) = tel.and_then(|t| t.battery_cycle_count) {
            parts.push(format!("{cycles} 次循环"));
        }
        parts.push(format!("0x07A6: {raw_7a6}"));
        parts.join(" · ")
    };
    let battery_section = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(12.))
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
                        .child(
                            div()
                                .text_size(px(15.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(palette.fg)
                                .child("电池充电保护模式"),
                        )
                        .child(protocol_badge("VERIFIED", BadgeTone::Success, palette)),
                )
                .child(
                    div()
                        .font_family(MONO_FONT_FAMILY)
                        .text_size(px(12.))
                        .text_color(palette.fg_muted)
                        .child(bat_summary),
                ),
        )
        .child(bat_cards);

    // 单区键盘背光（UNVERIFIED 透明锁定只读区）
    let kb_raw = st
        .map(|s| s.keyboard.raw_hex.clone())
        .unwrap_or_else(|| "--".to_string());
    let kb_bright = st
        .map(|s| format!("{} / 4", s.keyboard.brightness))
        .unwrap_or_else(|| "--".to_string());
    let kb_bit4 = st
        .map(|s| if s.keyboard.setter_valid_flag_bit4 { "1" } else { "0" })
        .unwrap_or("--");
    let kb_rgb = st
        .map(|s| {
            format!(
                "R={} G={} B={}",
                s.keyboard.rgb_levels.r, s.keyboard.rgb_levels.g, s.keyboard.rgb_levels.b
            )
        })
        .unwrap_or_else(|| "--".to_string());
    let kb_trig = st
        .map(|s| format!("0x{:02X}", s.keyboard.trigger_raw_0x0767))
        .unwrap_or_else(|| "--".to_string());

    let kb_section = div()
        .w_full()
        .p(px(20.))
        .rounded(px(12.))
        .bg(palette.card)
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
                        .child(
                            Icon::new(IconName::Keyboard)
                                .size(px(18.))
                                .text_color(palette.danger),
                        )
                        .child(
                            div()
                                .text_size(px(15.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(palette.fg)
                                .child("单区键盘背光 (只读回显)"),
                        )
                        .child(protocol_badge("UNVERIFIED · 写入已锁定", BadgeTone::Danger, palette)),
                )
                .child(
                    Button::new("kb-locked-apply")
                        .small()
                        .secondary()
                        .label("写入已拦截")
                        .disabled(true),
                ),
        )
        .child(
            div()
                .p(px(12.))
                .rounded(px(8.))
                .bg(palette.danger_soft)
                .border_1()
                .border_color(palette.danger.opacity(0.32))
                .text_size(px(12.))
                .text_color(palette.fg_muted)
                .child("实机观测 0x078C=0x62(关)/0x60(开)，均 Bit4=0，与原厂反编译 setter 强制置 Bit4=1 存在差异。在人工单步实测核实前，Guard 护栏永久拦截 0x078C / 0x0767 / 0x0769–0x076B 写入。"),
        )
        .child(
            div()
                .flex()
                .gap(px(12.))
                .child(kv_box("0x078C 原始值", kb_raw, palette))
                .child(kv_box("解析亮度档位", kb_bright, palette))
                .child(kv_box("Bit4 有效标志", kb_bit4.to_string(), palette))
                .child(kv_box("RGB 通道", kb_rgb, palette))
                .child(kv_box("0x0767 触发位", kb_trig, palette)),
        );

    div()
        .flex()
        .flex_col()
        .gap(px(20.))
        .child(battery_section)
        .child(kb_section)
        .into_any_element()
}

fn kv_box(label: &'static str, value: String, palette: &Palette) -> AnyElement {
    div()
        .flex_1()
        .min_w_0()
        .p(px(12.))
        .rounded(px(8.))
        .bg(palette.surface)
        .border_1()
        .border_color(palette.border)
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(
            div()
                .text_size(px(11.))
                .text_color(palette.fg_subtle)
                .child(label),
        )
        .child(
            div()
                .font_family(MONO_FONT_FAMILY)
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(palette.fg)
                .child(value),
        )
        .into_any_element()
}
