//! 系统与设置视图：设备硬件概览、应用与安全设置、以及默认收起的高级诊断与审计面板。

use gpui::{
    AnyElement, App, FontWeight, InteractiveElement, IntoElement, ParentElement, Styled, div,
    linear_color_stop, linear_gradient, px,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::switch::Switch;
use gpui_component::{Disableable as _, Icon, Sizable as _};
use gpui_kit_assets::IconName;
use hw_core::{AuditStatus, HotkeyStatus};

use crate::components::{BadgeTone, protocol_badge};
use crate::state::{AppStore, AuditFilter, format_hotkey_event};
use crate::theme::{MONO_FONT_FAMILY, Palette, UiSkin, UiThemeMode};

pub enum SettingsAction {
    SetSkin(UiSkin),
    SetTheme(UiThemeMode),
    ToggleAutostart(bool),
    ToggleMinimizeToTray(bool),
    ToggleQuickUnlock(bool),
    ToggleGeekMode(bool),
    CreateDesktopShortcut(bool),
    ToggleAdvancedDiag,
    OpenWriteLock,
    RelockNow,
    RefreshAudit,
    SetFilter(AuditFilter),
}

pub fn render_settings<F>(store: &AppStore, palette: &Palette, on_action: F) -> AnyElement
where
    F: Fn(SettingsAction, &mut App) + Clone + 'static,
{
    let hw = &store.hardware_info;
    let tel = store.telemetry.as_ref();

    // ------------------------------------------------------------------
    // 1. 设备硬件概览卡
    // ------------------------------------------------------------------
    let model_text = match (hw.manufacturer.is_empty(), hw.product_name.is_empty()) {
        (false, false) => format!("{} {}", hw.manufacturer, hw.product_name),
        (_, false) => hw.product_name.clone(),
        _ => "MECHREVO Yilong15Pro (GM5HG0A)".to_string(),
    };
    let bios_text = if hw.bios_version.is_empty() {
        hw.baseboard.clone()
    } else if hw.bios_date.is_empty() {
        format!("{} · {}", hw.baseboard, hw.bios_version)
    } else {
        format!("{} · {} ({})", hw.baseboard, hw.bios_version, hw.bios_date)
    };
    let cpu_text = if hw.cpu_name.is_empty() {
        "AMD Ryzen 7 8845H".to_string()
    } else {
        match hw.cpu_base_mhz {
            Some(mhz) => format!("{} ({:.2} GHz)", hw.cpu_name, mhz as f64 / 1000.0),
            None => hw.cpu_name.clone(),
        }
    };
    let gpu_text = tel
        .and_then(|t| t.nvml.name.clone())
        .unwrap_or_else(|| "NVIDIA GeForce RTX 4060 Laptop GPU".to_string());
    let mem_text = tel
        .and_then(|t| t.memory.total_mb)
        .map(|mb| format!("{:.1} GB DDR5", mb / 1024.0))
        .unwrap_or_else(|| "--".to_string());
    let mut right_hw_col = div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .flex_1()
        .min_w_0()
        .child(kv_line_wrap("独立显卡 (GPU)", gpu_text, palette))
        .child(kv_line("物理内存", mem_text, palette));
    if let Some(t) = tel
        && !t.disks.is_empty()
    {
        for d in t.disks.iter().take(2) {
            let label = if d.index == 0 { "硬盘 0 (NVMe)" } else { "硬盘 1 (NVMe)" };
            let val = match d.temperature_c {
                Some(c) => format!("{} ({c}°C)", d.model),
                None => d.model.clone(),
            };
            right_hw_col = right_hw_col.child(kv_line_wrap(label, val, palette));
        }
    } else {
        right_hw_col = right_hw_col.child(kv_line("NVMe 存储", "正在读取存储信息...".to_string(), palette));
    }

    let hw_card = div()
        .w_full()
        .p(px(20.))
        .rounded(px(palette.card_radius))
        .bg(palette.card_gradient())
        .border_1()
        .border_color(palette.border)
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(
                    div()
                        .size(px(32.))
                        .rounded(px(9.))
                        .bg(palette.accent_soft)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(Icon::new(IconName::Cpu).size(px(17.)).text_color(palette.accent)),
                )
                .child(
                    div()
                        .text_size(px(15.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(palette.fg)
                        .child("设备硬件概览"),
                ),
        )
        .child(
            div()
                .flex()
                .gap(px(16.))
                .child(
                    div()
                        .w(px(495.))
                        .flex_shrink_0()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .child(kv_line_wrap("机型名称", model_text, palette))
                        .child(kv_line_wrap("主板 / BIOS", bios_text, palette))
                        .child(kv_line_wrap("处理器 (CPU)", cpu_text, palette)),
                )
                .child(right_hw_col),
        );

    // ------------------------------------------------------------------
    // 2. 应用与安全设置卡
    // ------------------------------------------------------------------
    let theme_dark_cb = on_action.clone();
    let theme_light_cb = on_action.clone();
    let auto_cb = on_action.clone();
    let tray_cb = on_action.clone();
    let quick_cb = on_action.clone();
    let geek_cb = on_action.clone();
    let sc_ro_cb = on_action.clone();
    let sc_rw_cb = on_action.clone();
    let open_wl_cb = on_action.clone();

    // 3 列界面皮肤预览卡
    let mut skin_row = div().flex().gap(px(12.)).w_full();
    for skin_opt in UiSkin::ALL {
        let active = store.skin == skin_opt;
        let preview_pal = Palette::for_skin(skin_opt, store.theme_mode);
        let cb = on_action.clone();
        let mut sc = div()
            .id(("skin-card", skin_opt as usize))
            .flex_1()
            .min_w_0()
            .p(px(12.))
            .rounded(px(preview_pal.card_radius))
            .bg(preview_pal.card_gradient())
            .border_1()
            .border_color(if active {
                preview_pal.accent
            } else {
                palette.border
            })
            .flex()
            .flex_col()
            .gap(px(8.))
            .cursor_pointer()
            .on_mouse_down(gpui::MouseButton::Left, move |_, _, cx| {
                cb(SettingsAction::SetSkin(skin_opt), cx);
            })
            .child(
                div()
                    .w_full()
                    .h(px(16.))
                    .rounded(px(if skin_opt == UiSkin::MechaHud { 3. } else { 999. }))
                    .bg(linear_gradient(
                        90.0,
                        linear_color_stop(preview_pal.accent, 0.0),
                        linear_color_stop(preview_pal.accent_secondary, 1.0),
                    )),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(palette.fg)
                            .child(skin_opt.label()),
                    )
                    .children(if active {
                        Some(protocol_badge("当前", BadgeTone::Accent, palette))
                    } else {
                        None
                    }),
            )
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(palette.fg_muted)
                    .child(skin_opt.subtitle()),
            );
        if active {
            sc = sc.shadow(vec![palette.glow_shadow(preview_pal.accent.opacity(0.28), 14.0)]);
        }
        skin_row = skin_row.child(sc);
    }

    let prefs_card = div()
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
                        .child(Icon::new(IconName::Settings2).size(px(18.)).text_color(palette.accent))
                        .child(
                            div()
                                .text_size(px(15.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(palette.fg)
                                .child("应用与安全设置"),
                        ),
                )
                .child(
                    Button::new("set-open-wl")
                        .small()
                        .secondary()
                        .icon(if store.is_read_only() {
                            IconName::Lock
                        } else {
                            IconName::LockOpen
                        })
                        .label(if store.is_hard_read_only() {
                            "如何开启可写模式"
                        } else if store.is_read_only() {
                            "解锁硬件控制"
                        } else {
                            "管理写入权限"
                        })
                        .on_click(move |_, _, cx| open_wl_cb(SettingsAction::OpenWriteLock, cx)),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(palette.fg)
                        .child("外观主题"),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(
                            if store.theme_mode.is_dark() {
                                Button::new("set-theme-dark").primary()
                            } else {
                                Button::new("set-theme-dark").secondary()
                            }
                            .xsmall()
                            .icon(IconName::Moon)
                            .label("深色")
                            .on_click(move |_, _, cx| {
                                theme_dark_cb(SettingsAction::SetTheme(UiThemeMode::Dark), cx)
                            }),
                        )
                        .child(
                            if !store.theme_mode.is_dark() {
                                Button::new("set-theme-light").primary()
                            } else {
                                Button::new("set-theme-light").secondary()
                            }
                            .xsmall()
                            .icon(IconName::Sun)
                            .label("浅色")
                            .on_click(move |_, _, cx| {
                                theme_light_cb(SettingsAction::SetTheme(UiThemeMode::Light), cx)
                            }),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(palette.fg)
                        .child("界面皮肤风格"),
                )
                .child(skin_row),
        )
        .child(
            Switch::new("set-autostart")
                .checked(store.autostart_enabled)
                .label("开机静默自启（以 --minimized 默认只读锁定模式驻留托盘）")
                .on_change(move |checked, _, cx| {
                    auto_cb(SettingsAction::ToggleAutostart(*checked), cx);
                }),
        )
        .child(
            Switch::new("set-tray")
                .checked(store.minimize_to_tray)
                .label("关闭窗口时销毁界面并驻留托盘（自动降频 5s 轮询释放资源）")
                .on_change(move |checked, _, cx| {
                    tray_cb(SettingsAction::ToggleMinimizeToTray(*checked), cx);
                }),
        )
        .child(
            Switch::new("set-quick-unlock")
                .checked(store.quick_unlock_mode)
                .label("快捷写入解锁模式（弹窗内一键确认解锁，免手输口令）")
                .on_change(move |checked, _, cx| {
                    quick_cb(SettingsAction::ToggleQuickUnlock(*checked), cx);
                }),
        )
        .child(
            Switch::new("set-geek-mode")
                .checked(store.geek_mode)
                .label("极客模式（在主界面卡片中显示底层 EC 寄存器地址）")
                .on_change(move |checked, _, cx| {
                    geek_cb(SettingsAction::ToggleGeekMode(*checked), cx);
                }),
        )
        .child(
            div()
                .pt(px(8.))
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
                        .text_color(palette.fg)
                        .child("桌面快捷方式"),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            Button::new("set-sc-ro")
                                .xsmall()
                                .secondary()
                                .label("创建只读快捷方式")
                                .on_click(move |_, _, cx| {
                                    sc_ro_cb(SettingsAction::CreateDesktopShortcut(false), cx)
                                }),
                        )
                        .child(
                            Button::new("set-sc-rw")
                                .xsmall()
                                .outline()
                                .label("创建可写快捷方式 (--allow-write)")
                                .on_click(move |_, _, cx| {
                                    sc_rw_cb(SettingsAction::CreateDesktopShortcut(true), cx)
                                }),
                        ),
                ),
        );

    // ------------------------------------------------------------------
    // 3. 高级诊断与审计（默认折叠）
    // ------------------------------------------------------------------
    let toggle_diag_cb = on_action.clone();
    let mut diag_section = div()
        .w_full()
        .p(px(18.))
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
                        .child(Icon::new(IconName::Wrench).size(px(17.)).text_color(palette.fg_muted))
                        .child(
                            div()
                                .text_size(px(14.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(palette.fg)
                                .child("高级诊断与操作审计"),
                        )
                        .child(protocol_badge(
                            if store.advanced_diag_open { "已展开" } else { "默认收起" },
                            BadgeTone::Neutral,
                            palette,
                        )),
                )
                .child(
                    Button::new("set-toggle-diag")
                        .small()
                        .secondary()
                        .icon(if store.advanced_diag_open {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        })
                        .label(if store.advanced_diag_open {
                            "收起详情"
                        } else {
                            "展开诊断"
                        })
                        .on_click(move |_, _, cx| {
                            toggle_diag_cb(SettingsAction::ToggleAdvancedDiag, cx)
                        }),
                ),
        );

    if store.advanced_diag_open {
        diag_section = diag_section.child(render_advanced_diag_body(store, palette, on_action));
    }

    div()
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(hw_card)
        .child(prefs_card)
        .child(diag_section)
        .into_any_element()
}

fn render_advanced_diag_body<F>(
    store: &AppStore,
    palette: &Palette,
    on_action: F,
) -> AnyElement
where
    F: Fn(SettingsAction, &mut App) + Clone + 'static,
{
    let h = store.health.as_ref();
    let pid_text = h
        .and_then(|x| x.project_id)
        .map(|v| format!("0x{v:02X} ({v})"))
        .unwrap_or_else(|| "未知".to_string());
    let mode_text = h.map(|x| x.mode.clone()).unwrap_or_else(|| "--".to_string());
    let nvml_text = if h.is_some_and(|x| x.nvml_ok) {
        "已就绪"
    } else {
        "不可用 / 休眠"
    };
    let conflict_text = match h {
        Some(x) if !x.conflicts.is_empty() => x.conflicts.join(", "),
        Some(_) => "无冲突".to_string(),
        None => "--".to_string(),
    };
    let (hk_label, hk_tone) = match &store.hotkey_status {
        HotkeyStatus::Listening => ("监听中", BadgeTone::Success),
        HotkeyStatus::Connecting => ("连接中", BadgeTone::Accent),
        HotkeyStatus::Unavailable(_) => ("已降级", BadgeTone::Warning),
        HotkeyStatus::Stopped => ("已停止", BadgeTone::Neutral),
    };
    let last_hk = store
        .last_hotkey
        .map(|ev| {
            let ts = store.last_hotkey_time.as_deref().unwrap_or("");
            format!("{} {}", format_hotkey_event(ev), ts)
        })
        .unwrap_or_else(|| "暂无触发".to_string());

    let lock_cb = on_action.clone();
    let open_cb = on_action.clone();
    let health_row = div()
        .flex()
        .gap(px(14.))
        .child(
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
                .gap(px(7.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(palette.fg)
                                .child("通道健康与写入锁"),
                        )
                        .child(if store.is_hard_read_only() {
                            protocol_badge("硬只读", BadgeTone::Accent, palette)
                        } else if store.is_read_only() {
                            protocol_badge("软只读锁定", BadgeTone::Warning, palette)
                        } else {
                            protocol_badge("已解锁可写", BadgeTone::Danger, palette)
                        }),
                )
                .child(kv_line("硬件通道模式", mode_text, palette))
                .child(kv_line("机型 ProjectID", pid_text, palette))
                .child(kv_line("NVML 传感器", nvml_text.to_string(), palette))
                .child(kv_line("OEM 冲突检测", conflict_text, palette))
                .child(
                    div()
                        .pt(px(4.))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            Button::new("diag-wl-open")
                                .xsmall()
                                .secondary()
                                .label("写入锁详情")
                                .on_click(move |_, _, cx| open_cb(SettingsAction::OpenWriteLock, cx)),
                        )
                        .child(
                            Button::new("diag-wl-lock")
                                .xsmall()
                                .primary()
                                .label("立即锁定")
                                .disabled(store.is_read_only())
                                .on_click(move |_, _, cx| lock_cb(SettingsAction::RelockNow, cx)),
                        ),
                ),
        )
        .child(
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
                .gap(px(7.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(palette.fg)
                                .child("热键通道与审计路径"),
                        )
                        .child(protocol_badge(hk_label, hk_tone, palette)),
                )
                .child(kv_line("最近热键事件", last_hk, palette))
                .child(kv_line_wrap("审计日志路径", store.audit_path_display.clone(), palette)),
        );

    let matrix = div()
        .p(px(14.))
        .rounded(px(10.))
        .bg(palette.surface)
        .border_1()
        .border_color(palette.border)
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(
            div()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(palette.fg)
                .child("GM5HG0A 协议核实矩阵"),
        )
        .child(matrix_row("机型标识 0x0740 == 0x19", "VERIFIED", BadgeTone::Success, "四重门禁强校验", palette))
        .child(matrix_row("双风扇 RPM (CPU 0x0464/65, GPU 0x046C/6B)", "VERIFIED", BadgeTone::Success, "GPU 副风扇降序地址", palette))
        .child(matrix_row("性能模式 0x0751 + 0x0726 Bit7 + PL 0x0783..85", "VERIFIED", BadgeTone::Success, "禁用旧寄存器 0x07AB", palette))
        .child(matrix_row("RamFan1p5 0x07C6 Bit2 与占空比 ×2", "VERIFIED", BadgeTone::Success, "保留 Whisper 低两位", palette))
        .child(matrix_row("CPU Thermal Zone (PDH)", "VERIFIED", BadgeTone::Success, "免管理员原生 C API", palette))
        .child(matrix_row("SBS 电池温度 0x04A2/04A3 与循环 0x04A6/04A7", "VERIFIED", BadgeTone::Success, "16 位小端 0.1K 实机核实", palette))
        .child(matrix_row("风扇表迟滞物理升降温方向", "INFERRED", BadgeTone::Warning, "静态反编译确认", palette))
        .child(matrix_row("EC 温度候选 0x043E / 0x044F", "UNVERIFIED", BadgeTone::Danger, "仅作只读对照候选", palette))
        .child(matrix_row("单区键盘开关与亮度 0x078C", "VERIFIED", BadgeTone::Success, "Bit1 开关已实测；Bit4 自动清零", palette))
        .child(matrix_row("单区键盘 RGB 0x0767 / 0x0769..6B", "UNVERIFIED", BadgeTone::Danger, "实测未变色，继续拦截写入", palette))
        .child(matrix_row("旧版模式索引 0x07AB", "UNVERIFIED", BadgeTone::Danger, "Guard 永久拒绝写入", palette));

    let filtered = store.filtered_audit();
    let reload_cb = on_action.clone();
    let mut filter_bar = div().flex().items_center().gap(px(4.));
    for f in AuditFilter::ALL {
        let cb = on_action.clone();
        filter_bar = filter_bar.child(
            if store.audit_filter == f {
                Button::new(("aud-f", f as usize)).primary()
            } else {
                Button::new(("aud-f", f as usize)).ghost()
            }
            .xsmall()
            .label(f.label())
            .on_click(move |_, _, cx| cb(SettingsAction::SetFilter(f), cx)),
        );
    }

    let mut audit_box = div()
        .p(px(14.))
        .rounded(px(10.))
        .bg(palette.surface)
        .border_1()
        .border_color(palette.border)
        .flex()
        .flex_col()
        .gap(px(8.))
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
                                .text_size(px(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(palette.fg)
                                .child(format!("审计日志（{} 条）", filtered.len())),
                        )
                        .child(filter_bar),
                )
                .child(
                    Button::new("aud-reload")
                        .xsmall()
                        .secondary()
                        .label("刷新日志")
                        .on_click(move |_, _, cx| reload_cb(SettingsAction::RefreshAudit, cx)),
                ),
        )
        .child(
            div()
                .flex()
                .px(px(6.))
                .py(px(4.))
                .text_size(px(11.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(palette.fg_muted)
                .border_b_1()
                .border_color(palette.border)
                .child(div().w(px(148.)).child("时间 (UTC)"))
                .child(div().w(px(124.)).child("动作"))
                .child(div().w(px(72.)).child("寄存器"))
                .child(div().w(px(90.)).child("变更"))
                .child(div().w(px(64.)).child("状态"))
                .child(div().flex_1().child("说明 / 错误码")),
        );

    if filtered.is_empty() {
        audit_box = audit_box.child(
            div()
                .py(px(16.))
                .flex()
                .justify_center()
                .text_size(px(12.))
                .text_color(palette.fg_subtle)
                .child("当前筛选条件下暂无审计记录"),
        );
    } else {
        for entry in filtered.into_iter().take(60) {
            let (status_label, status_tone) = match entry.status {
                AuditStatus::Ok => ("OK", BadgeTone::Success),
                AuditStatus::Denied => ("拦截", BadgeTone::Warning),
                AuditStatus::Error => ("错误", BadgeTone::Danger),
            };
            let change = match (entry.before, entry.value, entry.after) {
                (Some(b), Some(v), Some(a)) => format!("{b:02X}→{v:02X}({a:02X})"),
                (Some(b), Some(v), None) => format!("{b:02X}→{v:02X}"),
                (None, Some(v), Some(a)) => format!("--→{v:02X}({a:02X})"),
                _ => "--".to_string(),
            };
            let detail = match (&entry.code, &entry.reason) {
                (Some(c), Some(r)) => format!("[{c}] {r}"),
                (Some(c), None) => format!("[{c}]"),
                (None, Some(r)) => r.clone(),
                (None, None) => "—".to_string(),
            };

            audit_box = audit_box.child(
                div()
                    .flex()
                    .items_center()
                    .px(px(6.))
                    .py(px(4.))
                    .border_b_1()
                    .border_color(palette.border.opacity(0.45))
                    .text_size(px(11.5))
                    .child(
                        div()
                            .w(px(148.))
                            .font_family(MONO_FONT_FAMILY)
                            .text_color(palette.fg_muted)
                            .child(entry.timestamp.clone()),
                    )
                    .child(
                        div()
                            .w(px(124.))
                            .font_family(MONO_FONT_FAMILY)
                            .text_color(palette.fg)
                            .child(entry.action.clone()),
                    )
                    .child(
                        div()
                            .w(px(72.))
                            .font_family(MONO_FONT_FAMILY)
                            .text_color(palette.fg_muted)
                            .child(entry.register.clone().unwrap_or_else(|| "--".to_string())),
                    )
                    .child(
                        div()
                            .w(px(90.))
                            .font_family(MONO_FONT_FAMILY)
                            .text_color(palette.fg_muted)
                            .child(change),
                    )
                    .child(div().w(px(64.)).child(protocol_badge(status_label, status_tone, palette)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(palette.fg_muted)
                            .child(detail),
                    ),
            );
        }
    }

    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .pt(px(4.))
        .border_t_1()
        .border_color(palette.border.opacity(0.65))
        .child(health_row)
        .child(matrix)
        .child(audit_box)
        .into_any_element()
}

/// 允许长值右对齐自动换行的键值行（用于 CPU 型号、NVMe 型号与审计日志路径）。
fn kv_line_wrap(k: &'static str, v: String, palette: &Palette) -> AnyElement {
    div()
        .flex()
        .items_start()
        .justify_between()
        .gap(px(12.))
        .min_w_0()
        .text_size(px(12.5))
        .child(div().text_color(palette.fg_muted).flex_shrink_0().child(k))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_right()
                .font_family(MONO_FONT_FAMILY)
                .text_size(px(12.))
                .text_color(palette.fg)
                .child(v),
        )
        .into_any_element()
}

/// 键值行（右侧长文本严格 `min_w_0` + `truncate` 防止溢出卡片边框）。
fn kv_line(k: &'static str, v: String, palette: &Palette) -> AnyElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .min_w_0()
        .text_size(px(12.5))
        .child(div().text_color(palette.fg_muted).flex_shrink_0().child(k))
        .child(
            div()
                .font_family(MONO_FONT_FAMILY)
                .text_color(palette.fg)
                .min_w_0()
                .truncate()
                .child(v),
        )
        .into_any_element()
}

fn matrix_row(
    item: &'static str,
    status: &'static str,
    tone: BadgeTone,
    note: &'static str,
    palette: &Palette,
) -> AnyElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .px(px(10.))
        .py(px(5.))
        .rounded(px(8.))
        .bg(palette.card)
        .border_1()
        .border_color(palette.border.opacity(0.65))
        .text_size(px(12.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .min_w_0()
                .child(protocol_badge(status, tone, palette))
                .child(
                    div()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.fg)
                        .truncate()
                        .child(item),
                ),
        )
        .child(
            div()
                .text_color(palette.fg_muted)
                .flex_shrink_0()
                .child(note),
        )
        .into_any_element()
}
