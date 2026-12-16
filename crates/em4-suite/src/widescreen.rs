//! Adapter between the suite and the `em4-widescreen` crate.
//!
//! This is the ONLY module that names `em4_widescreen`; the GUI tab and the CLI go through here.

use em4_core::{GameInstall, Lang};
use em4_widescreen as ws;

use crate::ops::{Report, add_warnings, is_denied};
use crate::strings::{Key, tr, tr_args, yes_no};

/// The plugin settings (`[MAIN]` section of its INI).
pub use ws::WidescreenConfig as Config;

/// What the UI needs to know about the installation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct State {
    pub installed: bool,
    /// Localized one-line description.
    pub text: String,
}

pub fn state(lang: Lang, game: &GameInstall) -> State {
    let status = ws::status(game);
    let mode = match status.mode {
        Some(ws::Mode::Proxy) => tr(lang, Key::WsModeProxy),
        Some(ws::Mode::Asi) => tr(lang, Key::WsModeAsi),
        None => "-",
    };
    let text = tr_args(
        lang,
        Key::WsStatus,
        &[
            yes_no(lang, status.installed),
            mode,
            yes_no(lang, status.ini_present),
            yes_no(lang, status.foreign_loader),
        ],
    );
    State {
        installed: status.installed,
        text,
    }
}

pub fn read_config(game: &GameInstall) -> Result<Config, String> {
    ws::read_config(game).map_err(|e| e.to_string())
}

fn denied(err: &ws::Error) -> bool {
    matches!(err, ws::Error::Io { source, .. } if is_denied(source))
}

fn failure(lang: Lang, err: &ws::Error) -> Report {
    Report::from_error(lang, Key::CtxWidescreen, err, denied(err))
}

/// Installs the embedded plugin. Blocking (but instant).
pub fn install(lang: Lang, game: &GameInstall) -> Report {
    match ws::install(game) {
        Ok(done) => {
            let mut report = Report::default();
            let count = done.files.len().to_string();
            report.info(tr_args(lang, Key::WsInstalled, &[&count]));
            add_warnings(lang, &mut report, &done.warnings);
            report
        }
        Err(err) => failure(lang, &err),
    }
}

pub fn uninstall(lang: Lang, game: &GameInstall) -> Report {
    match ws::uninstall(game) {
        Ok(done) => {
            let mut report = Report::default();
            let count = done.removed.len().to_string();
            report.info(tr_args(lang, Key::WsUninstalled, &[&count]));
            add_warnings(lang, &mut report, &done.warnings);
            report
        }
        Err(err) => failure(lang, &err),
    }
}

pub fn save(lang: Lang, game: &GameInstall, config: &Config) -> Report {
    match ws::write_config(game, config) {
        Ok(()) => {
            let mut report = Report::default();
            report.info(tr(lang, Key::WsSaved));
            report
        }
        Err(err) => failure(lang, &err),
    }
}

/// The tail of the plugin's log file as report lines.
pub fn log(lang: Lang, game: &GameInstall, max_lines: usize) -> Report {
    let mut report = Report::default();
    match ws::read_log(game, max_lines) {
        Some(text) => {
            let count = max_lines.to_string();
            report.info(tr_args(lang, Key::WsLogHeader, &[&count]));
            text.lines().for_each(|line| report.info(line));
        }
        None => report.info(tr(lang, Key::WsLogNone)),
    }
    report
}

/// `key=value` assignment for the configuration (case-insensitive, `-` or `_`).
pub fn apply_assignment(config: &mut Config, assignment: &str) -> Result<(), String> {
    let (key, value) = assignment
        .split_once('=')
        .ok_or_else(|| format!("`{assignment}`: expected key=value"))?;
    let value = value.trim();
    match key.trim().to_ascii_lowercase().replace('-', "_").as_str() {
        "enabled" => config.enabled = parse_bool(value)?,
        "res_x" | "resx" => config.res_x = parse_number(value)?,
        "res_y" | "resy" => config.res_y = parse_number(value)?,
        "windowed" => config.windowed = parse_bool(value)?,
        "keep_ui_aspect_ratio" | "keep_ui" => config.keep_ui_aspect_ratio = parse_bool(value)?,
        "base_fov" | "fov" => config.base_fov = parse_number(value)?,
        other => {
            return Err(format!(
                "unknown setting `{other}` (enabled, res_x, res_y, windowed, keep_ui_aspect_ratio, base_fov)"
            ));
        }
    }
    Ok(())
}

fn parse_bool(value: &str) -> Result<bool, String> {
    match value.to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Ok(true),
        "0" | "false" | "no" | "off" => Ok(false),
        _ => Err(format!("`{value}` is not a boolean (use true/false)")),
    }
}

fn parse_number(value: &str) -> Result<u32, String> {
    value
        .parse()
        .map_err(|_| format!("`{value}` is not a non-negative whole number"))
}

/// The configuration as `key = value` lines.
pub fn format_config(config: &Config) -> String {
    format!(
        "enabled = {}\nres_x = {}\nres_y = {}\nwindowed = {}\nkeep_ui_aspect_ratio = {}\nbase_fov = {}",
        config.enabled,
        config.res_x,
        config.res_y,
        config.windowed,
        config.keep_ui_aspect_ratio,
        config.base_fov
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assignments_update_config() {
        let mut cfg = Config::default();
        apply_assignment(&mut cfg, "res_x=2560").unwrap();
        apply_assignment(&mut cfg, "ResY = 1080").unwrap();
        apply_assignment(&mut cfg, "windowed=yes").unwrap();
        apply_assignment(&mut cfg, "keep-ui-aspect-ratio=off").unwrap();
        apply_assignment(&mut cfg, "fov=75").unwrap();
        apply_assignment(&mut cfg, "enabled=0").unwrap();
        assert_eq!(
            cfg,
            Config {
                enabled: false,
                res_x: 2560,
                res_y: 1080,
                windowed: true,
                keep_ui_aspect_ratio: false,
                base_fov: 75,
            }
        );
    }

    #[test]
    fn bad_assignments_are_rejected() {
        let mut cfg = Config::default();
        assert!(apply_assignment(&mut cfg, "res_x").is_err());
        assert!(apply_assignment(&mut cfg, "res_x=abc").is_err());
        assert!(apply_assignment(&mut cfg, "res_x=-1").is_err());
        assert!(apply_assignment(&mut cfg, "windowed=maybe").is_err());
        assert!(apply_assignment(&mut cfg, "colour=red").is_err());
        assert_eq!(cfg, Config::default());
    }

    #[test]
    fn config_is_formatted_as_key_value_lines() {
        let text = format_config(&Config::default());
        assert!(text.starts_with("enabled = true\n"));
        assert!(text.ends_with("base_fov = 0"));
    }
}
