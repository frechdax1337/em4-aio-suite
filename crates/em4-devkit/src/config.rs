//! When the plugin acts, and how.
//!
//! The plugin is a developer tool: it does nothing unless switched on. Two switches, the
//! environment winning over the INI so a test runner can force its settings:
//!
//! | environment | `scripts\em4-devkit.ini`, section `[MAIN]` | meaning |
//! |---|---|---|
//! | `EM4_DEVKIT=1` | `Enabled = 1` | switch the plugin on (default off) |
//! | `EM4_DEVKIT_NOBOX=1` | `SuppressErrorBox = 1` | test mode: no blocking "Script Error" box |
//! | `EM4_DEVKIT_RUNPREFIX=<url>` | `RunPrefix = <url>` | engine URL of the plugin's run folder (default: found by a probe) |

/// Candidate URL prefixes for the run folder `scripts\em4-devkit\run\`, tried in order with
/// the console command `run`.
///
/// `run` puts `base:` in front of a path without a device, so the folder must be given as an
/// absolute Windows path. The engine's `BLFileSystem::DeviceFromFilename` (0x7373A0) treats a
/// colon at index 1 (a drive letter) as "no device" and picks its default file device, which
/// hands the whole path to the operating system (0x738331). The `local:` prefix does not work:
/// it selects the same device but keeps `local:` in the path. `abs` is the absolute folder;
/// `short` its 8.3 form, if the volume has one and it differs (a fallback for paths with
/// spaces).
pub fn run_prefix_candidates(abs: &str, short: Option<&str>) -> Vec<String> {
    let norm = |p: &str| format!("{}/", p.replace('\\', "/").trim_end_matches('/'));
    let mut out = vec![norm(abs)];
    if let Some(s) = short {
        let s = norm(s);
        if !out.contains(&s) {
            out.push(s);
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Settings {
    pub enabled: bool,
    pub suppress_error_box: bool,
    /// Set explicitly: use as is. `None`: find out with a probe script.
    pub run_prefix: Option<String>,
}

fn truthy(v: &str) -> Option<bool> {
    match v.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" | "" => Some(false),
        _ => None,
    }
}

/// Reads `key = value` pairs of section `[MAIN]` (case-insensitive keys, `;`/`#` comments).
pub fn parse_ini(text: &str) -> Vec<(String, String)> {
    let mut in_main = true; // keys before any section count as [MAIN]
    let mut out = Vec::new();
    for raw in text.lines() {
        let line = raw.trim().trim_start_matches('\u{FEFF}');
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_main = line[1..line.len() - 1].trim().eq_ignore_ascii_case("MAIN");
            continue;
        }
        if !in_main {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            let v = match v.find(" ;") {
                Some(i) => &v[..i],
                None => v,
            };
            out.push((k.trim().to_ascii_lowercase(), v.trim().to_string()));
        }
    }
    out
}

/// Settings from the INI text (if any) and an environment lookup.
pub fn resolve(ini: Option<&str>, env: impl Fn(&str) -> Option<String>) -> Settings {
    let mut s = Settings::default();
    if let Some(text) = ini {
        for (k, v) in parse_ini(text) {
            match k.as_str() {
                "enabled" => s.enabled = truthy(&v).unwrap_or(false),
                "suppresserrorbox" => s.suppress_error_box = truthy(&v).unwrap_or(false),
                "runprefix" if !v.is_empty() => s.run_prefix = Some(v),
                _ => {}
            }
        }
    }
    if let Some(v) = env("EM4_DEVKIT").and_then(|v| truthy(&v)) {
        s.enabled = v;
    }
    if let Some(v) = env("EM4_DEVKIT_NOBOX").and_then(|v| truthy(&v)) {
        s.suppress_error_box = v;
    }
    if let Some(v) = env("EM4_DEVKIT_RUNPREFIX").filter(|v| !v.trim().is_empty()) {
        s.run_prefix = Some(v.trim().to_string());
    }
    if let Some(p) = s.run_prefix.as_mut() {
        if !p.ends_with('/') {
            p.push('/');
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn no_env(_: &str) -> Option<String> {
        None
    }

    #[test]
    fn off_by_default() {
        assert_eq!(resolve(None, no_env), Settings::default());
        assert!(!resolve(Some("[MAIN]\nEnabled = 0\n"), no_env).enabled);
    }

    #[test]
    fn ini_switches_on() {
        let s = resolve(
            Some(
                "; comment\n[MAIN]\r\nEnabled = 1 ; on\r\nSuppressErrorBox=yes\r\nRunPrefix = E:/x\r\n",
            ),
            no_env,
        );
        assert!(s.enabled);
        assert!(s.suppress_error_box);
        assert_eq!(s.run_prefix.as_deref(), Some("E:/x/"));
    }

    #[test]
    fn prefix_candidates() {
        let c = run_prefix_candidates(r"E:\Games\EM 4\scripts\em4-devkit\run\", None);
        assert_eq!(c, ["E:/Games/EM 4/scripts/em4-devkit/run/"]);
        let c = run_prefix_candidates(
            r"E:\Games\EM 4\scripts\em4-devkit\run",
            Some(r"E:\Games\EM4~1\scripts\EM4-DE~1\run"),
        );
        assert_eq!(c[1], "E:/Games/EM4~1/scripts/EM4-DE~1/run/");
        let c = run_prefix_candidates(r"E:\x\run", Some(r"E:\x\run\"));
        assert_eq!(c.len(), 1);
    }

    #[test]
    fn other_sections_are_ignored() {
        assert!(!resolve(Some("[OTHER]\nEnabled=1\n"), no_env).enabled);
    }

    #[test]
    fn environment_wins() {
        let env = |k: &str| match k {
            "EM4_DEVKIT" => Some("1".to_string()),
            "EM4_DEVKIT_NOBOX" => Some("0".to_string()),
            _ => None,
        };
        let s = resolve(Some("[MAIN]\nEnabled=0\nSuppressErrorBox=1\n"), env);
        assert!(s.enabled);
        assert!(!s.suppress_error_box);
    }

    #[test]
    fn garbage_values_mean_off() {
        assert!(!resolve(Some("Enabled = maybe"), no_env).enabled);
        let env = |k: &str| (k == "EM4_DEVKIT").then(|| "perhaps".to_string());
        assert!(!resolve(None, env).enabled);
    }
}
