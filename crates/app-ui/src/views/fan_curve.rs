//! 风扇曲线视图：CPU/GPU 切换、参考表、RamFan1p5 开关、交互画布与 16 档紧凑表格。

use gpui::{
    AnyElement, App, Bounds, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Pixels, Point, Styled, Window, div, px,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::switch::Switch;
use gpui_component::{Disableable as _, Icon, Sizable as _};
use gpui_kit_assets::IconName;
use hw_core::registers::{
    DualFanTable, FAN_UNUSED_TEMP, FanCurve, FanPoint, PerfMode, PresetMode, default_fan_table,
};
use hw_core::validate_fan_curve;

use crate::components::fan_curve_canvas::{FanCurveCanvasProps, render_fan_curve_canvas};
use crate::components::segmented_slider::{
    SegmentOption, section_header, segmented_slider, segmented_slider_opt,
};
use crate::components::{BadgeTone, protocol_badge};
use crate::state::{AppStore, FanSide};
use crate::theme::{MONO_FONT_FAMILY, Palette};

/// 4 套一键风扇预设档位（全部保证 100% 通过 `validate_fan_curve` 安全护栏）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FanCurvePreset {
    SilentOffice,
    BalancedGaming,
    CoolTurbo,
    MaxCool,
}

impl FanCurvePreset {
    pub const ALL: [FanCurvePreset; 4] = [
        Self::SilentOffice,
        Self::BalancedGaming,
        Self::CoolTurbo,
        Self::MaxCool,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::SilentOffice => "静音办公",
            Self::BalancedGaming => "均衡游戏",
            Self::CoolTurbo => "低温狂暴",
            Self::MaxCool => "极寒满载",
        }
    }

    pub const fn index(self) -> usize {
        match self {
            Self::SilentOffice => 0,
            Self::BalancedGaming => 1,
            Self::CoolTurbo => 2,
            Self::MaxCool => 3,
        }
    }

    pub const fn from_index(idx: usize) -> Self {
        match idx {
            0 => Self::SilentOffice,
            1 => Self::BalancedGaming,
            2 => Self::CoolTurbo,
            _ => Self::MaxCool,
        }
    }
}

fn build_preset_curve(active: &[(u8, u8, u8)]) -> FanCurve {
    let last_duty = active.last().map(|p| p.2).unwrap_or(100);
    std::array::from_fn(|i| {
        let (up_t, down_t, duty) = if let Some(&pt) = active.get(i) {
            pt
        } else {
            (FAN_UNUSED_TEMP, FAN_UNUSED_TEMP, last_duty)
        };
        FanPoint {
            id: i as u8,
            up_t,
            down_t,
            duty,
        }
    })
}

pub fn preset_fan_table(preset: FanCurvePreset) -> DualFanTable {
    match preset {
        FanCurvePreset::SilentOffice => {
            let c = build_preset_curve(&[
                (0, 48, 0),
                (47, 55, 25),
                (54, 60, 30),
                (59, 65, 38),
                (64, 70, 48),
                (69, 75, 58),
                (74, 80, 68),
                (79, 85, 75),
                (84, 89, 85),
                (88, 255, 95),
            ]);
            DualFanTable { cpu: c, gpu: c }
        }
        FanCurvePreset::BalancedGaming => default_fan_table(PresetMode::Gaming),
        FanCurvePreset::CoolTurbo => {
            let c = build_preset_curve(&[
                (0, 45, 0),
                (44, 50, 35),
                (49, 55, 45),
                (54, 60, 55),
                (59, 65, 65),
                (64, 70, 72),
                (69, 75, 80),
                (74, 80, 88),
                (79, 85, 95),
                (84, 255, 100),
            ]);
            DualFanTable { cpu: c, gpu: c }
        }
        FanCurvePreset::MaxCool => {
            let c = build_preset_curve(&[
                (0, 40, 0),
                (39, 45, 40),
                (44, 50, 48),
                (49, 55, 55),
                (54, 60, 65),
                (59, 65, 75),
                (64, 70, 85),
                (69, 75, 92),
                (74, 80, 96),
                (79, 255, 100),
            ]);
            DualFanTable { cpu: c, gpu: c }
        }
    }
}

pub enum FanCurveAction {
    SwitchSide(FanSide),
    SelectRef(PresetMode),
    LoadRefIntoDraft,
    ApplyPreset(FanCurvePreset),
    ToggleEnable(bool),
    SelectSlot(usize),
    AdjustSlotDuty { idx: usize, delta: i16 },
    ApplyCurve,
    DiscardDraft,
    ResetDefault,
}

pub fn render_fan_curve<F, D, M, U>(
    store: &AppStore,
    palette: &Palette,
    on_action: F,
    on_canvas_down: D,
    on_canvas_move: M,
    on_canvas_up: U,
) -> AnyElement
where
    F: Fn(FanCurveAction, &mut App) + Clone + 'static,
    D: Fn(Point<Pixels>, Bounds<Pixels>, &mut Window, &mut App) + 'static,
    M: Fn(Point<Pixels>, Bounds<Pixels>, &mut Window, &mut App) + 'static,
    U: Fn(&mut Window, &mut App) + 'static,
{
    let draft = &store.draft_fan;
    let can_write = store.can_write();
    let busy_save = store.is_busy("set_fan_curve");
    let busy_reset = store.is_busy("reset_fan_curve");

    let active_curve = *draft.active_curve();
    let ref_table = default_fan_table(draft.ref_mode);
    let ref_curve = match draft.side {
        FanSide::Cpu => ref_table.cpu,
        FanSide::Gpu => ref_table.gpu,
    };
    let live_temp = store.telemetry.as_ref().map(|t| match draft.side {
        FanSide::Cpu => f32::from(t.cpu_temp),
        FanSide::Gpu => t.gpu_temp as f32,
    });

    let cpu_check = validate_fan_curve(&draft.cpu, "CPU");
    let gpu_check = validate_fan_curve(&draft.gpu, "GPU");
    let validation_err = cpu_check.err().or_else(|| gpu_check.err());

    // 顶部一键预设档位 + 状态引导条
    let preset_cb = on_action.clone();
    let cur_perf_mode = store.state.as_ref().and_then(|s| s.mode);
    let ramfan_on = store.state.as_ref().is_some_and(|s| s.ramfan1p5.enabled);
    let mode_hint = match cur_perf_mode {
        Some(PerfMode::Custom) => "当前已处于「自定义模式」，写入后立即生效。".to_string(),
        Some(m) => {
            let name = match m {
                PerfMode::Office => "办公静音",
                PerfMode::Gaming => "均衡游戏",
                PerfMode::Turbo => "狂暴释放",
                PerfMode::Custom => "自定义模式",
            };
            format!("当前处于「{name}」；点击「写入双风扇表」将直接启用自定义曲线，如需同步自定义 CPU 功耗墙请切至「自定义模式」。")
        }
        None => "正在读取当前性能模式与风扇状态...".to_string(),
    };
    let status_banner = div()
        .w_full()
        .px(px(14.))
        .py(px(10.))
        .rounded(px(10.))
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
                .items_center()
                .gap(px(8.))
                .child(Icon::new(IconName::Info).size(px(14.)).text_color(palette.accent))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(palette.fg_muted)
                        .child(mode_hint),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(if ramfan_on {
                    protocol_badge("RamFan1p5 运行中", BadgeTone::Success, palette)
                } else {
                    protocol_badge("RamFan1p5 未启用", BadgeTone::Neutral, palette)
                })
                .children(if draft.dirty {
                    Some(protocol_badge("草稿有未保存修改", BadgeTone::Warning, palette))
                } else {
                    None
                }),
        );

    let preset_card = div()
        .w_full()
        .p(px(14.))
        .rounded(px(palette.card_radius))
        .bg(palette.card)
        .border_1()
        .border_color(palette.border)
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(section_header(
            "01",
            "一键预设档位",
            Some(
                div()
                    .text_size(px(11.5))
                    .text_color(palette.fg_subtle)
                    .child("点击载入双风扇草稿，再点「写入双风扇表」生效")
                    .into_any_element(),
            ),
            palette,
        ))
        .child(segmented_slider_opt(
            "fan-preset-seg",
            FanCurvePreset::ALL
                .iter()
                .map(|p| SegmentOption::new(p.label()))
                .collect(),
            store.fan_preset_idx,
            false,
            palette,
            move |idx, cx| {
                preset_cb(FanCurveAction::ApplyPreset(FanCurvePreset::from_index(idx)), cx);
            },
        ));

    // 顶部工具栏
    let side_cb = on_action.clone();
    let load_ref = on_action.clone();
    let toggle_cb = on_action.clone();

    let mut toolbar = div()
        .w_full()
        .p(px(14.))
        .rounded(px(palette.card_radius))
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
                .items_center()
                .gap(px(10.))
                .child(div().w(px(240.)).child(segmented_slider(
                    "fan-side-seg",
                    vec![
                        SegmentOption::new("CPU 主风扇"),
                        SegmentOption::new("GPU 副风扇"),
                    ],
                    usize::from(draft.side == FanSide::Gpu),
                    false,
                    palette,
                    move |idx, cx| {
                        let side = if idx == 0 {
                            FanSide::Cpu
                        } else {
                            FanSide::Gpu
                        };
                        side_cb(FanCurveAction::SwitchSide(side), cx);
                    },
                )))
                .child(div().w(px(1.)).h(px(20.)).bg(palette.border).mx(px(2.)))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(palette.fg_muted)
                        .child("参考表:"),
                ),
        );

    let mut right_tools = div().flex().items_center().gap(px(10.));
    for (preset, label) in [
        (PresetMode::Office, "Office"),
        (PresetMode::Gaming, "Gaming"),
        (PresetMode::Turbo, "Turbo"),
    ] {
        let cb = on_action.clone();
        right_tools = right_tools.child(
            if draft.ref_mode == preset {
                Button::new(("fan-ref", preset as usize)).primary()
            } else {
                Button::new(("fan-ref", preset as usize)).ghost()
            }
            .xsmall()
            .label(label)
            .on_click(move |_, _, cx| cb(FanCurveAction::SelectRef(preset), cx)),
        );
    }

    right_tools = right_tools
        .child(
            Button::new("fan-load-ref")
                .xsmall()
                .secondary()
                .label("载入草稿")
                .on_click(move |_, _, cx| load_ref(FanCurveAction::LoadRefIntoDraft, cx)),
        )
        .child(div().w(px(1.)).h(px(20.)).bg(palette.border))
        .child(
            Switch::new("fan-ramfan-switch")
                .checked(draft.enable)
                .disabled(!can_write)
                .label("启用 RamFan1p5")
                .on_change(move |checked, _, cx| {
                    toggle_cb(FanCurveAction::ToggleEnable(*checked), cx);
                }),
        );

    toolbar = toolbar.child(right_tools);

    // 左侧：画布 + 校验错误条 + 底部按钮
    let accent = match draft.side {
        FanSide::Cpu => palette.accent,
        FanSide::Gpu => palette.violet,
    };
    let canvas_el = render_fan_curve_canvas(
        FanCurveCanvasProps {
            curve: active_curve,
            ref_curve,
            live_temp_c: live_temp,
            accent_color: accent,
            selected_slot: draft.selected_slot,
            editable: can_write,
            palette: *palette,
        },
        on_canvas_down,
        on_canvas_move,
        on_canvas_up,
    );

    let save_cb = on_action.clone();
    let discard_cb = on_action.clone();
    let reset_cb = on_action.clone();

    // 当前选中档位大白话解读条
    let slot_explain = match draft.selected_slot {
        Some(idx) if idx < active_curve.len() => {
            let pt = active_curve[idx];
            if pt.up_t == FAN_UNUSED_TEMP {
                format!("第 {idx:02} 档（尾部保留槽位）：用于标记曲线结束，不参与温控调速。")
            } else {
                let hyst = pt.down_t.saturating_sub(pt.up_t);
                if pt.down_t == FAN_UNUSED_TEMP {
                    format!(
                        "第 {idx:02} 档（最高生效档）：温度升至 {}°C 及以上时保持 {}% 转速（强制保底安全转速）。",
                        pt.up_t, pt.duty
                    )
                } else {
                    format!(
                        "第 {idx:02} 档（生效中）：温度升至 {}°C 时提速至 {}%，降温回落至 {}°C 以下降档（迟滞温差 {}°C）。",
                        pt.up_t, pt.duty, pt.down_t, hyst
                    )
                }
            }
        }
        _ => "提示：点击画布节点或右侧表格行，可查看该档位的升温触发与降温迟滞解读。".to_string(),
    };

    let mut left_col = div()
        .flex_1()
        .min_w(px(420.))
        .p(px(16.))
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
                            div()
                                .text_size(px(14.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(palette.fg)
                                .child(format!("{} 曲线编辑器", draft.side.label())),
                        )
                        .children(if draft.dirty {
                            Some(protocol_badge("未保存", BadgeTone::Warning, palette))
                        } else {
                            None
                        }),
                )
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(palette.fg_muted)
                        .child("虚线=官方参考 · 竖线=实时温度 · 可直接拖拽节点"),
                ),
        )
        .child(canvas_el)
        .child(
            div()
                .px(px(12.))
                .py(px(8.))
                .rounded(px(8.))
                .bg(palette.surface_elevated)
                .text_size(px(12.))
                .text_color(palette.fg_muted)
                .child(slot_explain),
        );

    if let Some(err) = &validation_err {
        left_col = left_col.child(
            div()
                .px(px(10.))
                .py(px(7.))
                .rounded(px(8.))
                .bg(palette.danger_soft)
                .border_1()
                .border_color(palette.danger.opacity(0.35))
                .text_size(px(12.))
                .text_color(palette.danger)
                .child(err.message.clone()),
        );
    }

    left_col = left_col.child(
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .child(
                Button::new("fan-reset-default")
                    .small()
                    .secondary()
                    .label("恢复官方默认表")
                    .loading(busy_reset)
                    .disabled(!can_write || busy_reset || busy_save)
                    .on_click(move |_, _, cx| reset_cb(FanCurveAction::ResetDefault, cx)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        Button::new("fan-discard")
                            .small()
                            .secondary()
                            .label("放弃草稿")
                            .disabled(!draft.dirty)
                            .on_click(move |_, _, cx| discard_cb(FanCurveAction::DiscardDraft, cx)),
                    )
                    .child(
                        Button::new("fan-apply")
                            .small()
                            .primary()
                            .label("写入双风扇表")
                            .loading(busy_save)
                            .disabled(!can_write || busy_save || busy_reset || validation_err.is_some())
                            .on_click(move |_, _, cx| save_cb(FanCurveAction::ApplyCurve, cx)),
                    ),
            ),
    );

    // 右侧：16 档紧凑表格（255 未用尾部槽位弱化显示）
    let mut table = div()
        .w(px(300.))
        .flex_shrink_0()
        .p(px(14.))
        .pb(px(16.))
        .rounded(px(palette.card_radius))
        .bg(palette.card)
        .border_1()
        .border_color(palette.border)
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .pb(px(6.))
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(palette.fg)
                        .child(if store.geek_mode {
                            "16 档明细 (0x0F00–0x0F5F)"
                        } else {
                            "16 档转速明细"
                        }),
                ),
        )
        .child(
            div()
                .flex()
                .px(px(6.))
                .py(px(3.))
                .text_size(px(11.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(palette.fg_muted)
                .child(div().w(px(28.)).child("#"))
                .child(div().w(px(48.)).child("升°C"))
                .child(div().w(px(48.)).child("降°C"))
                .child(div().flex_1().child("占空比"))
                .child(div().w(px(46.)).child("微调")),
        );

    for (i, pt) in active_curve.iter().enumerate() {
        let unused = pt.up_t == FAN_UNUSED_TEMP;
        let selected = draft.selected_slot == Some(i);
        let sel_cb = on_action.clone();
        let dec_cb = on_action.clone();
        let inc_cb = on_action.clone();
        let text_color = if unused {
            palette.fg_subtle
        } else {
            palette.fg
        };

        table = table.child(
            div()
                .id(("fan-row", i))
                .flex()
                .items_center()
                .px(px(6.))
                .py(px(1.5))
                .rounded(px(6.))
                .bg(if selected {
                    palette.accent_soft
                } else if i % 2 == 1 {
                    palette.card_hover.opacity(0.45)
                } else {
                    palette.card
                })
                .text_size(px(11.5))
                .font_family(MONO_FONT_FAMILY)
                .text_color(text_color)
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    sel_cb(FanCurveAction::SelectSlot(i), cx);
                })
                .child(div().w(px(28.)).child(format!("{i:02}")))
                .child(div().w(px(48.)).child(format!("{}", pt.up_t)))
                .child(div().w(px(48.)).child(format!("{}", pt.down_t)))
                .child(div().flex_1().child(format!("{}%", pt.duty)))
                .child(
                    div()
                        .w(px(46.))
                        .flex()
                        .items_center()
                        .gap(px(2.))
                        .child(
                            Button::new(("fan-d-dec", i))
                                .ghost()
                                .xsmall()
                                .label("-")
                                .disabled(unused || pt.duty == 0)
                                .on_click(move |_, _, cx| {
                                    dec_cb(FanCurveAction::AdjustSlotDuty { idx: i, delta: -5 }, cx)
                                }),
                        )
                        .child(
                            Button::new(("fan-d-inc", i))
                                .ghost()
                                .xsmall()
                                .label("+")
                                .disabled(unused || pt.duty >= 100)
                                .on_click(move |_, _, cx| {
                                    inc_cb(FanCurveAction::AdjustSlotDuty { idx: i, delta: 5 }, cx)
                                }),
                        ),
                ),
        );
    }

    let tips_card = div()
        .w_full()
        .p(px(16.))
        .rounded(px(palette.card_radius))
        .bg(palette.card)
        .border_1()
        .border_color(palette.border)
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(section_header("02", "调校参考建议", None, palette))
        .child(
            div()
                .flex()
                .gap(px(12.))
                .child(tip_tile(
                    "待机静音区 (≤55°C)",
                    "建议设 20%–35%，日常办公与网页浏览几乎听不到风声。",
                    palette.success,
                    palette,
                ))
                .child(tip_tile(
                    "游戏甜点区 (60°C–80°C)",
                    "建议线性设 45%–75%，升/降温保持 4°C–6°C 迟滞防风扇反复抽风。",
                    palette.accent,
                    palette,
                ))
                .child(tip_tile(
                    "高温安全红区 (≥85°C)",
                    "硬件护栏强制 ≥75%（画布右下红色区域），防止高负载过热降频。",
                    palette.danger,
                    palette,
                )),
        );

    div()
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(status_banner)
        .child(preset_card)
        .child(toolbar)
        .child(div().flex().gap(px(14.)).items_start().child(left_col).child(table))
        .child(tips_card)
        .into_any_element()
}

fn tip_tile(
    title: &'static str,
    desc: &'static str,
    dot_color: gpui::Hsla,
    palette: &Palette,
) -> AnyElement {
    div()
        .flex_1()
        .min_w_0()
        .p(px(12.))
        .rounded(px(8.))
        .bg(palette.surface_elevated)
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(div().size(px(6.)).rounded(px(999.)).bg(dot_color))
                .child(
                    div()
                        .text_size(px(12.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(palette.fg)
                        .child(title),
                ),
        )
        .child(
            div()
                .text_size(px(11.5))
                .text_color(palette.fg_muted)
                .child(desc),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_four_fan_presets_pass_safety_validation() {
        for preset in FanCurvePreset::ALL {
            let table = preset_fan_table(preset);
            assert!(
                validate_fan_curve(&table.cpu, "CPU").is_ok(),
                "{:?} CPU preset failed validation",
                preset
            );
            assert!(
                validate_fan_curve(&table.gpu, "GPU").is_ok(),
                "{:?} GPU preset failed validation",
                preset
            );
        }
    }
}
