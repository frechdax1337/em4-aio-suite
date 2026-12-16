//! `em4-widescreen.ini` parsing and validation.
//!
//! Only the `[MAIN]` section is read. Validation is deliberately strict: any
//! malformed or out-of-range value aborts initialisation *before* the game is
//! touched, so a typo can never produce a half-patched process.

use crate::error::{Error, Result};

pub const MIN_WIDTH: u32 = 320;
pub const MAX_WIDTH: u32 = 16384;
pub const MIN_HEIGHT: u32 = 200;
pub const MAX_HEIGHT: u32 = 16384;
pub const MAX_BASE_FOV: u32 = 9999;

/// Default INI content shipped by the suite (also exercised by the tests so the
/// documentation can never drift from what the parser accepts).
pub const DEFAULT_INI: &str = "\
; Emergency 4 widescreen plugin (em4-aio-suite), em4-widescreen.ini. Restart the game after editing.
[MAIN]
; 1 = enable the plugin; 0 = leave game memory unchanged.
Enabled = 1

; Set BOTH to 0 to use the desktop resolution of the monitor under the mouse
; pointer at game start. Set BOTH to custom values (320..16384 x 200..16384)
; for a fixed resolution.
ResX = 0
ResY = 0

; 1 = windowed mode; 0 = fullscreen.
Windowed = 0

; 1 = keep the menu/HUD in its original 4:3 proportions, centred.
; 0 = stretch the menu/HUD over the whole screen.
KeepUIAspectRatio = 1

; 0 = keep the focal value from the game's configuration (aspect corrected).
; A positive value (1..9999) replaces it with this 4:3 baseline. This is a
; focal parameter, NOT an angle in degrees: higher narrows the view.
BaseFOV = 0
";

/// Validated settings, before the desktop resolution is resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub enabled: bool,
    /// Requested resolution; `None` = use the desktop resolution.
    pub resolution: Option<(u32, u32)>,
    pub windowed: bool,
    pub keep_ui_aspect: bool,
    pub base_fov: u32,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            enabled: true,
            resolution: None,
            windowed: false,
            keep_ui_aspect: true,
            base_fov: 0,
        }
    }
}

/// Decodes INI bytes: UTF-16 LE/BE with BOM, otherwise UTF-8 (lossy, which
/// keeps ANSI comments harmless; values are ASCII digits anyway).
pub fn decode_text(bytes: &[u8]) -> String {
    let utf16 = |chunks: &[u8], be: bool| {
        let units: Vec<u16> = chunks
            .chunks_exact(2)
            .map(|c| {
                if be {
                    u16::from_be_bytes([c[0], c[1]])
                } else {
                    u16::from_le_bytes([c[0], c[1]])
                }
            })
            .collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xFF, 0xFE, rest @ ..] => utf16(rest, false),
        [0xFE, 0xFF, rest @ ..] => utf16(rest, true),
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        _ => String::from_utf8_lossy(bytes).into_owned(),
    }
}

/// Looks up `key` in `[section]` (case-insensitive). The last assignment wins.
/// A `;` or `#` that starts a line or follows whitespace begins a comment.
fn lookup<'a>(text: &'a str, section: &str, key: &str) -> Option<&'a str> {
    let mut in_section = false;
    let mut found = None;
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if let Some(name) = line.strip_prefix('[') {
            in_section = name
                .split(']')
                .next()
                .is_some_and(|n| n.trim().eq_ignore_ascii_case(section));
            continue;
        }
        if !in_section {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            if k.trim().eq_ignore_ascii_case(key) {
                found = Some(strip_inline_comment(v).trim());
            }
        }
    }
    found
}

fn strip_inline_comment(value: &str) -> &str {
    let bytes = value.as_bytes();
    for (i, &c) in bytes.iter().enumerate() {
        if (c == b';' || c == b'#') && (i == 0 || bytes[i - 1].is_ascii_whitespace()) {
            return &value[..i];
        }
    }
    value
}

fn integer(text: &str, key: &str, fallback: i64) -> Result<i64> {
    match lookup(text, "MAIN", key) {
        None => Ok(fallback),
        Some(v) => v
            .parse::<i32>()
            .map(i64::from)
            .map_err(|_| Error::config(format!("{key} must be a whole number, found \"{v}\"."))),
    }
}

fn flag(text: &str, key: &str, fallback: bool) -> Result<bool> {
    match integer(text, key, i64::from(fallback))? {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(Error::config(format!("{key} must be 0 or 1."))),
    }
}

impl Config {
    /// Parses and validates INI text.
    pub fn parse(text: &str) -> Result<Config> {
        let mut config = Config {
            enabled: flag(text, "Enabled", true)?,
            ..Config::default()
        };
        if !config.enabled {
            return Ok(config); // nothing else matters when the plugin is off
        }
        let res_x = integer(text, "ResX", 0)?;
        let res_y = integer(text, "ResY", 0)?;
        config.keep_ui_aspect = flag(text, "KeepUIAspectRatio", true)?;
        config.windowed = flag(text, "Windowed", false)?;
        let base_fov = integer(text, "BaseFOV", 0)?;
        if !(0..=i64::from(MAX_BASE_FOV)).contains(&base_fov) {
            return Err(Error::config(format!("BaseFOV must be 0..{MAX_BASE_FOV}.")));
        }
        config.base_fov = base_fov as u32;
        config.resolution = match (res_x, res_y) {
            (0, 0) => None,
            (x, y)
                if (i64::from(MIN_WIDTH)..=i64::from(MAX_WIDTH)).contains(&x)
                    && (i64::from(MIN_HEIGHT)..=i64::from(MAX_HEIGHT)).contains(&y) =>
            {
                Some((x as u32, y as u32))
            }
            _ => {
                return Err(Error::config(format!(
                    "Set both ResX and ResY to 0 (desktop resolution) or to a size within \
                     {MIN_WIDTH}..{MAX_WIDTH} x {MIN_HEIGHT}..{MAX_HEIGHT}."
                )));
            }
        };
        Ok(config)
    }

    /// Final resolution: the configured one, or the desktop mode from `desktop`.
    pub fn resolve_resolution(
        &self,
        desktop: impl FnOnce() -> Option<(u32, u32)>,
    ) -> Result<(u32, u32)> {
        let (w, h) = match self.resolution {
            Some(r) => r,
            None => {
                desktop().ok_or_else(|| Error::config("Cannot detect the desktop resolution."))?
            }
        };
        if (MIN_WIDTH..=MAX_WIDTH).contains(&w) && (MIN_HEIGHT..=MAX_HEIGHT).contains(&h) {
            Ok((w, h))
        } else {
            Err(Error::config(format!(
                "Resolution {w}x{h} is outside the supported range."
            )))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_ini_parses_to_defaults() {
        assert_eq!(Config::parse(DEFAULT_INI).unwrap(), Config::default());
    }

    #[test]
    fn empty_text_means_defaults() {
        assert_eq!(Config::parse("").unwrap(), Config::default());
    }

    #[test]
    fn reads_all_keys_case_insensitively() {
        let c = Config::parse(
            "[main]\nenabled=1\nresx = 2560\nRESY=1080 ; wide\nWindowed=1\nkeepuiaspectratio=0\nBaseFOV = 120\n",
        )
        .unwrap();
        assert_eq!(c.resolution, Some((2560, 1080)));
        assert!(c.windowed && !c.keep_ui_aspect);
        assert_eq!(c.base_fov, 120);
    }

    #[test]
    fn other_sections_are_ignored() {
        let c = Config::parse("[OTHER]\nResX=9\n[MAIN]\nResX=0\n").unwrap();
        assert_eq!(c.resolution, None);
    }

    #[test]
    fn disabled_skips_validation_of_the_rest() {
        let c = Config::parse("[MAIN]\nEnabled=0\nResX=banana\n").unwrap();
        assert!(!c.enabled);
    }

    #[test]
    fn invalid_values_are_rejected() {
        for bad in [
            "[MAIN]\nEnabled=2\n",
            "[MAIN]\nWindowed=yes\n",
            "[MAIN]\nKeepUIAspectRatio=-1\n",
            "[MAIN]\nBaseFOV=10000\n",
            "[MAIN]\nBaseFOV=-5\n",
            "[MAIN]\nResX=1920\n",         // only one given
            "[MAIN]\nResX=0\nResY=1080\n", // only one given
            "[MAIN]\nResX=319\nResY=768\n",
            "[MAIN]\nResX=1024\nResY=199\n",
            "[MAIN]\nResX=16385\nResY=768\n",
            "[MAIN]\nResX=1920x\nResY=1080\n",
            "[MAIN]\nResX=99999999999\nResY=1080\n",
        ] {
            assert!(Config::parse(bad).is_err(), "should reject {bad:?}");
        }
    }

    #[test]
    fn boundary_resolutions_are_accepted() {
        assert!(Config::parse("[MAIN]\nResX=320\nResY=200\n").is_ok());
        assert!(Config::parse("[MAIN]\nResX=16384\nResY=16384\n").is_ok());
    }

    #[test]
    fn desktop_resolution_is_used_when_zero() {
        let c = Config::parse("[MAIN]\nResX=0\nResY=0\n").unwrap();
        assert_eq!(
            c.resolve_resolution(|| Some((3440, 1440))).unwrap(),
            (3440, 1440)
        );
        assert!(c.resolve_resolution(|| None).is_err());
        assert!(c.resolve_resolution(|| Some((100, 100))).is_err());
        let fixed = Config::parse("[MAIN]\nResX=1280\nResY=720\n").unwrap();
        assert_eq!(
            fixed
                .resolve_resolution(|| panic!("must not query"))
                .unwrap(),
            (1280, 720)
        );
    }

    #[test]
    fn utf16_with_bom_is_decoded() {
        let mut bytes = vec![0xFF, 0xFE];
        bytes.extend(
            "[MAIN]\r\nResX=800\r\nResY=600\r\n"
                .encode_utf16()
                .flat_map(u16::to_le_bytes),
        );
        let c = Config::parse(&decode_text(&bytes)).unwrap();
        assert_eq!(c.resolution, Some((800, 600)));
    }
}
