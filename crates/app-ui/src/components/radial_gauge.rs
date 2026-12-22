//! 方案 A（`IceBlade`）专属：矢量 240° 跑车弧形仪表盘组件。

use gpui::{
    AnyElement, Bounds, FontWeight, Hsla, IntoElement, ParentElement, PathBuilder, Pixels, Styled,
    canvas, div, point, px, size,
};

use crate::theme::MONO_FONT_FAMILY;

#[allow(clippy::too_many_arguments)]
pub fn radial_gauge(
    ratio: f32,
    primary: Hsla,
    secondary: Hsla,
    track: Hsla,
    center_value: String,
    center_unit: &'static str,
    size_px: f32,
    fg: Hsla,
    fg_muted: Hsla,
) -> AnyElement {
    let r_clamped = ratio.clamp(0.0, 1.0);
    let draw = canvas(
        move |_bounds, _window, _cx| (),
        move |bounds: Bounds<Pixels>, _, window, _cx| {
            let x0: f32 = bounds.origin.x.into();
            let y0: f32 = bounds.origin.y.into();
            let w: f32 = bounds.size.width.into();
            let h: f32 = bounds.size.height.into();
            let cx = x0 + w * 0.5;
            let cy = y0 + h * 0.52;
            let radius = (w.min(h) * 0.5 - 9.0).max(16.0);

            // 150° -> 390°（240° 开口向下跑车弧）
            let start_deg = 150.0f32;
            let sweep_deg = 240.0f32;
            let segments = 32usize;

            // 1. 底层 24 条精细刻度线
            let mut ticks = PathBuilder::stroke(px(1.2));
            for i in 0..=24 {
                let t = i as f32 / 24.0;
                let ang = (start_deg + sweep_deg * t).to_radians();
                let major = i % 6 == 0;
                let r_in = radius - if major { 10.5 } else { 7.5 };
                let r_out = radius - 4.8;
                ticks.move_to(point(px(cx + r_in * ang.cos()), px(cy + r_in * ang.sin())));
                ticks.line_to(point(px(cx + r_out * ang.cos()), px(cy + r_out * ang.sin())));
            }
            if let Ok(path) = ticks.build() {
                window.paint_path(path, fg_muted.opacity(0.28));
            }

            // 2. 暗色弧形槽轨
            let mut bg_arc = PathBuilder::stroke(px(6.5));
            for i in 0..=segments {
                let ang = (start_deg + sweep_deg * (i as f32 / segments as f32)).to_radians();
                let pt = point(px(cx + radius * ang.cos()), px(cy + radius * ang.sin()));
                if i == 0 {
                    bg_arc.move_to(pt);
                } else {
                    bg_arc.line_to(pt);
                }
            }
            if let Ok(path) = bg_arc.build() {
                window.paint_path(path, track);
            }

            // 3. 前景渐变发光弧（分微段插值）
            let active_segs = ((r_clamped * segments as f32).round() as usize).max(0);
            if active_segs > 0 {
                // 先画外层霓虹光晕
                let mut glow_arc = PathBuilder::stroke(px(13.0));
                for i in 0..=active_segs {
                    let ang = (start_deg + sweep_deg * (i as f32 / segments as f32)).to_radians();
                    let pt = point(px(cx + radius * ang.cos()), px(cy + radius * ang.sin()));
                    if i == 0 {
                        glow_arc.move_to(pt);
                    } else {
                        glow_arc.line_to(pt);
                    }
                }
                if let Ok(path) = glow_arc.build() {
                    window.paint_path(path, primary.opacity(0.18));
                }

                // 再画锐利主渐变弧段
                for i in 0..active_segs {
                    let t0 = i as f32 / segments as f32;
                    let t1 = (i + 1) as f32 / segments as f32;
                    let a0 = (start_deg + sweep_deg * t0).to_radians();
                    let a1 = (start_deg + sweep_deg * t1).to_radians();
                    let blend = lerp_hsla(primary, secondary, (i as f32 / active_segs.max(1) as f32).clamp(0.0, 1.0));
                    let mut seg = PathBuilder::stroke(px(6.5));
                    seg.move_to(point(px(cx + radius * a0.cos()), px(cy + radius * a0.sin())));
                    seg.line_to(point(px(cx + radius * a1.cos()), px(cy + radius * a1.sin())));
                    if let Ok(path) = seg.build() {
                        window.paint_path(path, blend);
                    }
                }

                // 4. 末端发光高光圆点
                let end_ang = (start_deg + sweep_deg * r_clamped).to_radians();
                let ex = cx + radius * end_ang.cos();
                let ey = cy + radius * end_ang.sin();
                window.paint_quad(gpui::quad(
                    Bounds::new(point(px(ex - 6.0), px(ey - 6.0)), size(px(12.0), px(12.0))),
                    px(6.0),
                    secondary.opacity(0.32),
                    px(0.),
                    secondary,
                    gpui::BorderStyle::Solid,
                ));
                window.paint_quad(gpui::quad(
                    Bounds::new(point(px(ex - 3.2), px(ey - 3.2)), size(px(6.4), px(6.4))),
                    px(3.2),
                    gpui::rgb(0xFFFFFF),
                    px(0.),
                    secondary,
                    gpui::BorderStyle::Solid,
                ));
            }
        },
    )
    .size_full();

    div()
        .relative()
        .w(px(size_px))
        .h(px(size_px))
        .flex_shrink_0()
        .child(draw)
        .child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .bottom_0()
                .pt(px(size_px * 0.06))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .font_family(MONO_FONT_FAMILY)
                        .text_size(px(if center_value.chars().count() >= 4 {
                            18.0
                        } else {
                            22.0
                        }))
                        .line_height(px(24.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(fg)
                        .child(center_value),
                )
                .child(
                    div()
                        .text_size(px(10.5))
                        .text_color(fg_muted)
                        .child(center_unit),
                ),
        )
        .into_any_element()
}

fn lerp_hsla(a: Hsla, b: Hsla, t: f32) -> Hsla {
    Hsla {
        h: a.h + (b.h - a.h) * t,
        s: a.s + (b.s - a.s) * t,
        l: a.l + (b.l - a.l) * t,
        a: a.a + (b.a - a.a) * t,
    }
}
