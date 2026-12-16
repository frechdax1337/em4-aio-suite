//! Decides which numeric value the engine's CVars must hold once the original
//! setter has run. Kept free of any pointer work so the policy (what is forced,
//! how the focal value is corrected) is unit-tested; the runtime hook only
//! feeds it an object address and writes the answer back.

use crate::geometry;

/// Byte offsets of a CVar's numeric representations inside the object. The
/// string representation is left alone so the engine's own config writer
/// still saves what the user originally typed.
pub const CVAR_FLOAT: usize = 0x14;
pub const CVAR_INT: usize = 0x18;
pub const CVAR_BOOL: usize = 0x1C;
/// First dword of a constructed CVar (its vtable). Zero means the static
/// object has not been constructed yet.
pub const CVAR_VTABLE: usize = 0;

/// What the plugin overrides and how.
#[derive(Debug, Clone, PartialEq)]
pub struct Enforcement {
    pub width_obj: u32,
    pub height_obj: u32,
    pub fov_obj: u32,
    pub fullscreen_obj: u32,
    pub res_x: u32,
    pub res_y: u32,
    pub windowed: bool,
    /// 0 = scale whatever focal value the config assigns; >0 = explicit 4:3 baseline.
    pub base_fov: u32,
    /// Engine default for `r_fov`, used when the stored value is unusable.
    pub default_fov: u32,
}

/// The three numeric views the engine keeps of one CVar value.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Numeric {
    pub float: f32,
    pub int: i32,
    pub boolean: bool,
}

impl Numeric {
    pub fn from_float(value: f32) -> Self {
        Self {
            float: value,
            int: value as i32,
            boolean: value != 0.0,
        }
    }
}

impl Enforcement {
    /// Value to force into the CVar at `object` (absolute address), given the
    /// float the original setter just stored in it; `None` for other objects.
    pub fn forced_value(&self, object: u32, stored_float: f32) -> Option<f32> {
        if object == self.width_obj {
            Some(self.res_x as f32)
        } else if object == self.height_obj {
            Some(self.res_y as f32)
        } else if object == self.fullscreen_obj {
            Some(if self.windowed { 0.0 } else { 1.0 })
        } else if object == self.fov_obj {
            Some(self.corrected_focal(stored_float))
        } else {
            None
        }
    }

    /// Focal parameter for the camera given the value that was just assigned.
    pub fn corrected_focal(&self, assigned: f32) -> f32 {
        if self.base_fov > 0 {
            return geometry::focal_from_base(self.base_fov, self.res_x, self.res_y);
        }
        let usable = if assigned.is_finite() && assigned > 0.0 {
            assigned
        } else {
            self.default_fov as f32
        };
        (f64::from(usable) * geometry::focal_factor(self.res_x, self.res_y)) as f32
    }

    /// Whether `object` is one of the CVars this plugin overrides. Checked
    /// *before* the runtime dereferences anything.
    pub fn targets(&self, object: u32) -> bool {
        self.objects().contains(&object)
    }

    pub fn objects(&self) -> [u32; 4] {
        [
            self.width_obj,
            self.height_obj,
            self.fov_obj,
            self.fullscreen_obj,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(base_fov: u32, windowed: bool) -> Enforcement {
        Enforcement {
            width_obj: 0x1000,
            height_obj: 0x2000,
            fov_obj: 0x3000,
            fullscreen_obj: 0x4000,
            res_x: 2560,
            res_y: 1080,
            windowed,
            base_fov,
            default_fov: 160,
        }
    }

    #[test]
    fn resolution_and_mode_are_forced() {
        let e = sample(0, true);
        assert_eq!(e.forced_value(0x1000, 800.0), Some(2560.0));
        assert_eq!(e.forced_value(0x2000, 600.0), Some(1080.0));
        assert_eq!(e.forced_value(0x4000, 1.0), Some(0.0));
        assert_eq!(sample(0, false).forced_value(0x4000, 0.0), Some(1.0));
        assert_eq!(e.forced_value(0x5000, 1.0), None);
    }

    #[test]
    fn focal_is_scaled_once_from_the_assigned_value() {
        let e = sample(0, false);
        let f = e.forced_value(0x3000, 160.0).unwrap();
        let expect = 160.0 * (4.0 / 3.0) / (2560.0 / 1080.0);
        assert!((f64::from(f) - expect).abs() < 1e-3);
        // Unusable stored values fall back to the engine default.
        assert_eq!(e.forced_value(0x3000, 0.0), e.forced_value(0x3000, 160.0));
        assert_eq!(
            e.forced_value(0x3000, f32::NAN),
            e.forced_value(0x3000, 160.0)
        );
    }

    #[test]
    fn base_fov_overrides_the_config_value() {
        let e = sample(200, false);
        let a = e.forced_value(0x3000, 160.0).unwrap();
        let b = e.forced_value(0x3000, 999.0).unwrap();
        assert_eq!(a, b);
        assert!((f64::from(a) - 200.0 * (4.0 / 3.0) / (2560.0 / 1080.0)).abs() < 1e-3);
    }

    #[test]
    fn numeric_views_follow_the_float() {
        let n = Numeric::from_float(2560.0);
        assert_eq!((n.int, n.boolean), (2560, true));
        assert!(!Numeric::from_float(0.0).boolean);
        assert_eq!(Numeric::from_float(61.9).int, 61);
    }
}
