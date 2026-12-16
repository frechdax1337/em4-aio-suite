//! Reading and in-place editing of `Emergency4.WidescreenFix.ini`.
//!
//! The file is treated as a list of lines. Only the *values* of the known keys in
//! `[MAIN]` are ever replaced; every comment, blank line, unknown key and the
//! license notice is carried over byte for byte, including the line-ending style.

use crate::{Error, WidescreenConfig};

/// The INI shipped in the official release (including its license notice).
pub const TEMPLATE: &str = include_str!("default.ini");

const SECTION: &str = "MAIN";
const MIN_WIDTH: u32 = 320;
const MIN_HEIGHT: u32 = 200;
const MAX_DIMENSION: u32 = 16384;

/// The known keys, in the order they are added when missing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Key {
    Enabled,
    ResX,
    ResY,
    Windowed,
    KeepUiAspectRatio,
    BaseFov,
}

impl Key {
    const ALL: [Key; 6] = [
        Key::Enabled,
        Key::ResX,
        Key::ResY,
        Key::Windowed,
        Key::KeepUiAspectRatio,
        Key::BaseFov,
    ];

    fn name(self) -> &'static str {
        match self {
            Key::Enabled => "Enabled",
            Key::ResX => "ResX",
            Key::ResY => "ResY",
            Key::Windowed => "Windowed",
            Key::KeepUiAspectRatio => "KeepUIAspectRatio",
            Key::BaseFov => "BaseFOV",
        }
    }

    fn from_name(name: &str) -> Option<Key> {
        Key::ALL
            .into_iter()
            .find(|k| k.name().eq_ignore_ascii_case(name))
    }

    fn value_of(self, config: &WidescreenConfig) -> String {
        let flag = |b: bool| u32::from(b).to_string();
        match self {
            Key::Enabled => flag(config.enabled),
            Key::ResX => config.res_x.to_string(),
            Key::ResY => config.res_y.to_string(),
            Key::Windowed => flag(config.windowed),
            Key::KeepUiAspectRatio => flag(config.keep_ui_aspect_ratio),
            Key::BaseFov => config.base_fov.to_string(),
        }
    }
}

/// Checks the semantic rules of the plugin's settings.
pub fn validate(config: &WidescreenConfig) -> Result<(), Error> {
    let invalid = |msg: String| Err(Error::InvalidConfig(msg));
    match (config.res_x, config.res_y) {
        (0, 0) => {}
        (0, _) | (_, 0) => {
            return invalid("ResX and ResY must either both be 0 or both be set".into());
        }
        (x, y) => {
            if !(MIN_WIDTH..=MAX_DIMENSION).contains(&x) {
                return invalid(format!(
                    "ResX must be between {MIN_WIDTH} and {MAX_DIMENSION}, got {x}"
                ));
            }
            if !(MIN_HEIGHT..=MAX_DIMENSION).contains(&y) {
                return invalid(format!(
                    "ResY must be between {MIN_HEIGHT} and {MAX_DIMENSION}, got {y}"
                ));
            }
        }
    }
    Ok(())
}

/// Parses the `[MAIN]` section; missing keys keep their default value.
pub fn parse(text: &str) -> Result<WidescreenConfig, Error> {
    let mut config = WidescreenConfig::default();
    for line in lines(text) {
        let (Some(entry), true) = (line.entry(), line.in_main) else {
            continue;
        };
        let Some(key) = Key::from_name(entry.key) else {
            continue;
        };
        let value = entry.value();
        let number: i64 = value.parse().map_err(|_| {
            Error::InvalidConfig(format!("{}: '{value}' is not a number", key.name()))
        })?;
        let out_of_range =
            || Error::InvalidConfig(format!("{}: {number} is out of range", key.name()));
        match key {
            Key::Enabled => config.enabled = number != 0,
            Key::Windowed => config.windowed = number != 0,
            Key::KeepUiAspectRatio => config.keep_ui_aspect_ratio = number != 0,
            Key::ResX => config.res_x = u32::try_from(number).map_err(|_| out_of_range())?,
            Key::ResY => config.res_y = u32::try_from(number).map_err(|_| out_of_range())?,
            Key::BaseFov => config.base_fov = u32::try_from(number).map_err(|_| out_of_range())?,
        }
    }
    Ok(config)
}

/// Returns `text` with the known `[MAIN]` values set to those of `config`.
///
/// Keys that do not occur yet are added to `[MAIN]` (which is created at the end
/// of the file if absent).
pub fn apply(text: &str, config: &WidescreenConfig) -> String {
    let eol = detect_eol(text);
    let mut out = String::with_capacity(text.len() + 128);
    let mut seen = [false; Key::ALL.len()];
    // Output position just after the last key line (or the header) of [MAIN].
    let mut insert_at: Option<usize> = None;

    for line in lines(text) {
        if line.in_main && line.is_main_header() {
            out.push_str(line.raw);
            insert_at = Some(out.len());
            continue;
        }
        let replaced = match (line.in_main, line.entry()) {
            (true, Some(entry)) => Key::from_name(entry.key).map(|key| (key, entry)),
            _ => None,
        };
        match replaced {
            Some((key, entry)) => {
                seen[key as usize] = true;
                out.push_str(&entry.with_value(&key.value_of(config)));
                insert_at = Some(out.len());
            }
            None => {
                out.push_str(line.raw);
                if line.in_main && line.entry().is_some() {
                    insert_at = Some(out.len());
                }
            }
        }
    }

    let missing: Vec<Key> = Key::ALL
        .into_iter()
        .zip(seen)
        .filter_map(|(k, s)| (!s).then_some(k))
        .collect();
    if missing.is_empty() {
        return out;
    }
    let mut block = String::new();
    for key in missing {
        block.push_str(&format!("{} = {}{eol}", key.name(), key.value_of(config)));
    }
    match insert_at {
        Some(mut pos) => {
            // Only the very last line of a file can lack a terminator.
            if pos == out.len() && !out.ends_with('\n') {
                out.push_str(eol);
                pos = out.len();
            }
            out.insert_str(pos, &block);
        }
        None => {
            if !out.is_empty() && !out.ends_with('\n') {
                out.push_str(eol);
            }
            out.push_str(&format!("[{SECTION}]{eol}{block}"));
        }
    }
    out
}

/// `\r\n` if the text uses CRLF line endings (first line ending decides), else `\n`.
fn detect_eol(text: &str) -> &'static str {
    match text.find('\n') {
        Some(i) if text[..i].ends_with('\r') => "\r\n",
        _ => "\n",
    }
}

/// One physical line, with its terminator, and the section it belongs to.
struct Line<'a> {
    raw: &'a str,
    in_main: bool,
}

/// A `key = value` line split into its pieces.
struct Entry<'a> {
    /// Everything up to and including the whitespace after `=`.
    prefix: &'a str,
    key: &'a str,
    /// The text after `=` (leading whitespace removed, terminator excluded).
    rest: &'a str,
    /// The line terminator (`""`, `"\n"` or `"\r\n"`).
    terminator: &'a str,
}

impl Entry<'_> {
    /// The bare value: up to the first whitespace or `;`.
    fn value(&self) -> &str {
        &self.rest[..self.value_len()]
    }

    fn value_len(&self) -> usize {
        self.rest
            .find(|c: char| c.is_whitespace() || c == ';')
            .unwrap_or(self.rest.len())
    }

    /// The line with only the value replaced (inline comments are kept).
    fn with_value(&self, value: &str) -> String {
        let tail = &self.rest[self.value_len()..];
        format!("{}{value}{tail}{}", self.prefix, self.terminator)
    }
}

impl<'a> Line<'a> {
    fn content(&self) -> &'a str {
        self.raw.trim_end_matches(['\r', '\n'])
    }

    fn is_main_header(&self) -> bool {
        section_name(self.content()).is_some_and(|n| n.eq_ignore_ascii_case(SECTION))
    }

    /// `Some` for a non-comment `key = value` line.
    fn entry(&self) -> Option<Entry<'a>> {
        let content = self.content();
        let trimmed = content.trim_start();
        if trimmed.is_empty() || trimmed.starts_with([';', '#', '[']) {
            return None;
        }
        let eq = content.find('=')?;
        let key = content[..eq].trim();
        if key.is_empty() {
            return None;
        }
        let after = &content[eq + 1..];
        let rest = after.trim_start();
        let prefix_len = eq + 1 + (after.len() - rest.len());
        Some(Entry {
            prefix: &content[..prefix_len],
            key,
            rest,
            terminator: &self.raw[content.len()..],
        })
    }
}

fn section_name(content: &str) -> Option<&str> {
    let t = content.trim_start_matches('\u{feff}').trim();
    t.strip_prefix('[')?.strip_suffix(']').map(str::trim)
}

/// Splits into lines (terminators kept) and tracks which section each is in.
fn lines(text: &str) -> impl Iterator<Item = Line<'_>> {
    let mut in_main = false;
    text.split_inclusive('\n').map(move |raw| {
        let content = raw.trim_end_matches(['\r', '\n']);
        if let Some(name) = section_name(content) {
            in_main = name.eq_ignore_ascii_case(SECTION);
            // The header itself counts as inside the section it opens.
        }
        Line { raw, in_main }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> WidescreenConfig {
        WidescreenConfig {
            enabled: false,
            res_x: 2560,
            res_y: 1080,
            windowed: true,
            keep_ui_aspect_ratio: false,
            base_fov: 90,
        }
    }

    #[test]
    fn template_parses_to_defaults() {
        assert_eq!(parse(TEMPLATE).unwrap(), WidescreenConfig::default());
    }

    #[test]
    fn apply_then_parse_roundtrips() {
        let edited = apply(TEMPLATE, &cfg());
        assert_eq!(parse(&edited).unwrap(), cfg());
    }

    #[test]
    fn apply_changes_only_values() {
        let edited = apply(TEMPLATE, &cfg());
        let before: Vec<&str> = TEMPLATE.lines().collect();
        let after: Vec<&str> = edited.lines().collect();
        assert_eq!(before.len(), after.len());
        let changed: Vec<_> = before.iter().zip(&after).filter(|(a, b)| a != b).collect();
        assert_eq!(changed.len(), 6, "{changed:?}");
        assert!(edited.contains("ResX = 2560\r\n"));
        assert!(edited.contains("KeepUIAspectRatio = 0\r\n"));
        // Header comments untouched.
        let header = &TEMPLATE[..TEMPLATE.find("[MAIN]").unwrap()];
        assert!(edited.starts_with(header));
    }

    #[test]
    fn identity_apply_is_byte_identical() {
        assert_eq!(apply(TEMPLATE, &WidescreenConfig::default()), TEMPLATE);
    }

    #[test]
    fn keeps_line_endings_lf() {
        let lf = "[MAIN]\nEnabled=1\nResX=0\nResY=0\nWindowed=0\nKeepUIAspectRatio=1\nBaseFOV=0\n";
        let out = apply(lf, &cfg());
        assert!(!out.contains('\r'));
        assert!(out.contains("ResX=2560\n"));
    }

    #[test]
    fn case_insensitive_keys_and_section_and_spacing() {
        let src = "[main]\r\n  enabled   =   1   ; on\r\nRESX=\t0\r\nresy = 0\r\nWINDOWED = 0\r\nkeepuiaspectratio = 1\r\nbasefov = 0\r\n";
        let out = apply(src, &cfg());
        assert!(out.contains("  enabled   =   0   ; on\r\n"), "{out:?}");
        assert!(out.contains("RESX=\t2560\r\n"));
        assert_eq!(parse(&out).unwrap(), cfg());
    }

    #[test]
    fn unknown_lines_and_other_sections_are_kept() {
        let src = "; hi\n[Other]\nResX = 7\n[MAIN]\nFoo = bar\nEnabled = 1\n\n# note\n[Tail]\nEnabled = 5\n";
        let out = apply(src, &cfg());
        assert!(out.contains("[Other]\nResX = 7\n"));
        assert!(out.contains("Foo = bar\n"));
        assert!(out.contains("# note\n"));
        assert!(out.contains("[Tail]\nEnabled = 5\n"));
        assert_eq!(parse(&out).unwrap(), cfg());
    }

    #[test]
    fn missing_keys_are_added_under_main() {
        let src = "[MAIN]\nEnabled = 1\n; trailing comment\n[Later]\nx = 1\n";
        let out = apply(src, &cfg());
        let main_pos = out.find("[MAIN]").unwrap();
        let later_pos = out.find("[Later]").unwrap();
        let resx = out.find("ResX = 2560").unwrap();
        assert!(main_pos < resx && resx < later_pos, "{out}");
        assert!(out.contains("; trailing comment\n"));
        assert_eq!(parse(&out).unwrap(), cfg());
    }

    #[test]
    fn missing_keys_with_no_trailing_newline() {
        let out = apply("[MAIN]\nEnabled = 1", &cfg());
        assert_eq!(parse(&out).unwrap(), cfg());
        assert!(out.starts_with("[MAIN]\nEnabled = 0\n"));
        let out = apply("[MAIN]", &cfg());
        assert_eq!(parse(&out).unwrap(), cfg());
    }

    #[test]
    fn missing_section_is_created() {
        let out = apply("; only a comment", &cfg());
        assert!(out.starts_with("; only a comment\n[MAIN]\n"));
        assert_eq!(parse(&out).unwrap(), cfg());
        assert_eq!(parse(&apply("", &cfg())).unwrap(), cfg());
    }

    #[test]
    fn bom_before_header_is_tolerated() {
        let out = apply("\u{feff}[MAIN]\nEnabled = 1\n", &cfg());
        assert!(out.starts_with("\u{feff}[MAIN]\n"));
        assert_eq!(out.matches("[MAIN]").count(), 1);
        assert_eq!(parse(&out).unwrap(), cfg());
    }

    #[test]
    fn parse_defaults_for_missing_and_errors_for_garbage() {
        assert_eq!(parse("[MAIN]\n").unwrap(), WidescreenConfig::default());
        assert!(matches!(
            parse("[MAIN]\nResX = abc\n"),
            Err(Error::InvalidConfig(_))
        ));
        assert!(matches!(
            parse("[MAIN]\nResX = -5\n"),
            Err(Error::InvalidConfig(_))
        ));
        // Keys outside [MAIN] are ignored.
        assert_eq!(
            parse("[X]\nResX = abc\n").unwrap(),
            WidescreenConfig::default()
        );
    }

    #[test]
    fn validation_rules() {
        let base = WidescreenConfig::default();
        let with = |x, y| WidescreenConfig {
            res_x: x,
            res_y: y,
            ..base.clone()
        };
        assert!(validate(&with(0, 0)).is_ok());
        assert!(validate(&with(1920, 1080)).is_ok());
        assert!(validate(&with(320, 200)).is_ok());
        assert!(validate(&with(16384, 16384)).is_ok());
        for (x, y) in [
            (1920, 0),
            (0, 1080),
            (319, 1080),
            (1920, 199),
            (16385, 1080),
            (1920, 16385),
        ] {
            assert!(
                matches!(validate(&with(x, y)), Err(Error::InvalidConfig(_))),
                "{x}x{y}"
            );
        }
    }
}
