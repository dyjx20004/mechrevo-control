//! 电池与电源视图：深度健康大卡 + 3 列充电保护策略卡片。

use gpui::{
    AnyElement, App, FontWeight, IntoElement, ParentElement, Styled, div, linear_color_stop,
    linear_gradient, px,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::{Disableable as _, Icon, Sizable as _};
use gpui_kit_assets::IconName;
use hw_core::registers::BatteryMode;

use crate::components::led_meter::led_meter_battery;
use crate::components::{BadgeTone, protocol_badge};
use crate::state::AppStore;
use crate::theme::{MONO_FONT_FAMILY, Palette, UiSkin};

pub fn render_battery_power<F>(store: &AppStore, palette: &Palette, on_set_battery: F) -> AnyElement
where
    F: Fn(BatteryMode, &mut App) + Clone + 'static,
{
    let tel = store.telemetry.as_ref();
    let st = store.state.as_ref();
    let geek = store.geek_mode;

    let pct = tel.and_then(|t| t.battery.percent);
    let pct_num = pct.unwrap_or(0);
    let pct_str = pct.map(|p| format!("{p}")).unwrap_or_else(|| "--".to_string());
    let ac_online = tel.and_then(|t| t.battery.ac_online);
    let charging = tel.and_then(|t| t.battery.charging).unwrap_or(false);
    let (status_label, status_tone) = match (ac_online, charging) {
        (Some(true), true) => ("正在充电", BadgeTone::Success),
        (Some(true), false) => ("电源直供", BadgeTone::Accent),
        (Some(false), _) => ("电池放电中", BadgeTone::Warning),
        _ => ("状态未知", BadgeTone::Neutral),
    };

    let health_str = tel
        .and_then(|t| t.battery_deep.health_percent)
        .map(|h| format!("{h:.1}%"))
        .unwrap_or_else(|| "--".to_string());
    let cap_str = match (
        tel.and_then(|t| t.battery_deep.full_charged_capacity_mwh),
        tel.and_then(|t| t.battery_deep.designed_capacity_mwh),
    ) {
        (Some(full), Some(des)) => format!("{:.1} / {:.1} Wh", full as f64 / 1000.0, des as f64 / 1000.0),
        (None, Some(des)) => format!("-- / {:.1} Wh", des as f64 / 1000.0),
        _ => "--".to_string(),
    };
    let temp_str = tel
        .and_then(|t| t.battery_ec_temp_c)
        .map(|c| format!("{c:.1} °C"))
        .unwrap_or_else(|| "--".to_string());
    let cycle_str = tel
        .and_then(|t| t.battery_cycle_count)
        .map(|c| format!("{c} 次"))
        .unwrap_or_else(|| "--".to_string());
    let volt_str = tel
        .and_then(|t| t.battery_deep.voltage_mv)
        .map(|mv| format!("{:.2} V", mv as f64 / 1000.0))
        .unwrap_or_else(|| "--".to_string());
    let rate_str = tel
        .and_then(|t| t.battery_deep.rate_mw)
        .map(|mw| {
            let w = mw as f64 / 1000.0;
            if w.abs() < 0.05 {
                "0.0 W".to_string()
            } else if w > 0.0 {
                format!("+{w:.1} W")
            } else {
                format!("{w:.1} W")
            }
        })
        .unwrap_or_else(|| "--".to_string());

    let health_card = div()
        .w_full()
        .p(px(22.))
        .rounded(px(palette.card_radius))
        .bg(palette.card_gradient())
        .border_1()
        .border_color(palette.border)
        .flex()
        .items_center()
        .gap(px(24.))
        .flex_wrap()
        .child(
            div()
                .w(px(220.))
                .flex_shrink_0()
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            Icon::new(IconName::BatteryCharging)
                                .size(px(18.))
                                .text_color(palette.success),
                        )
                        .child(
                            div()
                                .text_size(px(14.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(palette.fg)
                                .child("电池健康概览"),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(px(6.))
                        .child(
                            div()
                                .font_family(MONO_FONT_FAMILY)
                                .text_size(px(44.))
                                .line_height(px(48.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(palette.fg)
                                .child(pct_str),
                        )
                        .child(
                            div()
                                .text_size(px(18.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(palette.fg_subtle)
                                .child("%"),
                        ),
                )
                .child(if palette.skin == UiSkin::MechaHud {
                    led_meter_battery(f32::from(pct_num) / 100.0, 16, palette, 10.0)
                } else {
                    div()
                        .w_full()
                        .h(px(9.))
                        .rounded(px(999.))
                        .bg(palette.card_hover)
                        .overflow_hidden()
                        .child(
                            div()
                                .h_full()
                                .w(gpui::relative((f32::from(pct_num) / 100.0).clamp(0.0, 1.0)))
                                .bg(linear_gradient(
                                    90.0,
                                    linear_color_stop(palette.success, 0.0),
                                    linear_color_stop(palette.accent, 1.0),
                                )),
                        )
                        .into_any_element()
                })
                .child(div().flex().child(protocol_badge(status_label, status_tone, palette))),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(360.))
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(
                    div()
                        .flex()
                        .gap(px(10.))
                        .child(stat_tile("电池健康度", health_str, palette.success, palette))
                        .child(stat_tile("满充 / 设计容量", cap_str, palette.fg, palette))
                        .child(stat_tile("电芯温度 (SBS)", temp_str, palette.fg, palette)),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(10.))
                        .child(stat_tile("循环次数", cycle_str, palette.fg, palette))
                        .child(stat_tile("当前电压", volt_str, palette.fg, palette))
                        .child(stat_tile("实时功率", rate_str, palette.accent, palette)),
                ),
        );

    // 充电保护策略（3 列等宽）
    let cur_mode = st.and_then(|s| s.battery_mode);
    let can_write = store.can_write();
    let busy = store.is_busy("battery_mode");

    let mut bat_cards = div().flex().gap(px(14.)).w_full();
    for (mode, title, desc, bits, icon, tone_color) in [
        (
            BatteryMode::High,
            "长效满电 High",
            "充电至 100%，适合移动外出前准备充足续航。",
            "0x00 (Bit4-5)",
            IconName::BatteryFull,
            palette.accent,
        ),
        (
            BatteryMode::Middle,
            "平衡护电 Middle",
            "维持中位电量阈值，兼顾随时离电与电池寿命。",
            "0x10 (Bit4-5)",
            IconName::BatteryMedium,
            palette.success,
        ),
        (
            BatteryMode::Low,
            "工作站养护 Low",
            "低截止阈值保护电芯，适合长期插电桌面使用。",
            "0x20 (Bit4-5)",
            IconName::BatteryLow,
            palette.warning,
        ),
    ] {
        let active = cur_mode == Some(mode);
        let cb = on_set_battery.clone();
        bat_cards = bat_cards.child(
            div()
                .flex_1()
                .min_w_0()
                .p(px(18.))
                .rounded(px(palette.card_radius))
                .bg(if active {
                    linear_gradient(
                        150.0,
                        linear_color_stop(tone_color.opacity(0.18), 0.0),
                        linear_color_stop(palette.card_bottom, 1.0),
                    )
                    .into()
                } else {
                    palette.card_gradient()
                })
                .border_1()
                .border_color(if active {
                    tone_color.opacity(0.65)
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
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(9.))
                                .child(
                                    div()
                                        .size(px(32.))
                                        .rounded(px(9.))
                                        .bg(tone_color.opacity(0.14))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(Icon::new(icon).size(px(17.)).text_color(tone_color)),
                                )
                                .child(
                                    div()
                                        .text_size(px(14.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(palette.fg)
                                        .child(title),
                                ),
                        )
                        .children(if active {
                            Some(protocol_badge("生效中", BadgeTone::Accent, palette))
                        } else {
                            None
                        }),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .line_height(px(18.))
                        .text_color(palette.fg_muted)
                        .child(desc),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .pt(px(4.))
                        .child(if geek {
                            div()
                                .font_family(MONO_FONT_FAMILY)
                                .text_size(px(11.))
                                .text_color(palette.fg_subtle)
                                .child(bits)
                        } else {
                            div()
                        })
                        .child(
                            if active {
                                Button::new(("bat-btn", mode as usize)).primary()
                            } else {
                                Button::new(("bat-btn", mode as usize)).secondary()
                            }
                            .small()
                            .label(if active { "当前策略" } else { "切换至此" })
                            .loading(busy)
                            .disabled(!can_write || busy || active)
                            .on_click(move |_, _, cx| cb(mode, cx)),
                        ),
                ),
        );
    }

    let policy_header = div()
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .text_size(px(15.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(palette.fg)
                .child("充电保护策略"),
        )
        .children(if geek {
            st.map(|s| {
                div()
                    .font_family(MONO_FONT_FAMILY)
                    .text_size(px(12.))
                    .text_color(palette.fg_muted)
                    .child(format!("0x07A6 = 0x{:02X}", s.battery_register_0x07a6))
            })
        } else {
            None
        });

    div()
        .flex()
        .flex_col()
        .gap(px(16.))
        .child(health_card)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(12.))
                .child(policy_header)
                .child(bat_cards),
        )
        .into_any_element()
}

fn stat_tile(
    label: &'static str,
    value: String,
    value_color: gpui::Hsla,
    palette: &Palette,
) -> AnyElement {
    div()
        .flex_1()
        .min_w_0()
        .p(px(12.))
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
                .text_size(px(14.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(value_color)
                .truncate()
                .child(value),
        )
        .into_any_element()
}
