//! 性能与散热视图：分段 Tab 整合「模式与功耗墙」「16 档风扇曲线」「场景方案」。

use gpui::{
    AnyElement, App, Bounds, Entity, FontWeight, IntoElement, ParentElement, Pixels, Point, Styled,
    Window, div, px,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::slider::{Slider, SliderState};
use gpui_component::{Disableable as _, Icon, Sizable as _};
use gpui_kit_assets::IconName;
use hw_core::registers::{PerfMode, PowerLimits, PresetMode, default_power_limits};
use hw_core::validate_power_limits;

use crate::components::stepped_slider::{StepOption, SteppedSliderProps, render_stepped_slider};
use crate::components::{BadgeTone, protocol_badge};
use crate::state::{AppStore, PerfSubTab};
use crate::theme::{MONO_FONT_FAMILY, Palette};
use crate::views::fan_curve::{FanCurveAction, render_fan_curve};

pub enum PerfAction {
    SwitchSubTab(PerfSubTab),
    SelectMode(PerfMode),
    ApplyPlPreset(PowerLimits),
    AdjustPl { which: u8, delta: i16 },
    ApplyCustomPl,
    DiscardPl,
    ApplyProfile(String),
    SaveCurrentAsProfile,
    DeleteProfile(String),
}

#[allow(clippy::too_many_arguments)]
pub fn render_performance<F, FC, D, M, U>(
    store: &AppStore,
    pl1_slider: &Entity<SliderState>,
    pl2_slider: &Entity<SliderState>,
    pl4_slider: &Entity<SliderState>,
    palette: &Palette,
    on_action: F,
    on_fan_action: FC,
    on_canvas_down: D,
    on_canvas_move: M,
    on_canvas_up: U,
) -> AnyElement
where
    F: Fn(PerfAction, &mut App) + Clone + 'static,
    FC: Fn(FanCurveAction, &mut App) + Clone + 'static,
    D: Fn(Point<Pixels>, Bounds<Pixels>, &mut Window, &mut App) + 'static,
    M: Fn(Point<Pixels>, Bounds<Pixels>, &mut Window, &mut App) + 'static,
    U: Fn(&mut Window, &mut App) + 'static,
{
    // 顶部简洁分段 Tab
    let mut subtab_bar = div()
        .p(px(4.))
        .rounded(px(12.))
        .bg(palette.surface)
        .border_1()
        .border_color(palette.border)
        .flex()
        .items_center()
        .gap(px(4.));

    for sub in PerfSubTab::ALL {
        let active = store.perf_subtab == sub;
        let cb = on_action.clone();
        subtab_bar = subtab_bar.child(
            if active {
                Button::new(("perf-sub", sub as usize)).primary()
            } else {
                Button::new(("perf-sub", sub as usize)).ghost()
            }
            .small()
            .label(sub.label())
            .on_click(move |_, _, cx| cb(PerfAction::SwitchSubTab(sub), cx)),
        );
    }

    let body = match store.perf_subtab {
        PerfSubTab::ModesAndPower => {
            render_modes_and_power(store, pl1_slider, pl2_slider, pl4_slider, palette, on_action)
        }
        PerfSubTab::FanCurve => render_fan_curve(
            store,
            palette,
            on_fan_action,
            on_canvas_down,
            on_canvas_move,
            on_canvas_up,
        ),
        PerfSubTab::Profiles => render_profiles_tab(store, palette, on_action),
    };

    div()
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(div().flex().items_center().justify_between().child(subtab_bar))
        .child(body)
        .into_any_element()
}

fn render_modes_and_power<F>(
    store: &AppStore,
    pl1_slider: &Entity<SliderState>,
    pl2_slider: &Entity<SliderState>,
    pl4_slider: &Entity<SliderState>,
    palette: &Palette,
    on_action: F,
) -> AnyElement
where
    F: Fn(PerfAction, &mut App) + Clone + 'static,
{
    let active_mode = store.state.as_ref().and_then(|s| s.mode);
    let can_write = store.can_write();
    let busy = store.is_busy("set_mode");
    let geek = store.geek_mode;

    let modes_order = [
        PerfMode::Office,
        PerfMode::Gaming,
        PerfMode::Turbo,
        PerfMode::Custom,
    ];
    let selected_idx = match active_mode {
        Some(PerfMode::Office) => 0,
        Some(PerfMode::Gaming) => 1,
        Some(PerfMode::Turbo) => 2,
        Some(PerfMode::Custom) => 3,
        None => 1,
    };
    let custom_ref = store
        .draft_pl
        .unwrap_or(PowerLimits { pl1: 65, pl2: 65, pl4: 100 });
    let (cur_title, cur_desc, cur_pl, cur_code, cur_accent, cur_icon) = match active_mode {
        Some(PerfMode::Office) => (
            "办公静音",
            "低噪静音与离电长续航，适合文档办公、网页与影音场景。",
            default_power_limits(PresetMode::Office),
            "0xA0",
            palette.success,
            IconName::Leaf,
        ),
        Some(PerfMode::Turbo) => (
            "狂暴释放",
            "重载渲染与高帧率释放，持续高功耗输出。",
            default_power_limits(PresetMode::Turbo),
            "0x10",
            palette.turbo,
            IconName::Zap,
        ),
        Some(PerfMode::Custom) => (
            "自定义模式",
            "自由设定 PL1/PL2/PL4 功耗墙与 16 档风扇转速曲线。",
            custom_ref,
            "0x0726 Bit7",
            palette.violet,
            IconName::SlidersHorizontal,
        ),
        _ => (
            "均衡游戏",
            "性能与噪音最佳平衡点，推荐日常与多数游戏使用。",
            default_power_limits(PresetMode::Gaming),
            "0x00",
            palette.accent,
            IconName::Gauge,
        ),
    };
    let ref_text = if geek {
        format!(
            "参考功耗 {}/{}/{} W · {cur_code}",
            cur_pl.pl1, cur_pl.pl2, cur_pl.pl4
        )
    } else {
        format!("参考功耗 {}/{}/{} W", cur_pl.pl1, cur_pl.pl2, cur_pl.pl4)
    };

    let mode_cb = on_action.clone();
    let mode_slider = render_stepped_slider(
        SteppedSliderProps {
            id_prefix: "perf-mode-slider",
            title: Some("运行档位"),
            badge_text: Some(cur_title.to_string()),
            options: vec![
                StepOption::simple("办公静音")
                    .with_sublabel("35 / 35 / 70W")
                    .with_accent(palette.success),
                StepOption::simple("均衡游戏")
                    .with_sublabel("65 / 65 / 100W")
                    .with_accent(palette.accent),
                StepOption::simple("狂暴释放")
                    .with_sublabel("90 / 90 / 100W")
                    .with_accent(palette.turbo),
                StepOption::simple("自定义模式")
                    .with_sublabel("自由功耗与曲线")
                    .with_accent(palette.violet),
            ],
            selected_index: selected_idx,
            disabled: !can_write || busy,
            compact: false,
        },
        palette,
        move |idx, cx| {
            if let Some(&mode) = modes_order.get(idx) {
                mode_cb(PerfAction::SelectMode(mode), cx);
            }
        },
    );

    let mode_master_card = div()
        .w_full()
        .p(px(20.))
        .rounded(px(palette.card_radius))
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
                .gap(px(12.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(
                            div()
                                .size(px(34.))
                                .rounded(px((palette.card_radius - 2.0).max(4.0)))
                                .bg(cur_accent.opacity(0.14))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(Icon::new(cur_icon).size(px(17.)).text_color(cur_accent)),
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
                                        .child("性能模式主控"),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(palette.fg_muted)
                                        .child(cur_desc),
                                ),
                        ),
                )
                .child(
                    div()
                        .font_family(MONO_FONT_FAMILY)
                        .text_size(px(12.))
                        .text_color(palette.fg_muted)
                        .child(ref_text),
                ),
        )
        .child(
            div()
                .p(px(16.))
                .rounded(px((palette.card_radius - 2.0).max(4.0)))
                .bg(palette.surface_elevated)
                .child(mode_slider),
        );

    // 自定义 CPU 功耗墙工作区
    let draft = store
        .draft_pl
        .unwrap_or(PowerLimits { pl1: 65, pl2: 65, pl4: 100 });
    let pl_check = validate_power_limits(draft.pl1, draft.pl2, draft.pl4);

    let mut template_bar = div().flex().items_center().gap(px(8.)).flex_wrap();
    for (idx, label, preset) in [
        (
            0usize,
            "静音 35/35/70W",
            PowerLimits { pl1: 35, pl2: 35, pl4: 70 },
        ),
        (
            1usize,
            "平衡甜点 55/65/90W",
            PowerLimits { pl1: 55, pl2: 65, pl4: 90 },
        ),
        (
            2usize,
            "狂暴满血 90/90/100W",
            PowerLimits { pl1: 90, pl2: 90, pl4: 100 },
        ),
    ] {
        let cb = on_action.clone();
        template_bar = template_bar.child(
            Button::new(("pl-tpl", idx))
                .xsmall()
                .secondary()
                .label(label)
                .on_click(move |_, _, cx| cb(PerfAction::ApplyPlPreset(preset), cx)),
        );
    }

    let slider_row = |which: u8,
                      label: &'static str,
                      addr: &'static str,
                      val: u8,
                      max_w: u8,
                      state: &Entity<SliderState>| {
        let dec_cb = on_action.clone();
        let inc_cb = on_action.clone();
        let hint = if geek {
            format!("{addr} · 15–{max_w}W")
        } else {
            format!("范围 15–{max_w}W")
        };
        div()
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
                            .gap(px(8.))
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(palette.fg)
                                    .child(label),
                            )
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .font_family(MONO_FONT_FAMILY)
                                    .text_color(palette.fg_subtle)
                                    .child(hint),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(
                                Button::new(("pl-dec", which as usize))
                                    .xsmall()
                                    .secondary()
                                    .label("-1")
                                    .disabled(val <= 15)
                                    .on_click(move |_, _, cx| {
                                        dec_cb(PerfAction::AdjustPl { which, delta: -1 }, cx)
                                    }),
                            )
                            .child(
                                div()
                                    .px(px(9.))
                                    .py(px(2.5))
                                    .rounded(px(999.))
                                    .bg(palette.accent_soft)
                                    .flex()
                                    .justify_center()
                                    .font_family(MONO_FONT_FAMILY)
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(palette.accent)
                                    .child(format!("{val} W")),
                            )
                            .child(
                                Button::new(("pl-inc", which as usize))
                                    .xsmall()
                                    .secondary()
                                    .label("+1")
                                    .disabled(val >= max_w)
                                    .on_click(move |_, _, cx| {
                                        inc_cb(PerfAction::AdjustPl { which, delta: 1 }, cx)
                                    }),
                            ),
                    ),
            )
            .child(div().px(px(6.)).child(Slider::new(state).horizontal()))
    };

    let apply_cb = on_action.clone();
    let discard_cb = on_action.clone();

    let mut panel = div()
        .w_full()
        .p(px(20.))
        .rounded(px(palette.card_radius))
        .bg(palette.card_gradient())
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
                .gap(px(12.))
                .flex_wrap()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .text_size(px(15.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(palette.fg)
                                .child("自定义 CPU 功耗墙"),
                        )
                        .children(if store.draft_pl_dirty {
                            Some(protocol_badge("待应用", BadgeTone::Warning, palette))
                        } else {
                            None
                        }),
                )
                .child(template_bar),
        )
        .child(slider_row(1, "PL1 长时稳定功耗 (SPL)", "0x0783", draft.pl1, 90, pl1_slider))
        .child(slider_row(2, "PL2 短时加速功耗 (SPPT)", "0x0784", draft.pl2, 90, pl2_slider))
        .child(slider_row(4, "PL4 瞬时峰值功耗 (FPPT)", "0x0785", draft.pl4, 100, pl4_slider));

    if let Err(err) = &pl_check {
        panel = panel.child(
            div()
                .px(px(12.))
                .py(px(8.))
                .rounded(px(8.))
                .bg(palette.danger_soft)
                .border_1()
                .border_color(palette.danger.opacity(0.35))
                .text_size(px(12.))
                .text_color(palette.danger)
                .child(err.message.clone()),
        );
    }

    panel = panel.child(
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .pt(px(6.))
            .border_t_1()
            .border_color(palette.border.opacity(0.65))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(palette.fg_muted)
                    .child("安全规则：15 ≤ PL1 ≤ PL2 ≤ PL4 ≤ 100W（PL1/PL2 上限 90W）"),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        Button::new("pl-discard")
                            .secondary()
                            .small()
                            .label("放弃修改")
                            .disabled(!store.draft_pl_dirty)
                            .on_click(move |_, _, cx| discard_cb(PerfAction::DiscardPl, cx)),
                    )
                    .child(
                        Button::new("pl-apply")
                            .primary()
                            .small()
                            .label("应用到自定义模式")
                            .loading(busy)
                            .disabled(!can_write || busy || pl_check.is_err())
                            .on_click(move |_, _, cx| apply_cb(PerfAction::ApplyCustomPl, cx)),
                    ),
            ),
    );

    div()
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(mode_master_card)
        .child(panel)
        .into_any_element()
}

fn render_profiles_tab<F>(store: &AppStore, palette: &Palette, on_action: F) -> AnyElement
where
    F: Fn(PerfAction, &mut App) + Clone + 'static,
{
    let can_write = store.can_write();
    let save_cb = on_action.clone();

    let header = div()
        .flex()
        .items_center()
        .justify_between()
        .p(px(16.))
        .rounded(px(14.))
        .bg(palette.card)
        .border_1()
        .border_color(palette.border)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(px(14.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(palette.fg)
                        .child("多套自定义场景方案"),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(palette.fg_muted)
                        .child("一键联动切换性能模式、功耗墙、16 档风扇曲线与屏幕刷新率"),
                ),
        )
        .child(
            Button::new("prof-save-current")
                .primary()
                .small()
                .icon(IconName::Sparkles)
                .label("将当前配置存为新方案")
                .on_click(move |_, _, cx| save_cb(PerfAction::SaveCurrentAsProfile, cx)),
        );

    let mut list = div().flex().flex_col().gap(px(10.));
    for (idx, prof) in store.profiles.iter().enumerate() {
        let id_apply = prof.id.clone();
        let id_del = prof.id.clone();
        let apply_cb = on_action.clone();
        let del_cb = on_action.clone();
        let builtin = prof.is_builtin();

        let mut tags = div().flex().items_center().gap(px(6.)).flex_wrap();
        tags = tags.child(protocol_badge(
            match prof.mode {
                PerfMode::Office => "办公",
                PerfMode::Gaming => "均衡",
                PerfMode::Turbo => "狂暴",
                PerfMode::Custom => "自定义",
            },
            BadgeTone::Accent,
            palette,
        ));
        if let Some(pl) = prof.power_limits {
            tags = tags.child(
                div()
                    .px(px(7.))
                    .py(px(2.))
                    .rounded(px(999.))
                    .bg(palette.card_hover)
                    .text_size(px(11.))
                    .font_family(MONO_FONT_FAMILY)
                    .text_color(palette.fg_muted)
                    .child(format!("{}/{}/{}W", pl.pl1, pl.pl2, pl.pl4)),
            );
        }
        if let Some(hz) = prof.refresh_hz {
            tags = tags.child(
                div()
                    .px(px(7.))
                    .py(px(2.))
                    .rounded(px(999.))
                    .bg(palette.card_hover)
                    .text_size(px(11.))
                    .font_family(MONO_FONT_FAMILY)
                    .text_color(palette.fg_muted)
                    .child(format!("{hz} Hz")),
            );
        }
        if prof.apply_fan_curve {
            tags = tags.child(protocol_badge("含风扇曲线", BadgeTone::Success, palette));
        }

        let mut btns = div().flex().items_center().gap(px(8.));
        if !builtin {
            btns = btns.child(
                Button::new(("prof-del", idx))
                    .ghost()
                    .small()
                    .label("删除")
                    .on_click(move |_, _, cx| del_cb(PerfAction::DeleteProfile(id_del.clone()), cx)),
            );
        }
        btns = btns.child(
            Button::new(("prof-apply", idx))
                .primary()
                .small()
                .label("一键应用")
                .disabled(!can_write)
                .on_click(move |_, _, cx| {
                    apply_cb(PerfAction::ApplyProfile(id_apply.clone()), cx)
                }),
        );

        list = list.child(
            div()
                .p(px(16.))
                .rounded(px(14.))
                .bg(palette.card)
                .border_1()
                .border_color(palette.border)
                .flex()
                .items_center()
                .justify_between()
                .gap(px(16.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .min_w_0()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .child(
                                    div()
                                        .text_size(px(14.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(palette.fg)
                                        .child(prof.name.clone()),
                                )
                                .children(if builtin {
                                    Some(protocol_badge("预设", BadgeTone::Neutral, palette))
                                } else {
                                    Some(protocol_badge("自定义", BadgeTone::Warning, palette))
                                }),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(palette.fg_muted)
                                .child(prof.description.clone()),
                        )
                        .child(tags),
                )
                .child(btns),
        );
    }

    div()
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(header)
        .child(list)
        .into_any_element()
}
