//! 总览仪表盘：2×2 KPI 卡 + 60 点实时折线 + 底部快捷模式与强冷控制条。

use gpui::{AnyElement, App, FontWeight, IntoElement, ParentElement, Styled, div, px};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::{Disableable as _, Sizable as _};
use gpui_kit_assets::IconName;
use hw_core::registers::{PerfMode, PowerLimits};

use crate::components::kpi_card::{KpiCardProps, render_kpi_card};
use crate::components::sparkline::sparkline;
use crate::components::{BadgeTone, protocol_badge};
use crate::state::{AppStore, effective_pl_for_draft};
use crate::theme::{MONO_FONT_FAMILY, Palette};

pub enum OverviewAction {
    SetMode(PerfMode),
    ToggleFanBoost,
}

pub fn render_overview<F>(store: &AppStore, palette: &Palette, on_action: F) -> AnyElement
where
    F: Fn(OverviewAction, &mut App) + Clone + 'static,
{
    let tel = store.telemetry.as_ref();
    let st = store.state.as_ref();

    // KPI 1: CPU
    let cpu_temp = tel.map(|t| format!("{}", t.cpu_temp)).unwrap_or_else(|| "--".to_string());
    let cpu_usage = tel.map(|t| format!("{:.1}%", t.cpu_usage)).unwrap_or_else(|| "--".to_string());
    let cpu_cores = tel.map(|t| format!("{} 线程", t.cpu_logical_cores)).unwrap_or_else(|| "--".to_string());
    let cpu_card = render_kpi_card(
        KpiCardProps {
            label: "CPU · Ryzen 7 8845H",
            hero: cpu_temp,
            unit: "°C (候选)",
            icon: IconName::Cpu,
            icon_color: palette.accent,
            icon_bg: palette.accent_soft,
            badge: Some(protocol_badge("UNVERIFIED", BadgeTone::Danger, palette)),
            rows: vec![
                ("处理器占用", cpu_usage),
                ("逻辑核心", cpu_cores),
                ("温度来源", "EC 0x043E (待实测)".to_string()),
            ],
            footer: Some(
                sparkline(&store.history.cpu_usage, palette.accent, Some(0.0), Some(100.0), 38.0)
                    .into_any_element(),
            ),
        },
        palette,
    );

    // KPI 2: GPU（区分 NVML 在线与 D3Cold 休眠/不可用降级态）
    let (gpu_hero, gpu_unit, gpu_badge, gpu_rows) = match tel {
        Some(t) if t.nvml.available => (
            format!("{}", t.gpu_temp),
            "°C",
            protocol_badge("NVML 在线", BadgeTone::Success, palette),
            vec![
                (
                    "瞬时功耗",
                    t.nvml
                        .power_w
                        .map(|w| format!("{w:.1} W"))
                        .unwrap_or_else(|| "--".to_string()),
                ),
                (
                    "核心负载 / 频率",
                    format!(
                        "{}% · {} MHz",
                        t.nvml.utilization_gpu_pct.unwrap_or(0),
                        t.nvml.core_clock_mhz.unwrap_or(0)
                    ),
                ),
                (
                    "显存占用",
                    match (t.nvml.memory_used_mb, t.nvml.memory_total_mb) {
                        (Some(u), Some(tot)) => format!("{u:.0} / {tot:.0} MB"),
                        _ => "--".to_string(),
                    },
                ),
            ],
        ),
        Some(t) => (
            "休眠".to_string(),
            "D3Cold",
            protocol_badge("NVML 暂不可用", BadgeTone::Warning, palette),
            vec![
                ("EC 温度候选", format!("{} °C (0x044F)", t.ec_gpu_temp_candidate)),
                (
                    "状态说明",
                    "独显可能处于 D3Cold 节能，唤醒后自动恢复".to_string(),
                ),
                ("回退来源", "ec_candidate:0x044F".to_string()),
            ],
        ),
        None => (
            "--".to_string(),
            "°C",
            protocol_badge("加载中", BadgeTone::Neutral, palette),
            vec![
                ("瞬时功耗", "--".to_string()),
                ("核心负载", "--".to_string()),
                ("显存占用", "--".to_string()),
            ],
        ),
    };
    let gpu_card = render_kpi_card(
        KpiCardProps {
            label: "GPU · RTX 4060 Laptop",
            hero: gpu_hero,
            unit: gpu_unit,
            icon: IconName::Activity,
            icon_color: palette.violet,
            icon_bg: palette.violet.opacity(0.14),
            badge: Some(gpu_badge),
            rows: gpu_rows,
            footer: Some(
                sparkline(&store.history.gpu_temp, palette.violet, Some(25.0), Some(95.0), 38.0)
                    .into_any_element(),
            ),
        },
        palette,
    );

    // KPI 3: 双风扇 RPM
    let fan_cpu = tel.map(|t| t.cpu_fan_rpm).unwrap_or(0);
    let fan_gpu = tel.map(|t| t.gpu_fan_rpm).unwrap_or(0);
    let fan_boost = st.is_some_and(|s| s.fan_boost);
    let fan_card = render_kpi_card(
        KpiCardProps {
            label: "散热系统 · 双风扇",
            hero: format!("{fan_cpu}"),
            unit: "RPM (CPU)",
            icon: IconName::Fan,
            icon_color: if fan_boost { palette.danger } else { palette.success },
            icon_bg: if fan_boost {
                palette.danger_soft
            } else {
                palette.success_soft
            },
            badge: Some(if fan_boost {
                protocol_badge("强冷开启", BadgeTone::Danger, palette)
            } else if st.is_some_and(|s| s.ramfan1p5.enabled) {
                protocol_badge("RamFan1p5", BadgeTone::Accent, palette)
            } else {
                protocol_badge("EC 自动", BadgeTone::Success, palette)
            }),
            rows: vec![
                ("GPU 副风扇", format!("{fan_gpu} RPM (0x046C/0x046B)")),
                (
                    "控制字节 0x0751",
                    st.map(|s| format!("0x{:02X}", s.mode_register_0x0751))
                        .unwrap_or_else(|| "--".to_string()),
                ),
                (
                    "RamFan1p5 0x07C6",
                    st.map(|s| format!("0x{:02X}", s.ramfan1p5.raw_0x07c6))
                        .unwrap_or_else(|| "--".to_string()),
                ),
            ],
            footer: Some(
                sparkline(&store.history.cpu_fan, palette.success, Some(0.0), Some(6000.0), 38.0)
                    .into_any_element(),
            ),
        },
        palette,
    );

    // KPI 4: 电源与内存
    let mem_pct_val = tel.and_then(|t| t.memory.percent);
    let mem_pct = mem_pct_val
        .map(|p| format!("{p:.1}"))
        .unwrap_or_else(|| "--".to_string());
    let mem_used_gb = tel
        .and_then(|t| match (t.memory.used_mb, t.memory.total_mb) {
            (Some(u), Some(tot)) => Some(format!("{:.1} / {:.1} GB", u / 1024.0, tot / 1024.0)),
            _ => None,
        })
        .unwrap_or_else(|| "--".to_string());
    let bat_text = match (
        tel.and_then(|t| t.battery.percent),
        tel.and_then(|t| t.battery_cycle_count),
    ) {
        (Some(p), Some(c)) => format!("{p}% · {c} 次循环"),
        (Some(p), None) => format!("{p}%"),
        (None, Some(c)) => format!("-- · {c} 次循环"),
        (None, None) => "--".to_string(),
    };
    let ac_text = match tel.and_then(|t| t.battery.ac_online) {
        Some(true) => "AC 已接入",
        Some(false) => "电池供电",
        None => "未知",
    };
    let bat_temp = tel
        .and_then(|t| t.battery_ec_temp_c)
        .map(|c| format!("{c:.1} °C"))
        .unwrap_or_else(|| "--".to_string());
    let sys_card = render_kpi_card(
        KpiCardProps {
            label: "电源与内存",
            hero: mem_pct,
            unit: "% RAM",
            icon: IconName::MemoryStick,
            icon_color: palette.warning,
            icon_bg: palette.warning_soft,
            badge: Some(protocol_badge(ac_text, BadgeTone::Warning, palette)),
            rows: vec![
                ("物理内存", mem_used_gb),
                ("电池电量", bat_text),
                ("电池温度 (EC)", bat_temp),
            ],
            footer: Some(
                div()
                    .w_full()
                    .h(px(38.))
                    .flex()
                    .flex_col()
                    .justify_end()
                    .gap(px(6.))
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .text_size(px(11.5))
                            .text_color(palette.fg_subtle)
                            .child("内存使用进度")
                            .child(
                                div()
                                    .font_family(MONO_FONT_FAMILY)
                                    .child(
                                        mem_pct_val
                                            .map(|p| format!("{p:.0}%"))
                                            .unwrap_or_else(|| "--".to_string()),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .h(px(7.))
                            .rounded(px(999.))
                            .bg(palette.card_hover)
                            .overflow_hidden()
                            .child(
                                div()
                                    .h_full()
                                    .w(gpui::relative(
                                        (mem_pct_val.map(|p| p as f32 / 100.0).unwrap_or(0.0))
                                            .clamp(0.0, 1.0),
                                    ))
                                    .bg(palette.warning),
                            ),
                    )
                    .into_any_element(),
            ),
        },
        palette,
    );

    // 底部快捷控制条
    let active_mode = st.and_then(|s| s.mode);
    let can_write = store.can_write();
    let busy_mode = store.is_busy("set_mode");
    let busy_boost = store.is_busy("fan_boost");
    let pl_summary = st
        .map(|s| {
            if s.mode != Some(PerfMode::Custom)
                && s.power_limits == (PowerLimits { pl1: 0, pl2: 0, pl4: 0 })
            {
                let r = effective_pl_for_draft(s);
                format!("EC 内置预设 · 参考 {}/{}/{}W", r.pl1, r.pl2, r.pl4)
            } else {
                format!(
                    "PL1 {}W · PL2 {}W · PL4 {}W",
                    s.power_limits.pl1, s.power_limits.pl2, s.power_limits.pl4
                )
            }
        })
        .unwrap_or_else(|| "PL --".to_string());

    let mut quick_bar = div()
        .w_full()
        .p(px(12.))
        .rounded(px(12.))
        .bg(palette.card)
        .border_1()
        .border_color(palette.border)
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
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(palette.fg)
                        .child("快捷性能切换"),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .font_family(MONO_FONT_FAMILY)
                        .text_color(palette.fg_muted)
                        .child(pl_summary),
                ),
        );

    let mut actions = div().flex().items_center().gap(px(8.));
    for (mode, label) in [
        (PerfMode::Office, "安静 Office"),
        (PerfMode::Gaming, "均衡 Gaming"),
        (PerfMode::Turbo, "狂暴 Turbo"),
    ] {
        let is_active = active_mode == Some(mode);
        let cb = on_action.clone();
        let mut btn = Button::new(("ov-mode", mode as usize))
            .small()
            .label(label)
            .loading(busy_mode)
            .disabled(!can_write || busy_mode)
            .on_click(move |_, _, cx| cb(OverviewAction::SetMode(mode), cx));
        btn = if is_active {
            btn.primary()
        } else {
            btn.secondary()
        };
        actions = actions.child(btn);
    }

    let boost_cb = on_action.clone();
    let mut boost_btn = Button::new("ov-boost")
        .small()
        .label(if fan_boost { "关闭强冷" } else { "一键强冷" })
        .loading(busy_boost)
        .disabled(!can_write || busy_boost)
        .on_click(move |_, _, cx| boost_cb(OverviewAction::ToggleFanBoost, cx));
    boost_btn = if fan_boost {
        boost_btn.danger()
    } else {
        boost_btn.outline()
    };
    actions = actions.child(boost_btn);
    quick_bar = quick_bar.child(actions);

    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(
            div()
                .flex()
                .gap(px(12.))
                .child(div().flex_1().min_w_0().child(cpu_card))
                .child(div().flex_1().min_w_0().child(gpu_card)),
        )
        .child(
            div()
                .flex()
                .gap(px(12.))
                .child(div().flex_1().min_w_0().child(fan_card))
                .child(div().flex_1().min_w_0().child(sys_card)),
        )
        .child(quick_bar)
        .into_any_element()
}
