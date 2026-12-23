//! 总览视图：模式氛围 Hero 栏 + 三套皮肤差异化 Bento 遥测网格。

use gpui::{
    AnyElement, App, FontWeight, Hsla, IntoElement, ParentElement, Styled, div, linear_color_stop,
    linear_gradient, px,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::{Disableable as _, Icon, Sizable as _};
use gpui_kit_assets::IconName;
use hw_core::registers::{PerfMode, PowerLimits};

use crate::components::led_meter::{hud_corner_brackets, led_meter, led_meter_battery};
use crate::components::radial_gauge::radial_gauge;
use crate::components::sparkline::sparkline_styled;
use crate::components::{BadgeTone, protocol_badge};
use crate::state::{AppStore, effective_pl_for_draft};
use crate::theme::{MONO_FONT_FAMILY, Palette, UiSkin, mode_atmosphere_color};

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
    let skin = palette.skin;

    let active_mode = st.and_then(|s| s.mode);
    let can_write = store.can_write();
    let busy_mode = store.is_busy("set_mode");
    let busy_boost = store.is_busy("fan_boost");
    let fan_boost = st.is_some_and(|s| s.fan_boost);
    let atmo = mode_atmosphere_color(active_mode, fan_boost, palette);
    let radius = px(palette.card_radius);

    // ------------------------------------------------------------------
    // 1. 顶部 Hero 场景氛围卡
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

    let hero_angle = match skin {
        UiSkin::IceBlade => 135.0,
        UiSkin::CyberGlass => 120.0,
        UiSkin::MechaHud => 165.0,
    };
    let mut hero_card = div()
        .relative()
        .w_full()
        .p(px(18.))
        .rounded(radius)
        .bg(linear_gradient(
            hero_angle,
            linear_color_stop(
                atmo.opacity(if palette.is_dark { 0.16 } else { 0.10 }),
                0.0,
            ),
            linear_color_stop(palette.card_bottom, 0.72),
        ))
        .border_1()
        .border_color(atmo.opacity(if palette.is_dark { 0.42 } else { 0.35 }))
        .shadow(vec![palette.glow_shadow(
            atmo.opacity(if palette.is_dark { 0.22 } else { 0.10 }),
            20.0,
        )])
        .flex()
        .flex_col()
        .gap(px(14.))
        .overflow_hidden()
        .child(
            div()
                .absolute()
                .top_0()
                .left(radius)
                .right(radius)
                .h(px(2.5))
                .rounded_b(px(2.))
                .bg(linear_gradient(
                    90.0,
                    linear_color_stop(atmo, 0.0),
                    linear_color_stop(palette.accent_secondary, 1.0),
                )),
        );

    if skin == UiSkin::MechaHud {
        hero_card = hero_card.children(hud_corner_brackets(atmo));
    }

    hero_card = hero_card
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
                                .size(px(44.))
                                .rounded(px(if skin == UiSkin::MechaHud { 6. } else { 12. }))
                                .bg(atmo.opacity(0.18))
                                .border_1()
                                .border_color(atmo.opacity(0.55))
                                .shadow(vec![palette.glow_shadow(atmo.opacity(0.32), 14.0)])
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(Icon::new(IconName::Gauge).size(px(22.)).text_color(atmo)),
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
                                                .text_size(px(19.))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(palette.fg)
                                                .child(mode_display_name(active_mode)),
                                        )
                                        .child(if fan_boost {
                                            protocol_badge("强冷开启", BadgeTone::Danger, palette)
                                        } else {
                                            protocol_badge(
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
                                            )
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
                        .rounded(px(if skin == UiSkin::MechaHud { 6. } else { 10. }))
                        .bg(palette.surface.opacity(0.85))
                        .border_1()
                        .border_color(palette.border)
                        .child(
                            Icon::new(IconName::Monitor)
                                .size(px(14.))
                                .text_color(palette.fg_muted),
                        )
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
    // 2. 第一行 3 张核心遥测卡（随 3 套皮肤差异化呈现）
    // ------------------------------------------------------------------
    let cpu_temp_val = tel.and_then(|t| t.cpu_temp_c).unwrap_or_else(|| {
        tel.map(|t| f64::from(t.cpu_temp)).unwrap_or(0.0)
    });
    let cpu_hero = tel
        .map(|t| match (t.cpu_temp_verified, t.cpu_temp_c) {
            (true, Some(c)) => format!("{c:.1}"),
            (_, Some(c)) => format!("{c:.0}"),
            _ => format!("{}", t.cpu_temp),
        })
        .unwrap_or_else(|| "--".to_string());
    let cpu_badge = match tel {
        Some(t) if t.cpu_temp_verified => {
            Some(protocol_badge("Thermal Zone", BadgeTone::Success, palette))
        }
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
            format!("{}/{}/{}W", r.pl1, r.pl2, r.pl4)
        })
        .unwrap_or_else(|| "--".to_string());
    let mut cpu_rows = vec![
        ("占用率", cpu_usage),
        ("功耗墙", cpu_pl_line),
        ("线程数", cpu_cores),
    ];
    if geek && let Some(t) = tel {
        cpu_rows.push(("0x043E", format!("{}°C", t.ec_cpu_temp_candidate)));
    }
    let cpu_card = render_core_metric_card(
        CoreMetricSpec {
            hud_code: "SYS.01 // CPU",
            label: "CPU · 处理器",
            icon: IconName::Cpu,
            primary: palette.accent,
            secondary: palette.accent_secondary,
            hero: cpu_hero,
            unit: "°C",
            ratio: ((cpu_temp_val as f32 - 20.0) / 80.0).clamp(0.0, 1.0),
            badge: cpu_badge,
            rows: cpu_rows,
            history: &store.history.cpu_usage,
        },
        palette,
    );

    let (gpu_hero, gpu_unit, gpu_ratio, gpu_badge, mut gpu_rows) = match tel {
        Some(t) if t.nvml.available => (
            format!("{}", t.gpu_temp),
            "°C",
            ((t.gpu_temp as f32 - 20.0) / 75.0).clamp(0.0, 1.0),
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
                    "负载/频率",
                    format!(
                        "{}% · {}MHz",
                        t.nvml.utilization_gpu_pct.unwrap_or(0),
                        t.nvml.core_clock_mhz.unwrap_or(0)
                    ),
                ),
                (
                    "显存占用",
                    match (t.nvml.memory_used_mb, t.nvml.memory_total_mb) {
                        (Some(u), Some(tot)) => format!("{:.1}/{:.1} GB", u / 1024.0, tot / 1024.0),
                        _ => "--".to_string(),
                    },
                ),
            ],
        ),
        Some(_) => (
            "休眠".to_string(),
            "D3Cold",
            0.05,
            Some(protocol_badge("节能中", BadgeTone::Neutral, palette)),
            vec![
                ("状态", "低功耗休眠".to_string()),
                ("功耗", "0 W (待机)".to_string()),
                ("唤醒", "图形任务自动".to_string()),
            ],
        ),
        None => (
            "--".to_string(),
            "°C",
            0.0,
            None,
            vec![
                ("功耗", "--".to_string()),
                ("负载", "--".to_string()),
                ("显存", "--".to_string()),
            ],
        ),
    };
    if geek && let Some(t) = tel {
        gpu_rows.push(("0x044F", format!("{}°C", t.ec_gpu_temp_candidate)));
    }
    let gpu_card = render_core_metric_card(
        CoreMetricSpec {
            hud_code: "SYS.02 // GPU",
            label: "GPU · RTX 4060",
            icon: IconName::Layers,
            primary: palette.violet,
            secondary: palette.turbo,
            hero: gpu_hero,
            unit: gpu_unit,
            ratio: gpu_ratio,
            badge: gpu_badge,
            rows: gpu_rows,
            history: &store.history.gpu_temp,
        },
        palette,
    );

    let fan_cpu = tel.map(|t| t.cpu_fan_rpm).unwrap_or(0);
    let fan_gpu = tel.map(|t| t.gpu_fan_rpm).unwrap_or(0);
    let fan_primary = if fan_boost {
        palette.danger
    } else {
        palette.success
    };
    let fan_badge = if fan_boost {
        Some(protocol_badge("强冷", BadgeTone::Danger, palette))
    } else if st.is_some_and(|s| s.ramfan1p5.enabled) {
        Some(protocol_badge("自定义曲线", BadgeTone::Accent, palette))
    } else {
        Some(protocol_badge("智能温控", BadgeTone::Success, palette))
    };
    let mut fan_rows = vec![
        ("GPU 风扇", format!("{fan_gpu} RPM")),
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
            "曲线草稿",
            if store.draft_fan.dirty {
                "待写入".to_string()
            } else {
                "已同步".to_string()
            },
        ),
    ];
    if geek && let Some(s) = st {
        fan_rows.push((
            "751/7C6",
            format!("{:02X}/{:02X}", s.mode_register_0x0751, s.ramfan1p5.raw_0x07c6),
        ));
    }
    let fan_card = render_core_metric_card(
        CoreMetricSpec {
            hud_code: "SYS.03 // FAN",
            label: "散热 · 双风扇",
            icon: IconName::Fan,
            primary: fan_primary,
            secondary: palette.accent,
            hero: format!("{fan_cpu}"),
            unit: "RPM",
            ratio: (f32::from(fan_cpu) / 6000.0).clamp(0.0, 1.0),
            badge: fan_badge,
            rows: fan_rows,
            history: &store.history.cpu_fan,
        },
        palette,
    );

    // ------------------------------------------------------------------
    // 3. 第二行 2 张卡：电池与电源 / 内存与存储
    // ------------------------------------------------------------------
    let bat_pct = tel
        .and_then(|t| t.battery.percent)
        .map(|p| format!("{p}"))
        .unwrap_or_else(|| "--".to_string());
    let bat_pct_num = tel.and_then(|t| t.battery.percent).unwrap_or(0);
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
    let bat_card = render_secondary_bar_card(
        "电池与电源",
        bat_pct,
        "% 电量",
        IconName::BatteryCharging,
        palette.success,
        palette.accent,
        bat_badge,
        vec![
            ("健康度 / 循环", format!("{bat_health} · {bat_cycle}")),
            ("电池温度", bat_temp),
            ("充放电功率", bat_rate),
        ],
        f32::from(bat_pct_num) / 100.0,
        true,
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
    let mem_card = render_secondary_bar_card(
        "内存与存储",
        mem_hero,
        "% RAM",
        IconName::HardDrive,
        palette.warning,
        palette.turbo,
        Some(protocol_badge("DDR5", BadgeTone::Warning, palette)),
        mem_rows,
        mem_pct_val.map(|p| p as f32 / 100.0).unwrap_or(0.0),
        false,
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

struct CoreMetricSpec<'a> {
    hud_code: &'static str,
    label: &'a str,
    icon: IconName,
    primary: Hsla,
    secondary: Hsla,
    hero: String,
    unit: &'static str,
    ratio: f32,
    badge: Option<AnyElement>,
    rows: Vec<(&'a str, String)>,
    history: &'a std::collections::VecDeque<f32>,
}

fn render_core_metric_card(spec: CoreMetricSpec<'_>, palette: &Palette) -> AnyElement {
    let skin = palette.skin;
    let radius = px(palette.card_radius);
    let mut card = div()
        .relative()
        .flex()
        .flex_col()
        .gap(px(10.))
        .p(px(15.))
        .rounded(radius)
        .bg(match skin {
            UiSkin::CyberGlass => linear_gradient(
                140.0,
                linear_color_stop(spec.primary.opacity(if palette.is_dark { 0.14 } else { 0.08 }), 0.0),
                linear_color_stop(palette.card_bottom, 0.78),
            )
            .into(),
            _ => palette.card_gradient(),
        })
        .border_1()
        .border_color(match skin {
            UiSkin::CyberGlass => spec.primary.opacity(0.38),
            UiSkin::MechaHud => palette.border,
            UiSkin::IceBlade => palette.border,
        })
        .min_w_0()
        .overflow_hidden();

    if skin == UiSkin::CyberGlass {
        card = card.shadow(vec![palette.glow_shadow(
            spec.primary.opacity(if palette.is_dark { 0.18 } else { 0.08 }),
            18.0,
        )]);
    }

    // 顶部光带（缩进至圆角切点内侧，防止两角凸出）
    let bar_inset = px(palette.card_radius.max(6.0));
    card = card.child(
        div()
            .absolute()
            .top_0()
            .left(bar_inset)
            .right(bar_inset)
            .h(px(2.))
            .rounded_b(px(2.))
            .bg(linear_gradient(
                90.0,
                linear_color_stop(spec.primary, 0.0),
                linear_color_stop(spec.secondary.opacity(0.55), 1.0),
            )),
    );

    if skin == UiSkin::MechaHud {
        card = card.children(hud_corner_brackets(spec.primary));
    }

    // 卡片头部
    let title_text = if skin == UiSkin::MechaHud {
        spec.hud_code.to_string()
    } else {
        spec.label.to_string()
    };
    card = card.child(
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .min_w_0()
                    .child(
                        div()
                            .size(px(26.))
                            .rounded(px(if skin == UiSkin::MechaHud { 4. } else { 7. }))
                            .bg(spec.primary.opacity(0.16))
                            .flex()
                            .items_center()
                            .justify_center()
                            .flex_shrink_0()
                            .child(Icon::new(spec.icon).size(px(14.)).text_color(spec.primary)),
                    )
                    .child(
                        div()
                            .font_family(if skin == UiSkin::MechaHud {
                                MONO_FONT_FAMILY
                            } else {
                                crate::theme::UI_FONT_FAMILY
                            })
                            .text_size(px(if skin == UiSkin::MechaHud { 11.5 } else { 13. }))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(if skin == UiSkin::MechaHud {
                                spec.primary
                            } else {
                                palette.fg
                            })
                            .truncate()
                            .child(title_text),
                    ),
            )
            .children(spec.badge),
    );

    let kv_list = {
        let mut kv = div().flex().flex_col().gap(px(5.)).flex_1().min_w_0();
        for (k, v) in spec.rows {
            kv = kv.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.))
                    .text_size(px(11.5))
                    .child(
                        div()
                            .text_color(palette.fg_muted)
                            .flex_shrink_0()
                            .child(k.to_string()),
                    )
                    .child(
                        div()
                            .font_family(MONO_FONT_FAMILY)
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(palette.fg)
                            .min_w_0()
                            .truncate()
                            .child(v),
                    ),
            );
        }
        kv
    };

    match skin {
        UiSkin::IceBlade => {
            card = card.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(radial_gauge(
                        spec.ratio,
                        spec.primary,
                        spec.secondary,
                        palette.border.opacity(0.65),
                        spec.hero,
                        spec.unit,
                        98.0,
                        palette.fg,
                        palette.fg_muted,
                    ))
                    .child(kv_list),
            );
        }
        UiSkin::CyberGlass => {
            card = card
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(px(6.))
                        .child(
                            div()
                                .font_family(MONO_FONT_FAMILY)
                                .text_size(px(34.))
                                .line_height(px(38.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(spec.primary)
                                .child(spec.hero),
                        )
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(palette.fg_muted)
                                .child(spec.unit),
                        ),
                )
                .child(kv_list);
        }
        UiSkin::MechaHud => {
            card = card
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .items_baseline()
                                .gap(px(5.))
                                .child(
                                    div()
                                        .font_family(MONO_FONT_FAMILY)
                                        .text_size(px(28.))
                                        .line_height(px(32.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(palette.fg)
                                        .child(spec.hero),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .font_family(MONO_FONT_FAMILY)
                                        .text_color(palette.fg_subtle)
                                        .child(spec.unit),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .font_family(MONO_FONT_FAMILY)
                                .text_color(palette.fg_subtle)
                                .child(format!("{:.0}%", spec.ratio * 100.0)),
                        ),
                )
                .child(led_meter(spec.ratio, 18, palette, 9.0))
                .child(kv_list);
        }
    }

    card = card.child(sparkline_styled(
        spec.history,
        spec.primary,
        spec.secondary,
        None,
        None,
        true,
        40.0,
        palette.border.opacity(0.45),
    ));

    card.into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn render_secondary_bar_card<'a>(
    label: &'a str,
    hero: String,
    unit: &'a str,
    icon: IconName,
    primary: Hsla,
    secondary: Hsla,
    badge: Option<AnyElement>,
    rows: Vec<(&'a str, String)>,
    ratio: f32,
    is_battery: bool,
    palette: &Palette,
) -> AnyElement {
    let skin = palette.skin;
    let mut card = div()
        .relative()
        .flex()
        .flex_col()
        .gap(px(10.))
        .p(px(16.))
        .rounded(px(palette.card_radius))
        .bg(palette.card_gradient())
        .border_1()
        .border_color(if skin == UiSkin::CyberGlass {
            primary.opacity(0.32)
        } else {
            palette.border
        })
        .min_w_0()
        .overflow_hidden()
        .child(
            div()
                .absolute()
                .top_0()
                .left(px(palette.card_radius.max(6.0)))
                .right(px(palette.card_radius.max(6.0)))
                .h(px(2.))
                .rounded_b(px(2.))
                .bg(linear_gradient(
                    90.0,
                    linear_color_stop(primary, 0.0),
                    linear_color_stop(secondary.opacity(0.5), 1.0),
                )),
        );

    if skin == UiSkin::MechaHud {
        card = card.children(hud_corner_brackets(primary));
    }

    let mut kv = div().flex().flex_col().gap(px(5.));
    for (k, v) in rows {
        kv = kv.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(10.))
                .text_size(px(12.))
                .child(div().text_color(palette.fg_muted).flex_shrink_0().child(k.to_string()))
                .child(
                    div()
                        .font_family(MONO_FONT_FAMILY)
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.fg)
                        .min_w_0()
                        .truncate()
                        .child(v),
                ),
        );
    }

    let bar = if skin == UiSkin::MechaHud {
        if is_battery {
            led_meter_battery(ratio, 20, palette, 9.0)
        } else {
            led_meter(ratio, 20, palette, 9.0)
        }
    } else {
        div()
            .w_full()
            .h(px(8.))
            .rounded(px(999.))
            .bg(palette.card_hover)
            .overflow_hidden()
            .child(
                div()
                    .h_full()
                    .w(gpui::relative(ratio.clamp(0.0, 1.0)))
                    .bg(linear_gradient(
                        90.0,
                        linear_color_stop(primary, 0.0),
                        linear_color_stop(secondary, 1.0),
                    ))
                    .shadow(vec![palette.glow_shadow(primary.opacity(0.45), 10.0)]),
            )
            .into_any_element()
    };

    card.child(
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
                            .size(px(28.))
                            .rounded(px(if skin == UiSkin::MechaHud { 4. } else { 8. }))
                            .bg(primary.opacity(0.16))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(Icon::new(icon).size(px(15.)).text_color(primary)),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(palette.fg)
                            .child(label.to_string()),
                    ),
            )
            .children(badge),
    )
    .child(
        div()
            .flex()
            .items_baseline()
            .gap(px(6.))
            .child(
                div()
                    .font_family(MONO_FONT_FAMILY)
                    .text_size(px(28.))
                    .line_height(px(32.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(palette.fg)
                    .child(hero),
            )
            .child(
                div()
                    .text_size(px(12.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(palette.fg_subtle)
                    .child(unit.to_string()),
            ),
    )
    .child(kv)
    .child(bar)
    .into_any_element()
}

fn shorten_disk_model(model: &str) -> String {
    let trimmed = model.trim();
    if trimmed.chars().count() > 26 {
        let s: String = trimmed.chars().take(25).collect();
        format!("{s}…")
    } else {
        trimmed.to_string()
    }
}
