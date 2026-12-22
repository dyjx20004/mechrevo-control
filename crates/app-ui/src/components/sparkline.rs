//! GPUI `canvas` / `PathBuilder` 60 点轻量折线图（支持动态聚焦缩放、参考网格、光晕描边与发光尾点）。

use std::collections::VecDeque;

use gpui::{Bounds, Hsla, IntoElement, PathBuilder, Pixels, Styled, canvas, point, px, size};

#[allow(dead_code)]
pub fn sparkline(
    data: &VecDeque<f32>,
    color: Hsla,
    min_override: Option<f32>,
    max_override: Option<f32>,
    height_px: f32,
) -> impl IntoElement {
    sparkline_styled(
        data,
        color,
        color,
        min_override,
        max_override,
        true,
        height_px,
        color.opacity(0.14),
    )
}

#[allow(clippy::too_many_arguments)]
pub fn sparkline_styled(
    data: &VecDeque<f32>,
    color: Hsla,
    secondary: Hsla,
    min_override: Option<f32>,
    max_override: Option<f32>,
    dynamic_zoom: bool,
    height_px: f32,
    grid_color: Hsla,
) -> impl IntoElement {
    let points: Vec<f32> = data.iter().copied().collect();
    canvas(
        move |_bounds, _window, _cx| (),
        move |bounds: Bounds<Pixels>, _state, window, _cx| {
            let w: f32 = bounds.size.width.into();
            let h: f32 = bounds.size.height.into();
            if w <= 2.0 || h <= 2.0 || points.is_empty() {
                return;
            }
            let pad_x = 4.0f32;
            let pad_y = 4.0f32;
            let x0: f32 = bounds.origin.x.into();
            let y0: f32 = bounds.origin.y.into();

            // 背景 2 条细虚线参考网格
            let mut grid = PathBuilder::stroke(px(1.0)).dash_array(&[px(3.), px(3.)]);
            for frac in [0.33f32, 0.67f32] {
                let gy = y0 + pad_y + frac * (h - pad_y * 2.0);
                grid.move_to(point(px(x0), px(gy)));
                grid.line_to(point(px(x0 + w), px(gy)));
            }
            if let Ok(path) = grid.build() {
                window.paint_path(path, grid_color);
            }

            if points.len() < 2 {
                return;
            }

            let raw_min = points.iter().copied().fold(f32::INFINITY, f32::min);
            let raw_max = points.iter().copied().fold(f32::NEG_INFINITY, f32::max);
            if !raw_min.is_finite() || !raw_max.is_finite() {
                return;
            }

            let (mut min_v, mut max_v) = if dynamic_zoom {
                let span = (raw_max - raw_min).max(10.0);
                let margin = span * 0.2;
                let center = (raw_max + raw_min) * 0.5;
                (center - span * 0.5 - margin, center + span * 0.5 + margin)
            } else {
                (min_override.unwrap_or(raw_min), max_override.unwrap_or(raw_max))
            };
            if (max_v - min_v).abs() < 1e-3 {
                min_v -= 5.0;
                max_v += 5.0;
            }
            let range = max_v - min_v;
            let step_x = (w - pad_x * 2.0) / (points.len().saturating_sub(1).max(1) as f32);

            let mut glow = PathBuilder::stroke(px(4.5));
            let mut stroke = PathBuilder::stroke(px(2.0));
            let mut fill = PathBuilder::fill();
            let mut last_pt = point(px(x0 + pad_x), px(y0 + h * 0.5));

            for (i, v) in points.iter().enumerate() {
                let t = ((v - min_v) / range).clamp(0.0, 1.0);
                let x = x0 + pad_x + step_x * (i as f32);
                let y = y0 + pad_y + (1.0 - t) * (h - pad_y * 2.0);
                last_pt = point(px(x), px(y));
                if i == 0 {
                    glow.move_to(last_pt);
                    stroke.move_to(last_pt);
                    fill.move_to(point(px(x), px(y0 + h)));
                    fill.line_to(last_pt);
                } else {
                    glow.line_to(last_pt);
                    stroke.line_to(last_pt);
                    fill.line_to(last_pt);
                }
            }
            fill.line_to(point(last_pt.x, px(y0 + h)));
            fill.close();

            if let Ok(path) = fill.build() {
                window.paint_path(path, color.opacity(0.14));
            }
            if let Ok(path) = glow.build() {
                window.paint_path(path, secondary.opacity(0.22));
            }
            if let Ok(path) = stroke.build() {
                window.paint_path(path, color);
            }

            // 末端双层发光圆点
            let lx: f32 = last_pt.x.into();
            let ly: f32 = last_pt.y.into();
            window.paint_quad(gpui::quad(
                Bounds::new(point(px(lx - 5.5), px(ly - 5.5)), size(px(11.0), px(11.0))),
                px(5.5),
                secondary.opacity(0.32),
                px(0.),
                secondary,
                gpui::BorderStyle::Solid,
            ));
            window.paint_quad(gpui::quad(
                Bounds::new(point(px(lx - 2.6), px(ly - 2.6)), size(px(5.2), px(5.2))),
                px(2.6),
                gpui::rgb(0xFFFFFF),
                px(0.),
                color,
                gpui::BorderStyle::Solid,
            ));
        },
    )
    .w_full()
    .h(px(height_px))
}
