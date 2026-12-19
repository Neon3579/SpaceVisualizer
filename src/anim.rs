use egui::{Pos2, Rect};

#[inline]
pub fn clamp01(t: f32) -> f32 {
    t.clamp(0.0, 1.0)
}

#[inline]
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline]
pub fn ease_out_cubic(t: f32) -> f32 {
    let u = 1.0 - clamp01(t);
    1.0 - u * u * u
}

#[inline]
pub fn ease_out_quint(t: f32) -> f32 {
    let u = 1.0 - clamp01(t);
    1.0 - u * u * u * u * u
}

#[inline]
pub fn ease_out_expo(t: f32) -> f32 {
    let t = clamp01(t);
    if t >= 1.0 {
        1.0
    } else {
        1.0 - 2.0_f32.powf(-10.0 * t)
    }
}

/// Frame-rate independent exponential smoothing factor: returns fraction to move toward target.
#[inline]
pub fn exp_factor(speed: f32, dt: f32) -> f32 {
    let dt = dt.clamp(0.0, 0.1);
    1.0 - (-speed * dt).exp()
}

#[inline]
pub fn smooth_f32(current: f32, target: f32, speed: f32, dt: f32) -> (f32, bool) {
    if (target - current).abs() < 0.001 {
        (target, false)
    } else {
        let next = lerp(current, target, exp_factor(speed, dt));
        let active = (target - next).abs() >= 0.001;
        (if active { next } else { target }, active)
    }
}

#[inline]
pub fn lerp_pos(a: Pos2, b: Pos2, t: f32) -> Pos2 {
    Pos2::new(lerp(a.x, b.x, t), lerp(a.y, b.y, t))
}

#[inline]
pub fn lerp_rect(a: Rect, b: Rect, t: f32) -> Rect {
    Rect::from_min_max(lerp_pos(a.min, b.min, t), lerp_pos(a.max, b.max, t))
}

#[inline]
pub fn smooth_rect(current: Rect, target: Rect, speed: f32, dt: f32) -> (Rect, bool) {
    let d = (current.min.x - target.min.x).abs()
        + (current.min.y - target.min.y).abs()
        + (current.max.x - target.max.x).abs()
        + (current.max.y - target.max.y).abs();
    if d < 0.45 {
        (target, false)
    } else {
        let f = exp_factor(speed, dt);
        let next = lerp_rect(current, target, f);
        (next, true)
    }
}

/// Remaps a rectangle `child` positioned within `dst_bounds` as if `dst_bounds` were `src_bounds`.
/// Used for silky spatial zoom-in/zoom-out treemap morphing!
#[inline]
pub fn remap_rect(child: Rect, dst_bounds: Rect, src_bounds: Rect) -> Rect {
    let dw = dst_bounds.width().max(1.0);
    let dh = dst_bounds.height().max(1.0);
    let u0 = (child.min.x - dst_bounds.min.x) / dw;
    let v0 = (child.min.y - dst_bounds.min.y) / dh;
    let u1 = (child.max.x - dst_bounds.min.x) / dw;
    let v1 = (child.max.y - dst_bounds.min.y) / dh;
    Rect::from_min_max(
        Pos2::new(
            src_bounds.min.x + u0 * src_bounds.width(),
            src_bounds.min.y + v0 * src_bounds.height(),
        ),
        Pos2::new(
            src_bounds.min.x + u1 * src_bounds.width(),
            src_bounds.min.y + v1 * src_bounds.height(),
        ),
    )
}

/// Scales a rectangle around its center by `scale`.
#[inline]
pub fn scale_rect_around_center(rect: Rect, scale: f32) -> Rect {
    let c = rect.center();
    let half = rect.size() * (0.5 * scale);
    Rect::from_center_size(c, half * 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_easing_endpoints() {
        assert_eq!(ease_out_cubic(0.0), 0.0);
        assert_eq!(ease_out_cubic(1.0), 1.0);
        assert_eq!(ease_out_quint(0.0), 0.0);
        assert_eq!(ease_out_quint(1.0), 1.0);
        assert_eq!(ease_out_expo(0.0), 0.0);
        assert_eq!(ease_out_expo(1.0), 1.0);
        assert!(ease_out_cubic(0.5) > 0.8);
    }

    #[test]
    fn test_remap_rect_identity() {
        let bounds = Rect::from_min_max(Pos2::new(10.0, 20.0), Pos2::new(510.0, 320.0));
        let child = Rect::from_min_max(Pos2::new(60.0, 70.0), Pos2::new(260.0, 170.0));
        let mapped = remap_rect(child, bounds, bounds);
        assert!((mapped.min.x - child.min.x).abs() < 0.01);
        assert!((mapped.max.y - child.max.y).abs() < 0.01);
    }
}
