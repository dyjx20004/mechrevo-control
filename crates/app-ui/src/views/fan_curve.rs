//! 风扇曲线视图：CPU/GPU 切换、参考表、RamFan1p5 开关、交互画布与 16 档紧凑表格。

use gpui::{
    AnyElement, App, Bounds, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Pixels, Point, Styled, Window, div, px,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::switch::Switch;
use gpui_component::{Disableable as _, Sizable as _};
use hw_core::registers::{FAN_UNUSED_TEMP, PresetMode, default_fan_table};
use hw_core::validate_fan_curve;

use crate::components::fan_curve_canvas::{FanCurveCanvasProps, render_fan_curve_canvas};
use crate::components::{BadgeTone, protocol_badge};
use crate::state::{AppStore, FanSide};
use crate::theme::{MONO_FONT_FAMILY, Palette};

pub enum FanCurveAction {
    SwitchSide(FanSide),
    SelectRef(PresetMode),
    LoadRefIntoDraft,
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

    // 顶部工具栏
    let side_cpu = on_action.clone();
    let side_gpu = on_action.clone();
    let load_ref = on_action.clone();
    let toggle_cb = on_action.clone();

    let mut toolbar = div()
        .w_full()
        .p(px(14.))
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
                .items_center()
                .gap(px(8.))
                .child(
                    if draft.side == FanSide::Cpu {
                        Button::new("fan-side-cpu").primary()
                    } else {
                        Button::new("fan-side-cpu").secondary()
                    }
                    .small()
                    .label("CPU 主风扇")
                    .on_click(move |_, _, cx| side_cpu(FanCurveAction::SwitchSide(FanSide::Cpu), cx)),
                )
                .child(
                    if draft.side == FanSide::Gpu {
                        Button::new("fan-side-gpu").primary()
                    } else {
                        Button::new("fan-side-gpu").secondary()
                    }
                    .small()
                    .label("GPU 副风扇")
                    .on_click(move |_, _, cx| side_gpu(FanCurveAction::SwitchSide(FanSide::Gpu), cx)),
                )
                .child(div().w(px(1.)).h(px(20.)).bg(palette.border).mx(px(4.)))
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
        .child(canvas_el);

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
        .bg(palette.card_gradient())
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

    div()
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(toolbar)
        .child(div().flex().gap(px(14.)).items_start().child(left_col).child(table))
        .into_any_element()
}
