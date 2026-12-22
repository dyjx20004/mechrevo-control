//! 性能与功耗视图：4 档模式卡片 + Custom PL1/PL2/PL4 滑块与数字微调联动。

use gpui::{
    AnyElement, App, Entity, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Styled, div, px,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::slider::{Slider, SliderState};
use gpui_component::{Disableable as _, Icon, Sizable as _};
use gpui_kit_assets::IconName;
use hw_core::registers::{PerfMode, PowerLimits, PresetMode, default_power_limits};
use hw_core::validate_power_limits;

use crate::components::{BadgeTone, protocol_badge};
use crate::state::AppStore;
use crate::theme::{MONO_FONT_FAMILY, Palette};

pub enum PerfAction {
    SelectMode(PerfMode),
    AdjustPl { which: u8, delta: i16 },
    ApplyCustomPl,
    DiscardPl,
}

pub fn render_performance<F>(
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

    let modes = [
        (
            PerfMode::Office,
            "安静 Office",
            "0xA0",
            "低噪办公与长续航",
            default_power_limits(PresetMode::Office),
            IconName::Leaf,
            palette.success,
        ),
        (
            PerfMode::Gaming,
            "均衡 Gaming",
            "0x00",
            "日常游戏与性能平衡",
            default_power_limits(PresetMode::Gaming),
            IconName::Activity,
            palette.accent,
        ),
        (
            PerfMode::Turbo,
            "狂暴 Turbo",
            "0x10",
            "高负载性能释放",
            default_power_limits(PresetMode::Turbo),
            IconName::Zap,
            palette.warning,
        ),
        (
            PerfMode::Custom,
            "自定义 Custom",
            "0x0726 Bit7",
            "按下方滑块下发功耗墙",
            store
                .draft_pl
                .unwrap_or(PowerLimits { pl1: 65, pl2: 65, pl4: 100 }),
            IconName::Settings2,
            palette.violet,
        ),
    ];

    let mut cards_row = div().flex().gap(px(12.)).w_full();
    for (mode, title, code, desc, ref_pl, icon, accent) in modes {
        let is_active = active_mode == Some(mode);
        let cb = on_action.clone();
        let card = div()
            .id(("perf-card", mode as usize))
            .flex_1()
            .min_w_0()
            .p(px(16.))
            .rounded(px(12.))
            .bg(if is_active { palette.accent_soft } else { palette.card })
            .border_1()
            .border_color(if is_active {
                palette.accent_border
            } else {
                palette.border
            })
            .flex()
            .flex_col()
            .gap(px(10.))
            .when_enabled(can_write && !busy, |d| {
                d.cursor_pointer().on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    cb(PerfAction::SelectMode(mode), cx);
                })
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .size(px(32.))
                            .rounded(px(8.))
                            .bg(accent.opacity(0.14))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(Icon::new(icon).size(px(16.)).text_color(accent)),
                    )
                    .children(if is_active {
                        Some(protocol_badge("当前", BadgeTone::Accent, palette))
                    } else {
                        None
                    }),
            )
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
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(palette.fg_muted)
                            .child(desc),
                    ),
            )
            .child(
                div()
                    .pt(px(4.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_size(px(11.))
                    .font_family(MONO_FONT_FAMILY)
                    .text_color(palette.fg_subtle)
                    .child(format!("{}/{}/{}W", ref_pl.pl1, ref_pl.pl2, ref_pl.pl4))
                    .child(code),
            );
        cards_row = cards_row.child(card);
    }

    // Custom 功耗墙编辑面板
    let draft = store
        .draft_pl
        .unwrap_or(PowerLimits { pl1: 65, pl2: 65, pl4: 100 });
    let pl_check = validate_power_limits(draft.pl1, draft.pl2, draft.pl4);

    let slider_row = |which: u8,
                      label: &'static str,
                      addr: &'static str,
                      val: u8,
                      max_w: u8,
                      state: &Entity<SliderState>| {
        let dec_cb = on_action.clone();
        let inc_cb = on_action.clone();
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
                                    .text_size(px(11.))
                                    .font_family(MONO_FONT_FAMILY)
                                    .text_color(palette.fg_subtle)
                                    .child(format!("{addr} · 15–{max_w}W")),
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
                                    .disabled(!can_write || val <= 15)
                                    .on_click(move |_, _, cx| {
                                        dec_cb(PerfAction::AdjustPl { which, delta: -1 }, cx)
                                    }),
                            )
                            .child(
                                div()
                                    .w(px(58.))
                                    .flex()
                                    .justify_center()
                                    .font_family(MONO_FONT_FAMILY)
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(palette.fg)
                                    .child(format!("{val} W")),
                            )
                            .child(
                                Button::new(("pl-inc", which as usize))
                                    .xsmall()
                                    .secondary()
                                    .label("+1")
                                    .disabled(!can_write || val >= max_w)
                                    .on_click(move |_, _, cx| {
                                        inc_cb(PerfAction::AdjustPl { which, delta: 1 }, cx)
                                    }),
                            ),
                    ),
            )
            .child(Slider::new(state).horizontal().disabled(!can_write))
    };

    let apply_cb = on_action.clone();
    let discard_cb = on_action.clone();

    let mut panel = div()
        .w_full()
        .p(px(20.))
        .rounded(px(12.))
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
                        .gap(px(8.))
                        .child(
                            div()
                                .text_size(px(15.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(palette.fg)
                                .child("自定义功耗墙 (Custom PL1 / PL2 / PL4)"),
                        )
                        .children(if store.draft_pl_dirty {
                            Some(protocol_badge("有未保存草稿", BadgeTone::Warning, palette))
                        } else {
                            None
                        }),
                )
                .child(
                    div()
                        .text_size(px(11.5))
                        .font_family(MONO_FONT_FAMILY)
                        .text_color(palette.fg_subtle)
                        .child("顺序: 0x0751 → 0x0726 → 0x0783/0x0784/0x0785"),
                ),
        )
        .child(slider_row(1, "PL1 长时功耗上限 (SPL)", "0x0783", draft.pl1, 90, pl1_slider))
        .child(slider_row(2, "PL2 短时加速上限 (SPPT)", "0x0784", draft.pl2, 90, pl2_slider))
        .child(slider_row(4, "PL4 瞬时峰值上限 (FPPT)", "0x0785", draft.pl4, 100, pl4_slider));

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
            .pt(px(4.))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(palette.fg_muted)
                    .child("硬护栏: 15 <= PL1 <= PL2 <= PL4 <= 100，且 PL1/PL2 <= 90（禁用旧寄存器 0x07AB）"),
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
                            .label("应用 Custom 功耗墙")
                            .loading(busy)
                            .disabled(!can_write || busy || pl_check.is_err())
                            .on_click(move |_, _, cx| apply_cb(PerfAction::ApplyCustomPl, cx)),
                    ),
            ),
    );

    div()
        .flex()
        .flex_col()
        .gap(px(16.))
        .child(cards_row)
        .child(panel)
        .into_any_element()
}

trait WhenEnabled: Sized {
    fn when_enabled(self, cond: bool, f: impl FnOnce(Self) -> Self) -> Self {
        if cond { f(self) } else { self }
    }
}

impl<T> WhenEnabled for T {}
