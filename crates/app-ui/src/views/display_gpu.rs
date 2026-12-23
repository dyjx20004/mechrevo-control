//! 显示与显卡视图：分段刻度刷新率滑块、原厂 ICC 色彩校色与独显 dGPU 周期重置。

use gpui::{AnyElement, App, FontWeight, IntoElement, ParentElement, Styled, div, px};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::switch::Switch;
use gpui_component::{Disableable as _, Icon, Sizable as _};
use gpui_kit_assets::IconName;

use crate::components::stepped_slider::{StepOption, SteppedSliderProps, render_stepped_slider};
use crate::components::{BadgeTone, protocol_badge};
use crate::state::AppStore;
use crate::theme::{MONO_FONT_FAMILY, Palette};

pub enum DisplayGpuAction {
    SetRefreshRate(u32),
    ToggleAutoRefreshOnPower(bool),
    ToggleSyncRefreshWithMode(bool),
    ApplyOemColorProfile,
    RestoreStandardColorProfile,
    TriggerDgpuCycle,
}

pub fn render_display_gpu<F>(store: &AppStore, palette: &Palette, on_action: F) -> AnyElement
where
    F: Fn(DisplayGpuAction, &mut App) + Clone + 'static,
{
    let dr = &store.display_refresh;
    let res_text = if dr.width > 0 && dr.height > 0 {
        format!("{} × {}", dr.width, dr.height)
    } else {
        "未检测到主显示器".to_string()
    };

    let mut hz_list = if dr.supported_hz.is_empty() {
        vec![60, 120, 240]
    } else {
        dr.supported_hz.clone()
    };
    hz_list.sort_unstable();
    hz_list.dedup();
    let cur_hz_idx = hz_list
        .iter()
        .position(|&h| h == dr.current_hz)
        .unwrap_or(hz_list.len().saturating_sub(1));
    let hz_options: Vec<StepOption> = hz_list
        .iter()
        .map(|h| StepOption::simple(format!("{h} Hz")))
        .collect();
    let hz_for_cb = hz_list.clone();
    let hz_cb = on_action.clone();
    let hz_slider = render_stepped_slider(
        SteppedSliderProps {
            id_prefix: "dg-hz-slider",
            title: Some("目标刷新率"),
            badge_text: Some(format!("{} Hz", dr.current_hz)),
            options: hz_options,
            selected_index: cur_hz_idx,
            disabled: false,
            compact: false,
        },
        palette,
        move |idx, cx| {
            if let Some(&hz) = hz_for_cb.get(idx) {
                hz_cb(DisplayGpuAction::SetRefreshRate(hz), cx);
            }
        },
    );

    let power_cb = on_action.clone();
    let mode_cb = on_action.clone();
    let refresh_card = div()
        .w_full()
        .p(px(20.))
        .rounded(px(palette.card_radius))
        .bg(palette.card)
        .border_1()
        .border_color(palette.border)
        .flex()
        .flex_col()
        .gap(px(16.))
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
                                .rounded(px((palette.card_radius - 2.0).max(4.0)))
                                .bg(palette.accent_soft)
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(
                                    Icon::new(IconName::Monitor)
                                        .size(px(17.))
                                        .text_color(palette.accent),
                                ),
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
                                        .child("屏幕刷新率管理"),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(palette.fg_muted)
                                        .child("即切即生效，离电 60 Hz 可显著提升续航"),
                                ),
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
                                .text_size(px(24.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(palette.fg)
                                .child(format!("{}", dr.current_hz)),
                        )
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(palette.fg_subtle)
                                .child(format!("Hz · {res_text}")),
                        ),
                ),
        )
        .child(
            div()
                .p(px(14.))
                .rounded(px((palette.card_radius - 2.0).max(4.0)))
                .bg(palette.surface_elevated)
                .child(hz_slider),
        )
        .child(
            div()
                .pt(px(4.))
                .flex()
                .items_center()
                .gap(px(24.))
                .flex_wrap()
                .child(
                    Switch::new("dg-auto-hz-power")
                        .checked(store.auto_refresh_on_power)
                        .label(format!(
                            "插电 / 电池自动切换（AC {} Hz / 电池 {} Hz）",
                            store.ac_refresh_hz, store.dc_refresh_hz
                        ))
                        .on_change(move |checked, _, cx| {
                            power_cb(DisplayGpuAction::ToggleAutoRefreshOnPower(*checked), cx);
                        }),
                )
                .child(
                    Switch::new("dg-sync-hz-mode")
                        .checked(store.sync_refresh_with_mode)
                        .label("随性能模式自动联动（办公低刷 / 游戏高刷）")
                        .on_change(move |checked, _, cx| {
                            mode_cb(DisplayGpuAction::ToggleSyncRefreshWithMode(*checked), cx);
                        }),
                ),
        );

    // 原厂出厂 ICC 校色
    let cp = &store.color_profile;
    let oem_found = cp.oem_icc_path.is_some();
    let oem_name = cp
        .oem_icc_name
        .clone()
        .unwrap_or_else(|| "未探测到原厂 ICC 文件".to_string());
    let cur_icc = cp
        .current_default
        .clone()
        .unwrap_or_else(|| "Windows 默认色彩空间".to_string());
    let apply_icc_cb = on_action.clone();
    let restore_icc_cb = on_action.clone();

    let color_card = div()
        .flex_1()
        .min_w_0()
        .p(px(20.))
        .rounded(px(palette.card_radius))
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
                            Icon::new(IconName::Palette)
                                .size(px(18.))
                                .text_color(palette.violet),
                        )
                        .child(
                            div()
                                .text_size(px(15.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(palette.fg)
                                .child("原厂色彩校色 (ICC)"),
                        ),
                )
                .child(if cp.oem_active {
                    protocol_badge("原厂已启用", BadgeTone::Success, palette)
                } else if oem_found {
                    protocol_badge("可一键应用", BadgeTone::Accent, palette)
                } else {
                    protocol_badge("未找到文件", BadgeTone::Neutral, palette)
                }),
        )
        .child(kv_row("原厂校色文件", oem_name, palette))
        .child(kv_row("当前默认配置", cur_icc, palette))
        .child(
            div()
                .text_size(px(12.))
                .text_color(palette.fg_subtle)
                .child("直接读取并切换原厂屏幕出厂校色文件，仅修改当前用户色彩配置，随时可恢复标准 sRGB。"),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .pt(px(4.))
                .child(
                    Button::new("icc-apply-oem")
                        .primary()
                        .small()
                        .label("应用原厂校色")
                        .disabled(!oem_found || cp.oem_active)
                        .on_click(move |_, _, cx| {
                            apply_icc_cb(DisplayGpuAction::ApplyOemColorProfile, cx)
                        }),
                )
                .child(
                    Button::new("icc-restore")
                        .secondary()
                        .small()
                        .label("恢复 Windows 标准")
                        .on_click(move |_, _, cx| {
                            restore_icc_cb(DisplayGpuAction::RestoreStandardColorProfile, cx)
                        }),
                ),
        );

    // 独显状态与 dGPU 周期
    let tel = store.telemetry.as_ref();
    let gpu_online = tel.is_some_and(|t| t.nvml.available);
    let gpu_state_text = if gpu_online {
        "活跃运行中"
    } else {
        "D3Cold 休眠省电"
    };
    let gpu_mem = tel
        .and_then(|t| match (t.nvml.memory_used_mb, t.nvml.memory_total_mb) {
            (Some(u), Some(tot)) => Some(format!("{:.1} / {:.1} GB", u / 1024.0, tot / 1024.0)),
            _ => None,
        })
        .unwrap_or_else(|| "0 W (节能休眠)".to_string());
    let gpu_power = tel
        .and_then(|t| t.nvml.power_w)
        .map(|w| format!("{w:.1} W"))
        .unwrap_or_else(|| "--".to_string());
    let cycle_cb = on_action.clone();

    let dgpu_card = div()
        .flex_1()
        .min_w_0()
        .p(px(20.))
        .rounded(px(palette.card_radius))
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
                            Icon::new(IconName::Layers)
                                .size(px(18.))
                                .text_color(palette.warning),
                        )
                        .child(
                            div()
                                .text_size(px(15.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(palette.fg)
                                .child("独立显卡控制 (RTX 4060)"),
                        ),
                )
                .child(protocol_badge(
                    if gpu_online { "活跃" } else { "休眠" },
                    if gpu_online {
                        BadgeTone::Success
                    } else {
                        BadgeTone::Neutral
                    },
                    palette,
                )),
        )
        .child(kv_row("当前状态", gpu_state_text.to_string(), palette))
        .child(kv_row("显存 / 功耗", format!("{gpu_mem} · {gpu_power}"), palette))
        .child(
            div()
                .text_size(px(12.))
                .text_color(palette.fg_subtle)
                .child("独显直连 / 混合输出需在 BIOS 切换。若离电时后台进程占用独显导致耗电，可点击下方按钮安全重启独显适配器（将请求管理员授权，耗时约 3 秒）。"),
        )
        .child(
            div().pt(px(4.)).child(
                Button::new("dgpu-cycle-btn")
                    .secondary()
                    .small()
                    .icon(IconName::RotateCw)
                    .label(if store.dgpu_cycling {
                        "正在重置独显..."
                    } else {
                        "dGPU 周期（强制释放独显）"
                    })
                    .loading(store.dgpu_cycling)
                    .disabled(store.dgpu_cycling)
                    .on_click(move |_, _, cx| {
                        cycle_cb(DisplayGpuAction::TriggerDgpuCycle, cx)
                    }),
            ),
        );

    div()
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(refresh_card)
        .child(div().flex().gap(px(14.)).child(color_card).child(dgpu_card))
        .into_any_element()
}

fn kv_row(k: &'static str, v: String, palette: &Palette) -> AnyElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.))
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
