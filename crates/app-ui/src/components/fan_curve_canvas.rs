//! 16 档交互式风扇曲线画布（严格注意屏幕坐标 Y 轴向下：`y_top = duty_to_y(75)` 至 `duty_to_y(0)`）。

use gpui::{
    Bounds, FontWeight, Hsla, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ParentElement, PathBuilder, Pixels, Point, SharedString,
    Styled, canvas, div, fill, point, px, size,
};
use hw_core::registers::{FAN_HIGH_TEMP_C, FAN_HIGH_TEMP_MIN_DUTY, FAN_UNUSED_TEMP, FanCurve};

use crate::theme::Palette;

pub const TEMP_MIN_C: f32 = 20.0;
pub const TEMP_MAX_C: f32 = 105.0;
pub const DUTY_MIN: f32 = 0.0;
pub const DUTY_MAX: f32 = 100.0;

pub const PAD_LEFT: f32 = 42.0;
pub const PAD_RIGHT: f32 = 18.0;
pub const PAD_TOP: f32 = 18.0;
pub const PAD_BOTTOM: f32 = 28.0;

/// 曲线绘图区域与屏幕像素坐标线性映射（Y 轴向下：0% 在底部，100% 在顶部）。
#[derive(Debug, Clone, Copy)]
pub struct CurveCoords {
    pub plot_x: f32,
    pub plot_y: f32,
    pub plot_w: f32,
    pub plot_h: f32,
}

impl CurveCoords {
    pub fn from_bounds(origin_x: f32, origin_y: f32, width: f32, height: f32) -> Self {
        Self {
            plot_x: origin_x + PAD_LEFT,
            plot_y: origin_y + PAD_TOP,
            plot_w: (width - PAD_LEFT - PAD_RIGHT).max(40.0),
            plot_h: (height - PAD_TOP - PAD_BOTTOM).max(40.0),
        }
    }

    pub fn temp_to_x(&self, temp_c: f32) -> f32 {
        let t = ((temp_c - TEMP_MIN_C) / (TEMP_MAX_C - TEMP_MIN_C)).clamp(0.0, 1.0);
        self.plot_x + t * self.plot_w
    }

    pub fn duty_to_y(&self, duty: f32) -> f32 {
        let t = ((duty - DUTY_MIN) / (DUTY_MAX - DUTY_MIN)).clamp(0.0, 1.0);
        self.plot_y + (1.0 - t) * self.plot_h
    }

    pub fn x_to_temp(&self, x: f32) -> f32 {
        let t = ((x - self.plot_x) / self.plot_w).clamp(0.0, 1.0);
        TEMP_MIN_C + t * (TEMP_MAX_C - TEMP_MIN_C)
    }

    pub fn y_to_duty(&self, y: f32) -> f32 {
        let t = (1.0 - (y - self.plot_y) / self.plot_h).clamp(0.0, 1.0);
        DUTY_MIN + t * (DUTY_MAX - DUTY_MIN)
    }

    /// 红色高温禁区矩形（`>= 85°C && < 75%`）：`y_top = duty_to_y(75)` 至 `duty_to_y(0)`。
    pub fn danger_zone_rect(&self) -> (f32, f32, f32, f32) {
        let x_left = self.temp_to_x(f32::from(FAN_HIGH_TEMP_C));
        let x_right = self.temp_to_x(TEMP_MAX_C);
        let y_top = self.duty_to_y(f32::from(FAN_HIGH_TEMP_MIN_DUTY));
        let y_bottom = self.duty_to_y(0.0);
        (x_left, y_top, (x_right - x_left).max(0.0), (y_bottom - y_top).max(0.0))
    }
}

/// 返回有效档位索引列表（跳过 `up_t == 255` 的未用尾部槽位）。
pub fn active_indices(curve: &FanCurve) -> Vec<usize> {
    let end = curve
        .iter()
        .position(|p| p.up_t == FAN_UNUSED_TEMP)
        .unwrap_or(curve.len());
    (0..end).collect()
}

/// 命中测试：返回距离光标 `<= radius_px` 的最近有效控制点索引。
pub fn hit_test_point(
    curve: &FanCurve,
    coords: CurveCoords,
    cursor_x: f32,
    cursor_y: f32,
    radius_px: f32,
) -> Option<usize> {
    let mut best: Option<(usize, f32)> = None;
    for i in active_indices(curve) {
        let px_x = coords.temp_to_x(f32::from(curve[i].up_t).max(TEMP_MIN_C));
        let px_y = coords.duty_to_y(f32::from(curve[i].duty));
        let dist = ((cursor_x - px_x).powi(2) + (cursor_y - px_y).powi(2)).sqrt();
        if dist <= radius_px && best.is_none_or(|(_, d)| dist < d) {
            best = Some((i, dist));
        }
    }
    best.map(|(i, _)| i)
}

/// 将拖拽目标坐标吸附整数并施加单调性/迟滞保护约束。
pub fn apply_drag_point(curve: &mut FanCurve, idx: usize, raw_temp: f32, raw_duty: f32) {
    let active = active_indices(curve);
    if !active.contains(&idx) {
        return;
    }
    let last_active = *active.last().unwrap_or(&0);

    // 占空比吸附整数并保持全局单调非递减。
    let prev_duty = if idx > 0 { curve[idx - 1].duty } else { 0 };
    let next_duty = if idx + 1 < active.len() {
        curve[idx + 1].duty
    } else {
        100
    };
    let clamped_duty = raw_duty.round().clamp(f32::from(prev_duty), f32::from(next_duty)) as u8;
    curve[idx].duty = clamped_duty;
    // 若拖高了最后一个有效档，同步抬高未用尾部槽位 duty 以满足单调要求。
    if idx == last_active {
        for slot in curve.iter_mut().skip(last_active + 1) {
            if slot.duty < clamped_duty {
                slot.duty = clamped_duty;
            }
        }
    }

    // 第 0 档 up_t 必须保持为 0（仅允许拖拽占空比）。
    if idx == 0 {
        return;
    }

    let min_t = curve[idx - 1].up_t.max(TEMP_MIN_C as u8);
    let max_t = if idx < last_active {
        curve[idx + 1].up_t.min(TEMP_MAX_C as u8)
    } else {
        TEMP_MAX_C as u8
    };
    let clamped_t = raw_temp.round().clamp(f32::from(min_t), f32::from(max_t)) as u8;
    let delta = clamped_t as i16 - curve[idx].up_t as i16;
    curve[idx].up_t = clamped_t;

    // 保持迟滞 down_t 合法（非末档跟随平移并夹在 [up_t, next_down_t]）。
    if idx < last_active {
        let prev_down = curve[idx - 1].down_t.max(clamped_t);
        let next_down = if idx + 1 < last_active {
            curve[idx + 1].down_t
        } else {
            105
        };
        let target_down = (curve[idx].down_t as i16 + delta)
            .clamp(i16::from(prev_down), i16::from(next_down.max(prev_down))) as u8;
        curve[idx].down_t = target_down;
    }
}

pub struct FanCurveCanvasProps {
    pub curve: FanCurve,
    pub ref_curve: FanCurve,
    pub live_temp_c: Option<f32>,
    pub accent_color: Hsla,
    pub selected_slot: Option<usize>,
    pub editable: bool,
    pub palette: Palette,
}

pub fn render_fan_curve_canvas(
    props: FanCurveCanvasProps,
    on_mouse_down: impl Fn(Point<Pixels>, Bounds<Pixels>, &mut gpui::Window, &mut gpui::App) + 'static,
    on_mouse_move: impl Fn(Point<Pixels>, Bounds<Pixels>, &mut gpui::Window, &mut gpui::App) + 'static,
    on_mouse_up: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    let palette = props.palette;
    let last_bounds = std::rc::Rc::new(std::cell::Cell::new(Bounds::default()));
    let down_bounds = last_bounds.clone();
    let move_bounds = last_bounds.clone();

    let curve_for_paint = props.curve;
    let ref_for_paint = props.ref_curve;
    let live_temp = props.live_temp_c;
    let accent = props.accent_color;
    let selected = props.selected_slot;
    let editable = props.editable;

    let mut container = div()
        .id("fan-curve-canvas-box")
        .relative()
        .w_full()
        .h(px(300.))
        .rounded(px(10.))
        .bg(palette.surface)
        .border_1()
        .border_color(palette.border)
        .overflow_hidden()
        .on_mouse_down(MouseButton::Left, move |ev: &MouseDownEvent, window, cx| {
            on_mouse_down(ev.position, down_bounds.get(), window, cx);
        })
        .on_mouse_move(move |ev: &MouseMoveEvent, window, cx| {
            on_mouse_move(ev.position, move_bounds.get(), window, cx);
        })
        .on_mouse_up(MouseButton::Left, move |_ev: &MouseUpEvent, window, cx| {
            on_mouse_up(window, cx);
        });

    container = container.child(
        canvas(
            move |bounds, _window, _cx| {
                last_bounds.set(bounds);
                bounds
            },
            move |bounds: Bounds<Pixels>, _, window, _cx| {
                let x0: f32 = bounds.origin.x.into();
                let y0: f32 = bounds.origin.y.into();
                let w: f32 = bounds.size.width.into();
                let h: f32 = bounds.size.height.into();
                let c = CurveCoords::from_bounds(x0, y0, w, h);

                // 1. 高温红色禁区（>=85°C && <75%，屏幕坐标 Y 轴向下）
                let (dz_x, dz_y, dz_w, dz_h) = c.danger_zone_rect();
                if dz_w > 0.0 && dz_h > 0.0 {
                    window.paint_quad(fill(
                        Bounds::new(point(px(dz_x), px(dz_y)), size(px(dz_w), px(dz_h))),
                        palette.danger_zone_fill,
                    ));
                    let mut dz_border = PathBuilder::stroke(px(1.)).dash_array(&[px(4.), px(3.)]);
                    dz_border.move_to(point(px(dz_x), px(dz_y)));
                    dz_border.line_to(point(px(dz_x + dz_w), px(dz_y)));
                    dz_border.line_to(point(px(dz_x + dz_w), px(dz_y + dz_h)));
                    dz_border.line_to(point(px(dz_x), px(dz_y + dz_h)));
                    dz_border.close();
                    if let Ok(path) = dz_border.build() {
                        window.paint_path(path, palette.danger.opacity(0.68));
                    }
                }

                // 2. 网格线（10°C / 20%）
                let mut grid = PathBuilder::stroke(px(1.)).dash_array(&[px(3.), px(3.)]);
                for duty in (0..=100).step_by(20) {
                    let y = c.duty_to_y(duty as f32);
                    grid.move_to(point(px(c.plot_x), px(y)));
                    grid.line_to(point(px(c.plot_x + c.plot_w), px(y)));
                }
                for temp in (20..=100).step_by(10) {
                    let x = c.temp_to_x(temp as f32);
                    grid.move_to(point(px(x), px(c.plot_y)));
                    grid.line_to(point(px(x), px(c.plot_y + c.plot_h)));
                }
                if let Ok(path) = grid.build() {
                    window.paint_path(path, palette.border.opacity(0.8));
                }

                // 坐标外边框
                let mut axis = PathBuilder::stroke(px(1.));
                axis.move_to(point(px(c.plot_x), px(c.plot_y)));
                axis.line_to(point(px(c.plot_x), px(c.plot_y + c.plot_h)));
                axis.line_to(point(px(c.plot_x + c.plot_w), px(c.plot_y + c.plot_h)));
                if let Ok(path) = axis.build() {
                    window.paint_path(path, palette.border_strong);
                }

                // 3. 官方参考虚线
                let ref_pts = active_indices(&ref_for_paint);
                if ref_pts.len() >= 2 {
                    let mut ref_line = PathBuilder::stroke(px(1.5)).dash_array(&[px(5.), px(4.)]);
                    for (k, &i) in ref_pts.iter().enumerate() {
                        let tx = c.temp_to_x(f32::from(ref_for_paint[i].up_t).max(TEMP_MIN_C));
                        let ty = c.duty_to_y(f32::from(ref_for_paint[i].duty));
                        if k == 0 {
                            ref_line.move_to(point(px(tx), px(ty)));
                        } else {
                            ref_line.line_to(point(px(tx), px(ty)));
                        }
                    }
                    if let Ok(path) = ref_line.build() {
                        window.paint_path(path, palette.fg_subtle.opacity(0.85));
                    }
                }

                // 4. 当前温度实时竖线
                if let Some(t) = live_temp {
                    let lx = c.temp_to_x(t);
                    let mut guide = PathBuilder::stroke(px(1.5)).dash_array(&[px(3.), px(3.)]);
                    guide.move_to(point(px(lx), px(c.plot_y)));
                    guide.line_to(point(px(lx), px(c.plot_y + c.plot_h)));
                    if let Ok(path) = guide.build() {
                        window.paint_path(path, palette.warning);
                    }
                }

                // 5. 当前编辑曲线折线与填充
                let pts = active_indices(&curve_for_paint);
                if !pts.is_empty() {
                    let mut stroke = PathBuilder::stroke(px(2.5));
                    let mut area = PathBuilder::fill();
                    let first_x = c.temp_to_x(f32::from(curve_for_paint[pts[0]].up_t).max(TEMP_MIN_C));
                    let last_i = *pts.last().unwrap();
                    let last_x = c.temp_to_x(f32::from(curve_for_paint[last_i].up_t).max(TEMP_MIN_C));

                    for (k, &i) in pts.iter().enumerate() {
                        let tx = c.temp_to_x(f32::from(curve_for_paint[i].up_t).max(TEMP_MIN_C));
                        let ty = c.duty_to_y(f32::from(curve_for_paint[i].duty));
                        if k == 0 {
                            stroke.move_to(point(px(tx), px(ty)));
                            area.move_to(point(px(first_x), px(c.duty_to_y(0.0))));
                            area.line_to(point(px(tx), px(ty)));
                        } else {
                            stroke.line_to(point(px(tx), px(ty)));
                            area.line_to(point(px(tx), px(ty)));
                        }
                    }
                    area.line_to(point(px(last_x), px(c.duty_to_y(0.0))));
                    area.close();

                    if let Ok(path) = area.build() {
                        window.paint_path(path, accent.opacity(0.11));
                    }
                    if let Ok(path) = stroke.build() {
                        window.paint_path(path, accent);
                    }

                    // 6. 控制点圆形手柄（违规红线点标红警示）
                    for &i in &pts {
                        let p = curve_for_paint[i];
                        let cx_pt = c.temp_to_x(f32::from(p.up_t).max(TEMP_MIN_C));
                        let cy_pt = c.duty_to_y(f32::from(p.duty));
                        let danger = (p.up_t >= FAN_HIGH_TEMP_C || i == last_i)
                            && p.duty < FAN_HIGH_TEMP_MIN_DUTY;
                        let is_sel = selected == Some(i);
                        let r = if is_sel { 7.0 } else { 5.0 };
                        let fill_color = if danger {
                            palette.danger
                        } else if editable {
                            accent
                        } else {
                            palette.fg_muted
                        };
                        window.paint_quad(
                            gpui::quad(
                                Bounds::new(point(px(cx_pt - r), px(cy_pt - r)), size(px(r * 2.), px(r * 2.))),
                                px(r),
                                palette.surface,
                                px(if is_sel { 3. } else { 2. }),
                                fill_color,
                                gpui::BorderStyle::Solid,
                            ),
                        );
                    }
                }
            },
        )
        .size_full(),
    );

    // 坐标轴刻度标签与禁区文字说明（DOM 轻量叠加，清晰无失真）
    for duty in (0..=100).step_by(20) {
        let ratio = 1.0 - (duty as f32 / 100.0);
        let top = PAD_TOP + ratio * (300.0 - PAD_TOP - PAD_BOTTOM) - 7.0;
        container = container.child(
            div()
                .absolute()
                .left(px(4.))
                .top(px(top))
                .w(px(32.))
                .flex()
                .justify_end()
                .text_size(px(10.5))
                .font_family(crate::theme::MONO_FONT_FAMILY)
                .text_color(palette.fg_subtle)
                .child(SharedString::from(format!("{duty}%"))),
        );
    }

    container = container.child(
        div()
            .absolute()
            .right(px(24.))
            .bottom(px(36.))
            .text_size(px(10.5))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(palette.danger)
            .child("≥85°C 禁区 (<75%)"),
    );

    container = container.child(
        div()
            .absolute()
            .left(px(PAD_LEFT + 2.0))
            .right(px(PAD_RIGHT))
            .bottom(px(5.))
            .flex()
            .justify_between()
            .text_size(px(10.5))
            .font_family(crate::theme::MONO_FONT_FAMILY)
            .text_color(palette.fg_subtle)
            .child("20°C")
            .child("40°C")
            .child("60°C")
            .child("80°C")
            .child("105°C"),
    );

    container
}

#[cfg(test)]
mod tests {
    use super::*;
    use hw_core::registers::{PresetMode, default_fan_table};

    #[test]
    fn danger_zone_uses_downward_screen_y_coordinates() {
        let c = CurveCoords::from_bounds(0.0, 0.0, 640.0, 300.0);
        let (x, y_top, w, h) = c.danger_zone_rect();

        // 屏幕 Y 轴向下：75% 占空比的 Y 必须严格小于 0% 占空比（位于上方）。
        assert_eq!(y_top, c.duty_to_y(75.0));
        assert!((y_top + h - c.duty_to_y(0.0)).abs() < 1e-3);
        assert!(y_top < c.duty_to_y(0.0));
        assert!(h > 0.0);
        assert!(x > c.temp_to_x(80.0));
        assert!((x - c.temp_to_x(85.0)).abs() < 1e-3);
        assert!(w > 0.0);
    }

    #[test]
    fn coord_mapping_round_trips_linearly() {
        let c = CurveCoords::from_bounds(10.0, 20.0, 600.0, 280.0);
        for t in [20.0, 45.0, 65.0, 85.0, 105.0] {
            let back = c.x_to_temp(c.temp_to_x(t));
            assert!((back - t).abs() < 1e-2, "temp {t} -> {back}");
        }
        for d in [0.0, 25.0, 50.0, 75.0, 100.0] {
            let back = c.y_to_duty(c.duty_to_y(d));
            assert!((back - d).abs() < 1e-2, "duty {d} -> {back}");
        }
    }

    #[test]
    fn drag_respects_monotonicity_and_slot_zero_rule() {
        let mut curve = default_fan_table(PresetMode::Gaming).cpu;
        // 第 0 档 up_t 必须保持为 0。
        apply_drag_point(&mut curve, 0, 50.0, 30.0);
        assert_eq!(curve[0].up_t, 0);

        // 中间档拖动超过邻居时必须被夹紧维持单调。
        let prev_d = curve[2].duty;
        let next_d = curve[4].duty;
        apply_drag_point(&mut curve, 3, 200.0, 100.0);
        assert!(curve[3].duty >= prev_d && curve[3].duty <= next_d);
        assert!(curve[3].up_t <= curve[4].up_t);
        assert!(curve[3].up_t >= curve[2].up_t);
    }
}
