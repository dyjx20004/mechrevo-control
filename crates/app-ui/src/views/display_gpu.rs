//! 显示与显卡视图：分段胶囊滑块（刷新率 / 色彩校色）+ dGPU 周期。

use gpui::{AnyElement, App, Entity, FontWeight, IntoElement, ParentElement, Styled, div, px};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::slider::{Slider, SliderState};
use gpui_component::switch::Switch;
use gpui_component::{Disableable as _, Icon, Sizable as _};
use gpui_kit_assets::IconName;

use crate::components::segmented_slider::{
    SegmentOption, section_header, segmented_slider, stepper_pill,
};
use crate::components::{BadgeTone, protocol_badge};
use crate::state::AppStore;
use crate::theme::{MONO_FONT_FAMILY, Palette};

pub enum DisplayGpuAction {
    SetRefreshRate(u32),
    SetBrightness(u8),
    ToggleAutoRefreshOnPower(bool),
    ToggleSyncRefreshWithMode(bool),
    ApplyOemColorProfile,
    RestoreStandardColorProfile,
    TriggerDgpuCycle,
}

pub fn render_display_gpu<F>(
    store: &AppStore,
    brightness_slider: &Entity<SliderState>,
    palette: &Palette,
    on_action: F,
) -> AnyElement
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
    let hz_for_cb = hz_list.clone();
    let hz_cb = on_action.clone();
    let hz_options: Vec<SegmentOption> = hz_list
        .iter()
        .map(|h| SegmentOption::new(format!("{h} Hz")))
        .collect();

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
        .gap(px(14.))
        .child(section_header(
            "01",
            "屏幕刷新率",
            Some(
                div()
                    .flex()
                    .items_baseline()
                    .gap(px(6.))
                    .child(
                        div()
                            .font_family(MONO_FONT_FAMILY)
                            .text_size(px(18.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(palette.fg)
                            .child(format!("{} Hz", dr.current_hz)),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(palette.fg_subtle)
                            .child(res_text),
                    )
                    .into_any_element(),
            ),
            palette,
        ))
        .child(segmented_slider(
            "dg-hz-seg",
            hz_options,
            cur_hz_idx,
            false,
            palette,
            move |idx, cx| {
                if let Some(&hz) = hz_for_cb.get(idx) {
                    hz_cb(DisplayGpuAction::SetRefreshRate(hz), cx);
                }
            },
        ))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(24.))
                .flex_wrap()
                .pt(px(2.))
                .child(
                    Switch::new("dg-auto-hz-power")
                        .checked(store.power_auto_enabled)
                        .label(format!(
                            "插电 / 电池自动切换（AC {} / 电池 {}，与「电池与电源」同步）",
                            store
                                .ac_rule
                                .refresh_hz
                                .map(|h| format!("{h} Hz"))
                                .unwrap_or_else(|| "保持不变".to_string()),
                            store
                                .dc_rule
                                .refresh_hz
                                .map(|h| format!("{h} Hz"))
                                .unwrap_or_else(|| "保持不变".to_string()),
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

    // 02 / 内屏亮度
    let cur_bright = store.system_quick.brightness_pct.unwrap_or(70).min(100);
    let bright_avail = store.system_quick.brightness_pct.is_some() || store.is_mock;
    let b_dec_cb = on_action.clone();
    let b_inc_cb = on_action.clone();
    let b_seg_cb = on_action.clone();
    let bright_presets = [25u8, 50, 75, 100];
    let b_idx = bright_presets
        .iter()
        .position(|&p| p == cur_bright)
        .unwrap_or_else(|| {
            bright_presets
                .iter()
                .enumerate()
                .min_by_key(|(_, p)| p.abs_diff(cur_bright))
                .map(|(i, _)| i)
                .unwrap_or(2)
        });

    let brightness_card = div()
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
            "内屏亮度",
            Some(stepper_pill(
                "dg-bright-step",
                format!("{cur_bright}%"),
                bright_avail && cur_bright > 0,
                bright_avail && cur_bright < 100,
                palette,
                move |cx| {
                    b_dec_cb(
                        DisplayGpuAction::SetBrightness(cur_bright.saturating_sub(5)),
                        cx,
                    )
                },
                move |cx| {
                    b_inc_cb(
                        DisplayGpuAction::SetBrightness((cur_bright + 5).min(100)),
                        cx,
                    )
                },
            )),
            palette,
        ))
        .child(
            div()
                .px(px(6.))
                .child(Slider::new(brightness_slider).horizontal()),
        )
        .child(segmented_slider(
            "dg-bright-seg",
            vec![
                SegmentOption::new("25%").with_icon(IconName::SunMedium),
                SegmentOption::new("50%").with_icon(IconName::SunMedium),
                SegmentOption::new("75%").with_icon(IconName::Sun),
                SegmentOption::new("100%").with_icon(IconName::Sun),
            ],
            b_idx,
            !bright_avail,
            palette,
            move |idx, cx| {
                if let Some(&pct) = bright_presets.get(idx) {
                    b_seg_cb(DisplayGpuAction::SetBrightness(pct), cx);
                }
            },
        ));

    // 03 / 出厂色彩校色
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
    let icc_cb = on_action.clone();
    let oem_label = if oem_found {
        "原厂校色 (BOE0C8E)"
    } else {
        "未探测到原厂 ICC"
    };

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
        .child(section_header(
            "03",
            "出厂色彩校色",
            Some(if cp.oem_active {
                protocol_badge("原厂已启用", BadgeTone::Success, palette)
            } else if oem_found {
                protocol_badge("可一键切换", BadgeTone::Accent, palette)
            } else {
                protocol_badge("未找到文件", BadgeTone::Neutral, palette)
            }),
            palette,
        ))
        .child(segmented_slider(
            "dg-icc-seg",
            vec![
                SegmentOption::new("Windows 标准"),
                SegmentOption::new(oem_label),
            ],
            usize::from(cp.oem_active),
            !oem_found,
            palette,
            move |idx, cx| {
                if idx == 0 {
                    icc_cb(DisplayGpuAction::RestoreStandardColorProfile, cx);
                } else {
                    icc_cb(DisplayGpuAction::ApplyOemColorProfile, cx);
                }
            },
        ))
        .child(kv_row("原厂校色文件", oem_name, palette))
        .child(kv_row("当前默认配置", cur_icc, palette))
        .child(
            div()
                .text_size(px(12.))
                .text_color(palette.fg_subtle)
                .child("仅修改当前用户色彩配置，随时可一键切回 Windows 标准 sRGB。"),
        );

    // 04 / 独立显卡控制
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
        .child(section_header(
            "04",
            "独立显卡控制 (RTX 4060)",
            Some(protocol_badge(
                if gpu_online { "活跃" } else { "休眠" },
                if gpu_online {
                    BadgeTone::Success
                } else {
                    BadgeTone::Neutral
                },
                palette,
            )),
            palette,
        ))
        .child(kv_row("当前状态", gpu_state_text.to_string(), palette))
        .child(kv_row("显存 / 功耗", format!("{gpu_mem} · {gpu_power}"), palette))
        .child(
            div()
                .text_size(px(12.))
                .text_color(palette.fg_subtle)
                .child("独显直连 / 混合输出需在 BIOS 切换。若离电时后台进程占用独显导致耗电，可安全重启独显适配器（将请求管理员授权，耗时约 3 秒）。"),
        )
        .child(
            div().pt(px(2.)).child(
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
        .child(brightness_card)
        .child(div().flex().gap(px(14.)).child(color_card).child(dgpu_card))
        .into_any_element()
}

fn kv_row(k: &'static str, v: String, palette: &Palette) -> AnyElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .px(px(12.))
        .py(px(7.))
        .rounded(px(8.))
        .bg(palette.surface_elevated)
        .text_size(px(12.5))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_color(palette.fg_muted)
                .flex_shrink_0()
                .child(Icon::new(IconName::Info).size(px(13.)).text_color(palette.fg_subtle))
                .child(k),
        )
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
