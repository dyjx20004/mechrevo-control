//! 电池与电源视图：`01 / 电池健康概览` + `02 / 充电保护策略`（3 档 `SegmentedSlider`）。

use gpui::{
    AnyElement, App, FontWeight, IntoElement, ParentElement, Styled, div, linear_color_stop,
    linear_gradient, px,
};
use gpui_component::switch::Switch;
use gpui_kit_assets::IconName;
use hw_core::registers::BatteryMode;

use crate::components::segmented_slider::{SegmentOption, section_header, segmented_slider};
use crate::components::{BadgeTone, protocol_badge};
use crate::state::{AppStore, battery_mode_label};
use crate::theme::{MONO_FONT_FAMILY, Palette};

pub enum BatteryPowerAction {
    SetMode(BatteryMode),
    ToggleAutoRestore(bool),
}

pub fn render_battery_power<F>(store: &AppStore, palette: &Palette, on_action: F) -> AnyElement
where
    F: Fn(BatteryPowerAction, &mut App) + Clone + 'static,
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
        (Some(full), Some(des)) => {
            format!("{:.1} / {:.1} Wh", full as f64 / 1000.0, des as f64 / 1000.0)
        }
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
        .p(px(20.))
        .rounded(px(palette.card_radius))
        .bg(palette.card)
        .border_1()
        .border_color(palette.border)
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(section_header(
            "01",
            "电池健康概览",
            Some(protocol_badge(status_label, status_tone, palette)),
            palette,
        ))
        .child(
            div()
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
                        .child(
                            div()
                                .w_full()
                                .h(px(7.))
                                .rounded(px(999.))
                                .bg(palette.track_bg)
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
                                ),
                        ),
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
                ),
        );

    // 02 / 充电保护策略（3 档 SegmentedSlider：长效满电 | 平衡护电 | 工作站养护）
    let cur_mode = st.and_then(|s| s.battery_mode);
    let can_write = store.can_write();
    let busy = store.is_busy("battery_mode");
    let modes_order = [BatteryMode::High, BatteryMode::Middle, BatteryMode::Low];
    let selected_idx = match cur_mode {
        Some(BatteryMode::High) => 0,
        Some(BatteryMode::Middle) => 1,
        Some(BatteryMode::Low) => 2,
        None => 0,
    };
    let policy_advice = match cur_mode {
        Some(BatteryMode::High) => "充电至 100%，适合移动办公或外出差旅前储备充足续航。",
        Some(BatteryMode::Middle) => "维持中位电量阈值，兼顾日常随时离电使用与电池长期寿命。",
        Some(BatteryMode::Low) => "低截止阈值保护电芯，适合长期插电固定在桌面使用，显著减缓老化。",
        None => "正在读取电池健康保护寄存器状态...",
    };

    let cb = on_action.clone();
    let auto_cb = on_action;
    let saved_hint = match store.saved_battery_mode {
        Some(m) => format!("已记住：{}", battery_mode_label(m)),
        None => "切换一次策略即自动记住".to_string(),
    };
    let policy_card = div()
        .w_full()
        .p(px(20.))
        .rounded(px(palette.card_radius))
        .bg(palette.card)
        .border_1()
        .border_color(palette.border)
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(section_header(
            "02",
            "充电保护策略",
            if geek {
                st.map(|s| {
                    div()
                        .font_family(MONO_FONT_FAMILY)
                        .text_size(px(12.))
                        .text_color(palette.fg_muted)
                        .child(format!("0x07A6 = 0x{:02X}", s.battery_register_0x07a6))
                        .into_any_element()
                })
            } else {
                None
            },
            palette,
        ))
        .child(segmented_slider(
            "bat-policy-seg",
            vec![
                SegmentOption::new("长效满电").with_icon(IconName::BatteryFull),
                SegmentOption::new("平衡护电").with_icon(IconName::BatteryMedium),
                SegmentOption::new("工作站养护").with_icon(IconName::BatteryLow),
            ],
            selected_idx,
            !can_write || busy,
            palette,
            move |idx, cx| {
                if let Some(&mode) = modes_order.get(idx) {
                    cb(BatteryPowerAction::SetMode(mode), cx);
                }
            },
        ))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(16.))
                .flex_wrap()
                .pt(px(2.))
                .child(
                    Switch::new("bat-auto-restore")
                        .checked(store.auto_restore_battery_mode)
                        .label("启动时自动恢复上次策略（防止重启后 EC 重置）")
                        .on_change(move |checked, _, cx| {
                            auto_cb(BatteryPowerAction::ToggleAutoRestore(*checked), cx);
                        }),
                )
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(palette.fg_subtle)
                        .child(saved_hint),
                ),
        )
        .child(
            div()
                .px(px(12.))
                .py(px(9.))
                .rounded(px(8.))
                .bg(palette.surface_elevated)
                .text_size(px(12.))
                .text_color(palette.fg_muted)
                .child(policy_advice),
        );

    div()
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(health_card)
        .child(policy_card)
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
        .p(px(13.))
        .rounded(px(8.))
        .bg(palette.surface_elevated)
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
