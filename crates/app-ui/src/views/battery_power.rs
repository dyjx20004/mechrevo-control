//! 电池与电源视图：`01 / 电池健康概览` + `02 / 充电保护策略`（3 档 `SegmentedSlider`）。

use gpui::{
    AnyElement, App, FontWeight, IntoElement, ParentElement, Styled, div, linear_color_stop,
    linear_gradient, px,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::switch::Switch;
use gpui_component::{Icon, Sizable as _};
use gpui_kit_assets::IconName;
use hw_core::registers::{BatteryMode, PerfMode};

use crate::components::segmented_slider::{SegmentOption, section_header, segmented_slider};
use crate::components::{BadgeTone, protocol_badge};
use crate::power_ctl::{CpuBoostMode, WinPowerMode};
use crate::state::{AppStore, battery_mode_label};
use crate::theme::{MONO_FONT_FAMILY, Palette, PowerSceneRule};

pub enum BatteryPowerAction {
    SetMode(BatteryMode),
    ToggleAutoRestore(bool),
    TogglePowerAuto(bool),
    SelectRuleTab(usize),
    UpdateRule { is_ac: bool, rule: PowerSceneRule },
    ApplyCurrentRuleNow,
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
    let auto_cb = on_action.clone();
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

    // 03 / 插电与拔电自动化
    let is_ac_tab = store.power_rule_tab == 0;
    let rule = if is_ac_tab {
        store.ac_rule.clone()
    } else {
        store.dc_rule.clone()
    };
    let auto_toggle_cb = on_action.clone();
    let tab_cb = on_action.clone();
    let test_cb = on_action.clone();

    let perf_opts = [
        None,
        Some(PerfMode::Office),
        Some(PerfMode::Gaming),
        Some(PerfMode::Turbo),
        Some(PerfMode::Custom),
    ];
    let perf_idx = perf_opts
        .iter()
        .position(|p| *p == rule.perf_mode)
        .unwrap_or(0);
    let r_perf = rule.clone();
    let cb_perf = on_action.clone();

    let hz_opts = [None, Some(60u32), Some(120u32), Some(240u32)];
    let hz_idx = hz_opts
        .iter()
        .position(|h| *h == rule.refresh_hz)
        .unwrap_or(0);
    let r_hz = rule.clone();
    let cb_hz = on_action.clone();

    let kb_opts = [None, Some(true), Some(false)];
    let kb_idx = kb_opts
        .iter()
        .position(|k| *k == rule.keyboard_on)
        .unwrap_or(0);
    let r_kb = rule.clone();
    let cb_kb = on_action.clone();

    let boost_opts = [
        None,
        Some(CpuBoostMode::Disabled),
        Some(CpuBoostMode::EfficientAggressive),
        Some(CpuBoostMode::Aggressive),
    ];
    let boost_idx = boost_opts
        .iter()
        .position(|b| *b == rule.cpu_boost)
        .unwrap_or(0);
    let r_boost = rule.clone();
    let cb_boost = on_action.clone();

    let wp_opts = [
        None,
        Some(WinPowerMode::BestPowerEfficiency),
        Some(WinPowerMode::Balanced),
        Some(WinPowerMode::BestPerformance),
    ];
    let wp_idx = wp_opts
        .iter()
        .position(|w| *w == rule.win_power_mode)
        .unwrap_or(0);
    let r_wp = rule.clone();
    let cb_wp = on_action;

    let cur_ac_badge = match tel.and_then(|t| t.battery.ac_online) {
        Some(true) => protocol_badge("当前：插电 (AC)", BadgeTone::Accent, palette),
        Some(false) => protocol_badge("当前：电池 (DC)", BadgeTone::Warning, palette),
        None => protocol_badge("当前：未知", BadgeTone::Neutral, palette),
    };
    let cur_perf_str = match st.and_then(|s| s.mode) {
        Some(PerfMode::Office) => "办公静音",
        Some(PerfMode::Gaming) => "均衡游戏",
        Some(PerfMode::Turbo) => "狂暴释放",
        Some(PerfMode::Custom) => "自定义",
        None => "--",
    }
    .to_string();
    let cur_hz_str = if store.display_refresh.current_hz > 0 {
        format!("{} Hz", store.display_refresh.current_hz)
    } else {
        "--".to_string()
    };
    let cur_kb_str = st
        .map(|s| if s.keyboard.enabled { "开启" } else { "关闭" })
        .unwrap_or("--")
        .to_string();
    let cur_boost_str = store
        .power_ctl
        .cpu_boost
        .map(|b| b.label())
        .unwrap_or("--")
        .to_string();
    let cur_wp_str = store
        .power_ctl
        .win_power_mode
        .map(|w| w.label())
        .unwrap_or("--")
        .to_string();

    let rule_disabled = !store.power_auto_enabled;
    let power_auto_card = div()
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
            "03",
            "插电与拔电自动化",
            Some(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(cur_ac_badge)
                    .child(
                        Switch::new("bat-power-auto-switch")
                            .checked(store.power_auto_enabled)
                            .label(if store.power_auto_enabled {
                                "已开启自动切换"
                            } else {
                                "已关闭"
                            })
                            .on_change(move |checked, _, cx| {
                                auto_toggle_cb(BatteryPowerAction::TogglePowerAuto(*checked), cx);
                            }),
                    )
                    .into_any_element(),
            ),
            palette,
        ))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .flex_wrap()
                .child(div().w(px(300.)).child(segmented_slider(
                    "bat-rule-tab-seg",
                    vec![
                        SegmentOption::new("插电时 (AC)").with_icon(IconName::Zap),
                        SegmentOption::new("拔电时 (DC)").with_icon(IconName::BatteryMedium),
                    ],
                    usize::from(!is_ac_tab),
                    false,
                    palette,
                    move |idx, cx| tab_cb(BatteryPowerAction::SelectRuleTab(idx), cx),
                )))
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(palette.fg_subtle)
                        .child("下方仅配置电源插拔触发时的预设规则，不会直接改动当前实时状态"),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(rule_row(
                    "性能模式",
                    cur_perf_str,
                    segmented_slider(
                        "bat-rule-perf-seg",
                        vec![
                            SegmentOption::new("保持不变"),
                            SegmentOption::new("办公"),
                            SegmentOption::new("均衡"),
                            SegmentOption::new("狂暴"),
                            SegmentOption::new("自定义"),
                        ],
                        perf_idx,
                        rule_disabled,
                        palette,
                        move |idx, cx| {
                            let mut next = r_perf.clone();
                            next.perf_mode = perf_opts.get(idx).copied().flatten();
                            cb_perf(
                                BatteryPowerAction::UpdateRule {
                                    is_ac: is_ac_tab,
                                    rule: next,
                                },
                                cx,
                            );
                        },
                    ),
                    palette,
                ))
                .child(rule_row(
                    "屏幕刷新率",
                    cur_hz_str,
                    segmented_slider(
                        "bat-rule-hz-seg",
                        vec![
                            SegmentOption::new("保持不变"),
                            SegmentOption::new("60 Hz"),
                            SegmentOption::new("120 Hz"),
                            SegmentOption::new("240 Hz"),
                        ],
                        hz_idx,
                        rule_disabled,
                        palette,
                        move |idx, cx| {
                            let mut next = r_hz.clone();
                            next.refresh_hz = hz_opts.get(idx).copied().flatten();
                            cb_hz(
                                BatteryPowerAction::UpdateRule {
                                    is_ac: is_ac_tab,
                                    rule: next,
                                },
                                cx,
                            );
                        },
                    ),
                    palette,
                ))
                .child(rule_row(
                    "键盘背光",
                    cur_kb_str,
                    segmented_slider(
                        "bat-rule-kb-seg",
                        vec![
                            SegmentOption::new("保持不变"),
                            SegmentOption::new("开启"),
                            SegmentOption::new("关闭"),
                        ],
                        kb_idx,
                        rule_disabled,
                        palette,
                        move |idx, cx| {
                            let mut next = r_kb.clone();
                            next.keyboard_on = kb_opts.get(idx).copied().flatten();
                            cb_kb(
                                BatteryPowerAction::UpdateRule {
                                    is_ac: is_ac_tab,
                                    rule: next,
                                },
                                cx,
                            );
                        },
                    ),
                    palette,
                ))
                .child(rule_row(
                    "CPU 睿频",
                    cur_boost_str,
                    segmented_slider(
                        "bat-rule-boost-seg",
                        vec![
                            SegmentOption::new("保持不变"),
                            SegmentOption::new("关闭"),
                            SegmentOption::new("高效积极"),
                            SegmentOption::new("积极满血"),
                        ],
                        boost_idx,
                        rule_disabled,
                        palette,
                        move |idx, cx| {
                            let mut next = r_boost.clone();
                            next.cpu_boost = boost_opts.get(idx).copied().flatten();
                            cb_boost(
                                BatteryPowerAction::UpdateRule {
                                    is_ac: is_ac_tab,
                                    rule: next,
                                },
                                cx,
                            );
                        },
                    ),
                    palette,
                ))
                .child(rule_row(
                    "Windows 电源模式",
                    cur_wp_str,
                    segmented_slider(
                        "bat-rule-wp-seg",
                        vec![
                            SegmentOption::new("保持不变"),
                            SegmentOption::new("最佳能效"),
                            SegmentOption::new("平衡"),
                            SegmentOption::new("最佳性能"),
                        ],
                        wp_idx,
                        rule_disabled,
                        palette,
                        move |idx, cx| {
                            let mut next = r_wp.clone();
                            next.win_power_mode = wp_opts.get(idx).copied().flatten();
                            cb_wp(
                                BatteryPowerAction::UpdateRule {
                                    is_ac: is_ac_tab,
                                    rule: next,
                                },
                                cx,
                            );
                        },
                    ),
                    palette,
                )),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .flex_wrap()
                .pt(px(4.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .text_size(px(11.5))
                        .text_color(palette.fg_subtle)
                        .child(Icon::new(IconName::Info).size(px(13.)).text_color(palette.fg_subtle))
                        .child("刷新率 / 睿频 / Windows 电源模式直接生效；性能模式与键盘背光需解锁控制后联动。"),
                )
                .child(
                    Button::new("bat-rule-test-now")
                        .secondary()
                        .small()
                        .label("立即测试应用当前状态规则")
                        .on_click(move |_, _, cx| test_cb(BatteryPowerAction::ApplyCurrentRuleNow, cx)),
                ),
        );

    div()
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(health_card)
        .child(policy_card)
        .child(power_auto_card)
        .into_any_element()
}

fn rule_row(
    label: &'static str,
    current_value: String,
    control: AnyElement,
    palette: &Palette,
) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(px(14.))
        .child(
            div()
                .w(px(136.))
                .flex_shrink_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(px(12.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.fg)
                        .child(label),
                )
                .child(
                    div()
                        .font_family(MONO_FONT_FAMILY)
                        .text_size(px(10.5))
                        .text_color(palette.fg_subtle)
                        .child(format!("当前: {current_value}")),
                ),
        )
        .child(div().flex_1().min_w_0().child(control))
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
