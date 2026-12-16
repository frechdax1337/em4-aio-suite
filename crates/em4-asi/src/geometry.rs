//! The numbers behind the patch: camera aspect, focal correction and the
//! centred 1024x768 UI canvas. Pure functions so the maths is unit-tested
//! independently of any machine code.

/// The engine's menu/HUD coordinate space.
pub const UI_WIDTH: f64 = 1024.0;
pub const UI_HEIGHT: f64 = 768.0;
/// Aspect ratio the unmodified game renders with (hard-coded in the camera
/// call as `0x3FAAAAAB`).
pub const ORIGINAL_ASPECT: f32 = 4.0 / 3.0;

/// Camera aspect ratio for a resolution.
pub fn aspect(width: u32, height: u32) -> f32 {
    (f64::from(width) / f64::from(height)) as f32
}

/// Multiplier turning a 4:3-calibrated focal parameter into one that keeps the
/// *vertical* field of view on a wider screen. The engine's `r_fov` is a focal
/// length measured against the horizontal extent, so a wider picture needs a
/// proportionally smaller value.
pub fn focal_factor(width: u32, height: u32) -> f64 {
    (4.0 / 3.0) / (f64::from(width) / f64::from(height))
}

/// Focal value for an explicit `BaseFOV` (a 4:3 baseline, not an angle).
pub fn focal_from_base(base_fov: u32, width: u32, height: u32) -> f32 {
    (f64::from(base_fov) * focal_factor(width, height)) as f32
}

/// Geometry of the UI when it keeps its 1024x768 proportions and is centred.
///
/// The engine converts GUI coordinates with `screen = ui * res / canvas`.
/// Choosing `scale = min(w/1024, h/768)` and a canvas of `w/scale x h/scale`
/// makes one UI unit the same physical size in both axes; the surplus on the
/// longer axis is split evenly into the root element's offset.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiCanvas {
    pub width: f32,
    pub height: f32,
    pub recip_width: f32,
    pub recip_height: f32,
    pub offset_x: f32,
    pub offset_y: f32,
}

impl UiCanvas {
    pub fn centered(width: u32, height: u32) -> Self {
        let scale = (f64::from(width) / UI_WIDTH).min(f64::from(height) / UI_HEIGHT);
        let cw = f64::from(width) / scale;
        let ch = f64::from(height) / scale;
        Self {
            width: cw as f32,
            height: ch as f32,
            recip_width: (1.0 / cw) as f32,
            recip_height: (1.0 / ch) as f32,
            offset_x: ((cw - UI_WIDTH) / 2.0) as f32,
            offset_y: ((ch - UI_HEIGHT) / 2.0) as f32,
        }
    }

    /// Screen-space rectangle (left, top, right, bottom) of the 1024x768 UI.
    /// Used by tests to prove the UI is centred and undistorted.
    pub fn ui_rect_on_screen(&self, width: u32, height: u32) -> (f64, f64, f64, f64) {
        let sx = f64::from(width) / f64::from(self.width);
        let sy = f64::from(height) / f64::from(self.height);
        let left = f64::from(self.offset_x) * sx;
        let top = f64::from(self.offset_y) * sy;
        (left, top, left + UI_WIDTH * sx, top + UI_HEIGHT * sy)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_three_is_the_identity() {
        let c = UiCanvas::centered(1024, 768);
        assert_eq!(
            (c.width, c.height, c.offset_x, c.offset_y),
            (1024.0, 768.0, 0.0, 0.0)
        );
        assert!((focal_factor(1600, 1200) - 1.0).abs() < 1e-12);
        assert_eq!(aspect(1024, 768), ORIGINAL_ASPECT);
    }

    #[test]
    fn ultrawide_ui_is_pillarboxed_and_centred() {
        let (w, h) = (3440u32, 1440u32);
        let c = UiCanvas::centered(w, h);
        // Height is the limiting axis: scale = 1440/768 = 1.875.
        assert!((f64::from(c.height) - 768.0).abs() < 1e-3);
        assert!((f64::from(c.width) - 3440.0 / 1.875).abs() < 1e-2);
        assert!(c.offset_y.abs() < 1e-3);
        let (l, t, r, b) = c.ui_rect_on_screen(w, h);
        assert!(
            (l - (f64::from(w) - r)).abs() < 0.01,
            "left/right margins equal"
        );
        assert!(t.abs() < 0.01 && (b - 1440.0).abs() < 0.01);
        assert!(((r - l) / (b - t) - 4.0 / 3.0).abs() < 1e-4, "UI keeps 4:3");
    }

    #[test]
    fn tall_screen_is_letterboxed() {
        let (w, h) = (1280u32, 1024u32); // 5:4, narrower than 4:3
        let c = UiCanvas::centered(w, h);
        assert!(c.offset_x.abs() < 1e-3);
        let (l, t, r, b) = c.ui_rect_on_screen(w, h);
        assert!(l.abs() < 0.01 && (r - 1280.0).abs() < 0.01);
        assert!((t - (1024.0 - b)).abs() < 0.01 && t > 0.0);
    }

    #[test]
    fn reciprocals_are_consistent() {
        let c = UiCanvas::centered(2560, 1080);
        assert!((c.width * c.recip_width - 1.0).abs() < 1e-5);
        assert!((c.height * c.recip_height - 1.0).abs() < 1e-5);
    }

    #[test]
    fn focal_correction_preserves_vertical_fov() {
        // focal ~ horizontal extent / (2 tan(hfov/2)); vertical = focal*aspect.
        let (w, h) = (2560u32, 1080u32);
        let corrected = f64::from(focal_from_base(160, w, h));
        let a = f64::from(aspect(w, h));
        let original = 160.0 * (4.0 / 3.0);
        assert!((corrected * a - original).abs() < 1e-3);
    }
}
