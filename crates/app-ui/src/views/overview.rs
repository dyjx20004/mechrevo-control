//! 总览视图：Hero 场景控制栏 + Bento 核心遥测网格（3 列 + 2 列）。

use gpui::{AnyElement, App, FontWeight, IntoElement, ParentElement, Styled, div, px};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::{Disableable as _, Icon, Sizable as _};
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
    SetRefreshRate(u32),
    ApplyProfile(String),
    GoToFanCurve,
}

fn mode_display_name(mode: Option<PerfMode>) -> &'static str {
    match mode {
        Some(PerfMode::Office) => "办公静音",
        Some(PerfMode::Gaming) => "均衡游戏",
        Some(PerfMode::Turbo) => "狂暴释放",
        Some(PerfMode::Custom) => "自定义模式",
        None => "未知模式",
    }
}

pub fn render_overview<F>(store: &AppStore, palette: &Palette, on_action: F) -> AnyElement
where
    F: Fn(OverviewAction, &mut App) + Clone + 'static,
{
    let tel = store.telemetry.as_ref();
    let st = store.state.as_ref();
    let geek = store.geek_mode;

    let active_mode = st.and_then(|s| s.mode);
    let can_write = store.can_write();
    let busy_mode = store.is_busy("set_mode");
    let busy_boost = store.is_busy("fan_boost");
    let fan_boost = st.is_some_and(|s| s.fan_boost);

    // ------------------------------------------------------------------
    // 1. 顶部 Hero 场景栏（性能模式一键药丸 + 强冷 + 刷新率 + 场景方案）
    // ------------------------------------------------------------------
    let pl_summary = st
        .map(|s| {
            if s.mode != Some(PerfMode::Custom)
                && s.power_limits == (PowerLimits { pl1: 0, pl2: 0, pl4: 0 })
            {
                let r = effective_pl_for_draft(s);
                format!("参考功耗 {}/{}/{}W", r.pl1, r.pl2, r.pl4)
            } else {
                format!(
                    "PL1 {}W · PL2 {}W · PL4 {}W",
                    s.power_limits.pl1, s.power_limits.pl2, s.power_limits.pl4
                )
            }
        })
        .unwrap_or_else(|| "正在同步功耗策略...".to_string());

    let mut mode_pills = div().flex().items_center().gap(px(6.)).flex_wrap();
    for (mode, label, icon) in [
        (PerfMode::Office, "办公", IconName::Leaf),
        (PerfMode::Gaming, "均衡", IconName::Gauge),
        (PerfMode::Turbo, "狂暴", IconName::Zap),
        (PerfMode::Custom, "自定义", IconName::SlidersHorizontal),
    ] {
        let is_active = active_mode == Some(mode);
        let cb = on_action.clone();
        let mut btn = Button::new(("hero-mode", mode as usize))
            .small()
            .icon(icon)
            .label(label)
            .loading(busy_mode)
            .disabled(!can_write || busy_mode)
            .on_click(move |_, _, cx| {
                if mode == PerfMode::Custom {
                    cb(OverviewAction::GoToFanCurve, cx);
                } else {
                    cb(OverviewAction::SetMode(mode), cx);
                }
            });
        btn = if is_active {
            btn.primary()
        } else {
            btn.secondary()
        };
        mode_pills = mode_pills.child(btn);
    }

    let boost_cb = on_action.clone();
    let mut boost_btn = Button::new("hero-boost")
        .small()
        .icon(IconName::Fan)
        .label(if fan_boost { "强冷中" } else { "一键强冷" })
        .loading(busy_boost)
        .disabled(!can_write || busy_boost)
        .on_click(move |_, _, cx| boost_cb(OverviewAction::ToggleFanBoost, cx));
    boost_btn = if fan_boost {
        boost_btn.danger()
    } else {
        boost_btn.outline()
    };
    mode_pills = mode_pills.child(boost_btn);

    let dr = &store.display_refresh;
    let mut hz_pills = div().flex().items_center().gap(px(6.));
    for hz in dr.quick_presets() {
        let is_cur = dr.current_hz == hz;
        let cb = on_action.clone();
        hz_pills = hz_pills.child(
            if is_cur {
                Button::new(("hero-hz", hz as usize)).primary()
            } else {
                Button::new(("hero-hz", hz as usize)).ghost()
            }
            .xsmall()
            .label(format!("{hz} Hz"))
            .on_click(move |_, _, cx| cb(OverviewAction::SetRefreshRate(hz), cx)),
        );
    }

    let mut profile_pills = div().flex().items_center().gap(px(6.)).flex_wrap();
    for (idx, prof) in store.profiles.iter().take(4).enumerate() {
        let pid = prof.id.clone();
        let cb = on_action.clone();
        profile_pills = profile_pills.child(
            Button::new(("hero-prof", idx))
                .xsmall()
                .secondary()
                .icon(IconName::Sparkles)
                .label(prof.name.clone())
                .disabled(!can_write)
                .on_click(move |_, _, cx| cb(OverviewAction::ApplyProfile(pid.clone()), cx)),
        );
    }

    let hero_card = div()
        .w_full()
        .p(px(18.))
        .rounded(px(14.))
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
                .gap(px(16.))
                .flex_wrap()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .child(
                            div()
                                .size(px(42.))
                                .rounded(px(12.))
                                .bg(palette.accent_soft)
                                .border_1()
                                .border_color(palette.accent_border)
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(Icon::new(IconName::Gauge).size(px(20.)).text_color(palette.accent)),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.))
                                        .child(
                                            div()
                                                .text_size(px(18.))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(palette.fg)
                                                .child(mode_display_name(active_mode)),
                                        )
                                        .children(if fan_boost {
                                            Some(protocol_badge("强冷开启", BadgeTone::Danger, palette))
                                        } else {
                                            Some(protocol_badge(
                                                if store.is_read_only() {
                                                    "只读观察中"
                                                } else {
                                                    "实时可控"
                                                },
                                                if store.is_read_only() {
                                                    BadgeTone::Neutral
                                                } else {
                                                    BadgeTone::Success
                                                },
                                                palette,
                                            ))
                                        }),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .font_family(MONO_FONT_FAMILY)
                                        .text_color(palette.fg_muted)
                                        .child(pl_summary),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .px(px(10.))
                        .py(px(6.))
                        .rounded(px(10.))
                        .bg(palette.surface)
                        .border_1()
                        .border_color(palette.border)
                        .child(Icon::new(IconName::Monitor).size(px(14.)).text_color(palette.fg_muted))
                        .child(hz_pills),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .pt(px(10.))
                .border_t_1()
                .border_color(palette.border.opacity(0.65))
                .flex_wrap()
                .child(mode_pills)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(palette.fg_subtle)
                                .child("快捷方案"),
                        )
                        .child(profile_pills),
                ),
        );

    // ------------------------------------------------------------------
    // 2. 第一行 3 列：CPU / GPU / 双风扇
    // ------------------------------------------------------------------
    let cpu_hero = tel
        .map(|t| match (t.cpu_temp_verified, t.cpu_temp_c) {
            (true, Some(c)) => format!("{c:.1}"),
            (_, Some(c)) => format!("{c:.0}"),
            _ => format!("{}", t.cpu_temp),
        })
        .unwrap_or_else(|| "--".to_string());
    let cpu_badge = match tel {
        Some(t) if t.cpu_temp_verified => Some(protocol_badge("Thermal Zone", BadgeTone::Success, palette)),
        Some(_) => Some(protocol_badge("EC 候选", BadgeTone::Warning, palette)),
        None => None,
    };
    let cpu_usage = tel
        .map(|t| format!("{:.1}%", t.cpu_usage))
        .unwrap_or_else(|| "--".to_string());
    let cpu_cores = tel
        .map(|t| format!("{} 线程", t.cpu_logical_cores))
        .unwrap_or_else(|| "--".to_string());
    let cpu_pl_line = st
        .map(|s| {
            let r = effective_pl_for_draft(s);
            format!("{} / {} / {} W", r.pl1, r.pl2, r.pl4)
        })
        .unwrap_or_else(|| "--".to_string());
    let mut cpu_rows = vec![
        ("处理器占用", cpu_usage),
        ("功耗墙 (1/2/4)", cpu_pl_line),
        ("逻辑核心", cpu_cores),
    ];
    if geek && let Some(t) = tel {
        cpu_rows.push(("EC 候选 0x043E", format!("{} °C", t.ec_cpu_temp_candidate)));
    }
    let cpu_card = render_kpi_card(
        KpiCardProps {
            label: "CPU · 处理器",
            hero: cpu_hero,
            unit: "°C",
            icon: IconName::Cpu,
            icon_color: palette.accent,
            icon_bg: palette.accent_soft,
            badge: cpu_badge,
            rows: cpu_rows,
            footer: Some(
                sparkline(&store.history.cpu_usage, palette.accent, Some(0.0), Some(100.0), 42.0)
                    .into_any_element(),
            ),
        },
        palette,
    );

    let (gpu_hero, gpu_unit, gpu_badge, mut gpu_rows) = match tel {
        Some(t) if t.nvml.available => (
            format!("{}", t.gpu_temp),
            "°C",
            Some(protocol_badge("在线", BadgeTone::Success, palette)),
            vec![
                (
                    "实时功耗",
                    t.nvml
                        .power_w
                        .map(|w| format!("{w:.1} W"))
                        .unwrap_or_else(|| "--".to_string()),
                ),
                (
                    "负载 / 频率",
                    format!(
                        "{}% · {} MHz",
                        t.nvml.utilization_gpu_pct.unwrap_or(0),
                        t.nvml.core_clock_mhz.unwrap_or(0)
                    ),
                ),
                (
                    "显存占用",
                    match (t.nvml.memory_used_mb, t.nvml.memory_total_mb) {
                        (Some(u), Some(tot)) => format!("{:.1} / {:.1} GB", u / 1024.0, tot / 1024.0),
                        _ => "--".to_string(),
                    },
                ),
            ],
        ),
        Some(_) => (
            "休眠".to_string(),
            "D3Cold",
            Some(protocol_badge("节能中", BadgeTone::Neutral, palette)),
            vec![
                ("工作状态", "独显已进入低功耗休眠".to_string()),
                ("实时功耗", "0 W (待机)".to_string()),
                ("唤醒提示", "运行图形任务后自动恢复".to_string()),
            ],
        ),
        None => (
            "--".to_string(),
            "°C",
            None,
            vec![
                ("实时功耗", "--".to_string()),
                ("负载 / 频率", "--".to_string()),
                ("显存占用", "--".to_string()),
            ],
        ),
    };
    if geek && let Some(t) = tel {
        gpu_rows.push(("EC 候选 0x044F", format!("{} °C", t.ec_gpu_temp_candidate)));
    }
    let gpu_card = render_kpi_card(
        KpiCardProps {
            label: "GPU · RTX 4060",
            hero: gpu_hero,
            unit: gpu_unit,
            icon: IconName::Layers,
            icon_color: palette.violet,
            icon_bg: palette.violet.opacity(0.14),
            badge: gpu_badge,
            rows: gpu_rows,
            footer: Some(
                sparkline(&store.history.gpu_temp, palette.violet, Some(25.0), Some(95.0), 42.0)
                    .into_any_element(),
            ),
        },
        palette,
    );

    let fan_cpu = tel.map(|t| t.cpu_fan_rpm).unwrap_or(0);
    let fan_gpu = tel.map(|t| t.gpu_fan_rpm).unwrap_or(0);
    let fan_badge = if fan_boost {
        Some(protocol_badge("强冷", BadgeTone::Danger, palette))
    } else if st.is_some_and(|s| s.ramfan1p5.enabled) {
        Some(protocol_badge("自定义曲线", BadgeTone::Accent, palette))
    } else {
        Some(protocol_badge("智能温控", BadgeTone::Success, palette))
    };
    let mut fan_rows = vec![
        ("GPU 副风扇", format!("{fan_gpu} RPM")),
        (
            "温控策略",
            if fan_boost {
                "全速散热".to_string()
            } else if st.is_some_and(|s| s.ramfan1p5.enabled) {
                "16 档自定义".to_string()
            } else {
                "EC 智能调速".to_string()
            },
        ),
        (
            "曲线状态",
            if store.draft_fan.dirty {
                "有未保存草稿".to_string()
            } else {
                "已同步".to_string()
            },
        ),
    ];
    if geek && let Some(s) = st {
        fan_rows.push((
            "0x0751 / 0x07C6",
            format!("0x{:02X} / 0x{:02X}", s.mode_register_0x0751, s.ramfan1p5.raw_0x07c6),
        ));
    }
    let fan_card = render_kpi_card(
        KpiCardProps {
            label: "散热 · 双风扇",
            hero: format!("{fan_cpu}"),
            unit: "RPM (CPU)",
            icon: IconName::Fan,
            icon_color: if fan_boost { palette.danger } else { palette.success },
            icon_bg: if fan_boost {
                palette.danger_soft
            } else {
                palette.success_soft
            },
            badge: fan_badge,
            rows: fan_rows,
            footer: Some(
                sparkline(&store.history.cpu_fan, palette.success, Some(0.0), Some(6000.0), 42.0)
                    .into_any_element(),
            ),
        },
        palette,
    );

    // ------------------------------------------------------------------
    // 3. 第二行 2 列：电池与电源 / 内存与存储
    // ------------------------------------------------------------------
    let bat_pct = tel
        .and_then(|t| t.battery.percent)
        .map(|p| format!("{p}"))
        .unwrap_or_else(|| "--".to_string());
    let ac_online = tel.and_then(|t| t.battery.ac_online);
    let charging = tel.and_then(|t| t.battery.charging).unwrap_or(false);
    let bat_badge = match (ac_online, charging) {
        (Some(true), true) => Some(protocol_badge("充电中", BadgeTone::Success, palette)),
        (Some(true), false) => Some(protocol_badge("电源直供", BadgeTone::Accent, palette)),
        (Some(false), _) => Some(protocol_badge("电池供电", BadgeTone::Warning, palette)),
        _ => None,
    };
    let bat_temp = tel
        .and_then(|t| t.battery_ec_temp_c)
        .map(|c| format!("{c:.1} °C"))
        .unwrap_or_else(|| "--".to_string());
    let bat_health = tel
        .and_then(|t| t.battery_deep.health_percent)
        .map(|h| format!("{h:.1}%"))
        .unwrap_or_else(|| "--".to_string());
    let bat_cycle = tel
        .and_then(|t| t.battery_cycle_count)
        .map(|c| format!("{c} 次"))
        .unwrap_or_else(|| "--".to_string());
    let bat_rate = tel
        .and_then(|t| t.battery_deep.rate_mw)
        .map(|mw| {
            let w = mw as f64 / 1000.0;
            if w.abs() < 0.05 {
                "0.0 W (静置)".to_string()
            } else if w > 0.0 {
                format!("+{w:.1} W 充入")
            } else {
                format!("{w:.1} W 放电")
            }
        })
        .unwrap_or_else(|| "--".to_string());
    let bat_pct_num = tel.and_then(|t| t.battery.percent).unwrap_or(0);
    let bat_card = render_kpi_card(
        KpiCardProps {
            label: "电池与电源",
            hero: bat_pct,
            unit: "% 电量",
            icon: IconName::BatteryCharging,
            icon_color: palette.success,
            icon_bg: palette.success_soft,
            badge: bat_badge,
            rows: vec![
                ("健康度 / 循环", format!("{bat_health} · {bat_cycle}")),
                ("电池温度", bat_temp),
                ("充放电功率", bat_rate),
            ],
            footer: Some(
                div()
                    .w_full()
                    .h(px(7.))
                    .rounded(px(999.))
                    .bg(palette.card_hover)
                    .overflow_hidden()
                    .child(
                        div()
                            .h_full()
                            .w(gpui::relative((f32::from(bat_pct_num) / 100.0).clamp(0.0, 1.0)))
                            .bg(palette.success),
                    )
                    .into_any_element(),
            ),
        },
        palette,
    );

    let mem_pct_val = tel.and_then(|t| t.memory.percent);
    let mem_hero = mem_pct_val
        .map(|p| format!("{p:.1}"))
        .unwrap_or_else(|| "--".to_string());
    let mem_gb = tel
        .and_then(|t| match (t.memory.used_mb, t.memory.total_mb) {
            (Some(u), Some(tot)) => Some(format!("{:.1} / {:.1} GB", u / 1024.0, tot / 1024.0)),
            _ => None,
        })
        .unwrap_or_else(|| "--".to_string());
    let mut mem_rows = vec![("物理内存", mem_gb)];
    if let Some(t) = tel {
        if t.disks.is_empty() {
            mem_rows.push(("NVMe 存储", "暂未检测到磁盘".to_string()));
        } else {
            for d in t.disks.iter().take(2) {
                let val = match d.temperature_c {
                    Some(c) => format!("{} · {}°C", shorten_disk_model(&d.model), c),
                    None => shorten_disk_model(&d.model),
                };
                let label = if d.index == 0 {
                    "硬盘 0 (NVMe)"
                } else {
                    "硬盘 1 (NVMe)"
                };
                mem_rows.push((label, val));
            }
        }
    }
    let mem_card = render_kpi_card(
        KpiCardProps {
            label: "内存与存储",
            hero: mem_hero,
            unit: "% RAM",
            icon: IconName::HardDrive,
            icon_color: palette.warning,
            icon_bg: palette.warning_soft,
            badge: Some(protocol_badge("DDR5", BadgeTone::Warning, palette)),
            rows: mem_rows,
            footer: Some(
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
                                mem_pct_val.map(|p| p as f32 / 100.0).unwrap_or(0.0).clamp(0.0, 1.0),
                            ))
                            .bg(palette.warning),
                    )
                    .into_any_element(),
            ),
        },
        palette,
    );

    div()
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(hero_card)
        .child(
            div()
                .flex()
                .gap(px(14.))
                .child(div().flex_1().min_w_0().child(cpu_card))
                .child(div().flex_1().min_w_0().child(gpu_card))
                .child(div().flex_1().min_w_0().child(fan_card)),
        )
        .child(
            div()
                .flex()
                .gap(px(14.))
                .child(div().flex_1().min_w_0().child(bat_card))
                .child(div().flex_1().min_w_0().child(mem_card)),
        )
        .into_any_element()
}

fn shorten_disk_model(model: &str) -> String {
    let trimmed = model.trim();
    if trimmed.chars().count() > 22 {
        let s: String = trimmed.chars().take(21).collect();
        format!("{s}…")
    } else {
        trimmed.to_string()
    }
}
