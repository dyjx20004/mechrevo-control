//! 状态与审计视图：协议核实矩阵、写入锁管理、WMI 热键监听、托盘行为开关与可筛选审计日志表。

use gpui::{AnyElement, App, FontWeight, IntoElement, ParentElement, Styled, div, px};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::switch::Switch;
use gpui_component::{Disableable as _, Icon, Sizable as _};
use gpui_kit_assets::IconName;
use hw_core::{AuditStatus, HotkeyStatus};

use crate::components::{BadgeTone, protocol_badge};
use crate::state::{AppStore, AuditFilter, format_hotkey_event};
use crate::theme::{MONO_FONT_FAMILY, Palette};

pub enum DiagnosticsAction {
    OpenWriteLock,
    RelockNow,
    RefreshAudit,
    SetFilter(AuditFilter),
    ToggleMinimizeToTray(bool),
    ToggleAutostart(bool),
    SetRefreshRate(u32),
    ToggleAutoRefreshOnPower(bool),
    ToggleSyncRefreshWithMode(bool),
}

pub fn render_diagnostics<F>(store: &AppStore, palette: &Palette, on_action: F) -> AnyElement
where
    F: Fn(DiagnosticsAction, &mut App) + Clone + 'static,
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

    let (hk_label, hk_tone, hk_detail) = match &store.hotkey_status {
        HotkeyStatus::Listening => ("监听中", BadgeTone::Success, "已订阅 root\\WMI AcpiTest_EventULong".to_string()),
        HotkeyStatus::Connecting => ("连接中", BadgeTone::Accent, "正在后台线程初始化 WMI 事件订阅...".to_string()),
        HotkeyStatus::Unavailable(msg) => ("已降级", BadgeTone::Warning, msg.clone()),
        HotkeyStatus::Stopped => ("已停止", BadgeTone::Neutral, "监听线程已停止".to_string()),
    };

    let open_cb = on_action.clone();
    let lock_cb = on_action.clone();
    let tray_cb = on_action.clone();
    let auto_cb = on_action.clone();
    let power_hz_cb = on_action.clone();
    let mode_hz_cb = on_action.clone();

    let status_card = div()
        .flex_1()
        .min_w_0()
        .p(px(18.))
        .rounded(px(12.))
        .bg(palette.card)
        .border_1()
        .border_color(palette.border)
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(palette.fg)
                        .child("系统健康与写入锁"),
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
                        .small()
                        .secondary()
                        .label(if store.is_hard_read_only() {
                            "查看硬只读说明"
                        } else if store.is_read_only() {
                            "输入口令解锁"
                        } else {
                            "管理写入锁"
                        })
                        .on_click(move |_, _, cx| open_cb(DiagnosticsAction::OpenWriteLock, cx)),
                )
                .child(
                    Button::new("diag-wl-lock")
                        .small()
                        .primary()
                        .label("重新锁定只读")
                        .disabled(store.is_read_only())
                        .on_click(move |_, _, cx| lock_cb(DiagnosticsAction::RelockNow, cx)),
                ),
        );

    let hotkey_card = div()
        .flex_1()
        .min_w_0()
        .p(px(18.))
        .rounded(px(12.))
        .bg(palette.card)
        .border_1()
        .border_color(palette.border)
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(palette.fg)
                        .child("WMI 热键与托盘设置"),
                )
                .child(protocol_badge(hk_label, hk_tone, palette)),
        )
        .child(
            div()
                .text_size(px(12.))
                .text_color(palette.fg_muted)
                .child(hk_detail),
        )
        .child(kv_line(
            "最近热键事件",
            store
                .last_hotkey
                .map(|ev| {
                    let ts = store.last_hotkey_time.as_deref().unwrap_or("");
                    format!("{} {}", format_hotkey_event(ev), ts)
                })
                .unwrap_or_else(|| "暂无触发".to_string()),
            palette,
        ))
        .child(kv_line("审计日志路径", store.audit_path_display.clone(), palette))
        .child(
            div()
                .pt(px(4.))
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(
                    Switch::new("diag-tray-switch")
                        .checked(store.minimize_to_tray)
                        .label("关闭窗口时销毁界面入托盘（降频 5s 轮询）")
                        .on_change(move |checked, _, cx| {
                            tray_cb(DiagnosticsAction::ToggleMinimizeToTray(*checked), cx);
                        }),
                )
                .child(
                    Switch::new("diag-autostart-switch")
                        .checked(store.autostart_enabled)
                        .label("开机静默自启（最小化至托盘 · 硬只读）")
                        .on_change(move |checked, _, cx| {
                            auto_cb(DiagnosticsAction::ToggleAutostart(*checked), cx);
                        }),
                ),
        );

    // 显示刷新率管理卡片（纯 Win32 GDI API，零 EC 风险）
    let dr = &store.display_refresh;
    let res_label = if dr.width > 0 && dr.height > 0 {
        format!("{}×{} @ {} Hz", dr.width, dr.height, dr.current_hz)
    } else {
        "未检测到主显示器".to_string()
    };
    let mut hz_buttons = div().flex().items_center().gap(px(8.));
    for hz in dr.quick_presets() {
        let is_cur = dr.current_hz == hz;
        let cb = on_action.clone();
        hz_buttons = hz_buttons.child(
            if is_cur {
                Button::new(("diag-hz", hz as usize)).primary()
            } else {
                Button::new(("diag-hz", hz as usize)).secondary()
            }
            .small()
            .label(format!("{hz} Hz"))
            .on_click(move |_, _, cx| cb(DiagnosticsAction::SetRefreshRate(hz), cx)),
        );
    }

    let display_card = div()
        .w_full()
        .p(px(18.))
        .rounded(px(12.))
        .bg(palette.card)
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
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            Icon::new(IconName::Monitor)
                                .size(px(17.))
                                .text_color(palette.accent),
                        )
                        .child(
                            div()
                                .text_size(px(14.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(palette.fg)
                                .child("显示刷新率管理"),
                        )
                        .child(protocol_badge("纯 Win32 · 零 EC 风险", BadgeTone::Success, palette)),
                )
                .child(
                    div()
                        .font_family(MONO_FONT_FAMILY)
                        .text_size(px(12.5))
                        .text_color(palette.fg_muted)
                        .child(res_label),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .flex_wrap()
                .child(hz_buttons)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(16.))
                        .child(
                            Switch::new("diag-auto-hz-power")
                                .checked(store.auto_refresh_on_power)
                                .label(format!(
                                    "插电/电池自动切换（AC {} / DC {} Hz）",
                                    store.ac_refresh_hz, store.dc_refresh_hz
                                ))
                                .on_change(move |checked, _, cx| {
                                    power_hz_cb(
                                        DiagnosticsAction::ToggleAutoRefreshOnPower(*checked),
                                        cx,
                                    );
                                }),
                        )
                        .child(
                            Switch::new("diag-sync-hz-mode")
                                .checked(store.sync_refresh_with_mode)
                                .label("随性能模式联动刷新率")
                                .on_change(move |checked, _, cx| {
                                    mode_hz_cb(
                                        DiagnosticsAction::ToggleSyncRefreshWithMode(*checked),
                                        cx,
                                    );
                                }),
                        ),
                ),
        );

    // 协议核实矩阵
    let matrix = div()
        .w_full()
        .p(px(18.))
        .rounded(px(12.))
        .bg(palette.card)
        .border_1()
        .border_color(palette.border)
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(palette.fg)
                .child("GM5HG0A 协议核实矩阵"),
        )
        .child(matrix_row("机型标识 0x0740 == 0x19", "VERIFIED", BadgeTone::Success, "实机只读确认，四重门禁强校验", palette))
        .child(matrix_row("双风扇 RPM (CPU 0x0464/0465, GPU 0x046C/046B)", "VERIFIED", BadgeTone::Success, "GPU 副风扇非连续降序地址已核实", palette))
        .child(matrix_row("性能模式 0x0751 + 0x0726 Bit7 + PL 0x0783..85", "VERIFIED", BadgeTone::Success, "RamFan1p5 实际路径，绝不写 0x07AB", palette))
        .child(matrix_row("RamFan1p5 开关 0x07C6 Bit2 与占空比 ×2", "VERIFIED", BadgeTone::Success, "保留低两位 Whisper，写前先清后判", palette))
        .child(matrix_row("电池温度 0x04A2/0x04A3 (16位小端 0.1K)", "VERIFIED", BadgeTone::Success, "SMBus/SBS 规范，5.17.51.48 常量+实机 28.9°C 核实", palette))
        .child(matrix_row("电池循环次数 0x04A6/0x04A7 (16位小端)", "VERIFIED", BadgeTone::Success, "5.17.51.48 常量+实机只读核实", palette))
        .child(matrix_row("风扇表迟滞物理升降温方向", "INFERRED_STATIC_ONLY", BadgeTone::Warning, "仅静态反编译确认，实机待单步观察", palette))
        .child(matrix_row("EC 温度候选 0x043E / 0x044F", "UNVERIFIED", BadgeTone::Danger, "GPU 优先取 NVML；0x043E 实测与 Thermal Zone 仅差 0.2°C，仍作只读候选", palette))
        .child(matrix_row("单区键盘 0x078C / 0x0767 / 0x0769..6B", "UNVERIFIED", BadgeTone::Danger, "实机 0x62/0x60 均 Bit4=0，与 setter 存在差异，永久拦截写入", palette))
        .child(matrix_row("旧版模式索引寄存器 0x07AB", "UNVERIFIED", BadgeTone::Danger, "非本机路径，Guard 永久拒绝写入", palette));

    // 审计日志表
    let filtered = store.filtered_audit();
    let reload_cb = on_action.clone();
    let mut filter_bar = div().flex().items_center().gap(px(6.));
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
            .on_click(move |_, _, cx| cb(DiagnosticsAction::SetFilter(f), cx)),
        );
    }

    let mut audit_card = div()
        .w_full()
        .p(px(18.))
        .rounded(px(12.))
        .bg(palette.card)
        .border_1()
        .border_color(palette.border)
        .flex()
        .flex_col()
        .gap(px(10.))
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
                                .text_size(px(14.))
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
                        .on_click(move |_, _, cx| reload_cb(DiagnosticsAction::RefreshAudit, cx)),
                ),
        )
        .child(
            div()
                .flex()
                .px(px(8.))
                .py(px(4.))
                .text_size(px(11.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(palette.fg_muted)
                .border_b_1()
                .border_color(palette.border)
                .child(div().w(px(148.)).child("时间 (UTC)"))
                .child(div().w(px(126.)).child("动作"))
                .child(div().w(px(72.)).child("寄存器"))
                .child(div().w(px(90.)).child("变更"))
                .child(div().w(px(64.)).child("状态"))
                .child(div().flex_1().child("说明 / 错误码")),
        );

    if filtered.is_empty() {
        audit_card = audit_card.child(
            div()
                .py(px(20.))
                .flex()
                .justify_center()
                .text_size(px(12.5))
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

            audit_card = audit_card.child(
                div()
                    .flex()
                    .items_center()
                    .px(px(8.))
                    .py(px(5.))
                    .border_b_1()
                    .border_color(palette.border.opacity(0.5))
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
                            .w(px(126.))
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
                    .child(div().flex_1().min_w_0().text_color(palette.fg_muted).child(detail)),
            );
        }
    }

    div()
        .flex()
        .flex_col()
        .gap(px(16.))
        .child(div().flex().gap(px(16.)).child(status_card).child(hotkey_card))
        .child(display_card)
        .child(matrix)
        .child(audit_card)
        .into_any_element()
}

fn kv_line(k: &'static str, v: String, palette: &Palette) -> AnyElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(10.))
        .text_size(px(12.5))
        .child(div().text_color(palette.fg_muted).child(k))
        .child(
            div()
                .font_family(MONO_FONT_FAMILY)
                .text_color(palette.fg)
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
        .py(px(6.))
        .rounded(px(8.))
        .bg(palette.surface)
        .border_1()
        .border_color(palette.border.opacity(0.65))
        .text_size(px(12.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(protocol_badge(status, tone, palette))
                .child(
                    div()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.fg)
                        .child(item),
                ),
        )
        .child(div().text_color(palette.fg_muted).child(note))
        .into_any_element()
}
