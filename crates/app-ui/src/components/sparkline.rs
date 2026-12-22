//! GPUI `canvas` / `PathBuilder` 60 点轻量折线图（零第三方图表重依赖）。

use std::collections::VecDeque;

use gpui::{Bounds, Hsla, IntoElement, PathBuilder, Pixels, Styled, canvas, point, px};

pub fn sparkline(
    data: &VecDeque<f32>,
    color: Hsla,
    min_override: Option<f32>,
    max_override: Option<f32>,
    height_px: f32,
) -> impl IntoElement {
    let points: Vec<f32> = data.iter().copied().collect();
    canvas(
        move |_bounds, _window, _cx| (),
        move |bounds: Bounds<Pixels>, _state, window, _cx| {
            let w: f32 = bounds.size.width.into();
            let h: f32 = bounds.size.height.into();
            if w <= 2.0 || h <= 2.0 || points.len() < 2 {
                return;
            }
            let pad = 2.0f32;
            let mut min_v = min_override.unwrap_or_else(|| {
                points
                    .iter()
                    .copied()
                    .fold(f32::INFINITY, f32::min)
            });
            let mut max_v = max_override.unwrap_or_else(|| {
                points
                    .iter()
                    .copied()
                    .fold(f32::NEG_INFINITY, f32::max)
            });
            if !min_v.is_finite() || !max_v.is_finite() {
                return;
            }
            if (max_v - min_v).abs() < 1e-3 {
                min_v -= 1.0;
                max_v += 1.0;
            }
            let range = max_v - min_v;
            let x0: f32 = bounds.origin.x.into();
            let y0: f32 = bounds.origin.y.into();
            let step_x = (w - pad * 2.0) / (points.len().saturating_sub(1).max(1) as f32);

            let mut stroke = PathBuilder::stroke(px(1.75));
            let mut fill = PathBuilder::fill();

            for (i, v) in points.iter().enumerate() {
                let t = ((v - min_v) / range).clamp(0.0, 1.0);
                let x = x0 + pad + step_x * (i as f32);
                let y = y0 + pad + (1.0 - t) * (h - pad * 2.0);
                if i == 0 {
                    stroke.move_to(point(px(x), px(y)));
                    fill.move_to(point(px(x), px(y0 + h)));
                    fill.line_to(point(px(x), px(y)));
                } else {
                    stroke.line_to(point(px(x), px(y)));
                    fill.line_to(point(px(x), px(y)));
                }
            }
            let last_x = x0 + pad + step_x * ((points.len() - 1) as f32);
            fill.line_to(point(px(last_x), px(y0 + h)));
            fill.close();

            if let Ok(path) = fill.build() {
                window.paint_path(path, color.opacity(0.12));
            }
            if let Ok(path) = stroke.build() {
                window.paint_path(path, color);
            }
        },
    )
    .w_full()
    .h(px(height_px))
}
