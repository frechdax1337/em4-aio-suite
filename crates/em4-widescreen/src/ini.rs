//! Reading and in-place editing of the plugin's INI (`scripts/em4-widescreen.ini`).
//!
//! The file is treated as a list of lines. Only the *values* of the known keys in
//! `[MAIN]` are ever replaced; every comment, blank line and unknown line is
//! carried over byte for byte, including the line-ending style and the file's
//! text encoding.
//!
//! Parsing and validation mirror the plugin's own parser (`em4-asi`, `config.rs`)
//! so that what this crate accepts is exactly what the plugin accepts: strict
//! integers, strict 0/1 flags, the same ranges, last assignment wins, and `;`/`#`
//! comments that start a line or follow whitespace.

use crate::{Error, WidescreenConfig};

/// The INI written on a fresh install.
pub const TEMPLATE: &str = include_str!("default.ini");

const SECTION: &str = "MAIN";
const MIN_WIDTH: u32 = 320;
const MIN_HEIGHT: u32 = 200;
const MAX_DIMENSION: u32 = 16384;
const MAX_BASE_FOV: u32 = 9999;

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

/// Checks the plugin's rules for a configuration that is about to be written.
pub fn validate(config: &WidescreenConfig) -> Result<(), Error> {
    let invalid = |msg: String| Err(Error::InvalidConfig(msg));
    if config.base_fov > MAX_BASE_FOV {
        return invalid(format!(
            "BaseFOV must be between 0 and {MAX_BASE_FOV}, got {}",
            config.base_fov
        ));
    }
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

/// The value of the last assignment of `key` in `[MAIN]` (like the plugin: last wins).
fn lookup(text: &str, key: Key) -> Option<&str> {
    lines(text)
        .filter(|l| l.in_main)
        .filter_map(|l| l.entry())
        .filter(|e| e.key.eq_ignore_ascii_case(key.name()))
        .map(|e| e.value())
        .last()
}

/// Strict integer like the plugin: an `i32` literal, nothing else.
fn integer(text: &str, key: Key, default: i64) -> Result<i64, Error> {
    match lookup(text, key) {
        None => Ok(default),
        Some(value) => value.parse::<i32>().map(i64::from).map_err(|_| {
            Error::InvalidConfig(format!(
                "{} must be a whole number, found \"{value}\"",
                key.name()
            ))
        }),
    }
}

fn flag(text: &str, key: Key, default: bool) -> Result<bool, Error> {
    match integer(text, key, i64::from(default))? {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(Error::InvalidConfig(format!(
            "{} must be 0 or 1",
            key.name()
        ))),
    }
}

/// Parses the `[MAIN]` section; missing keys keep their default value.
///
/// Like the plugin, nothing but `Enabled` is validated while the plugin is
/// disabled; in that case unusable remaining values fall back to defaults.
pub fn parse(text: &str) -> Result<WidescreenConfig, Error> {
    let enabled = flag(text, Key::Enabled, true)?;
    match parse_rest(text, enabled) {
        Ok(config) => Ok(config),
        Err(_) if !enabled => Ok(WidescreenConfig {
            enabled,
            ..WidescreenConfig::default()
        }),
        Err(e) => Err(e),
    }
}

fn parse_rest(text: &str, enabled: bool) -> Result<WidescreenConfig, Error> {
    let res_x = integer(text, Key::ResX, 0)?;
    let res_y = integer(text, Key::ResY, 0)?;
    let keep_ui_aspect_ratio = flag(text, Key::KeepUiAspectRatio, true)?;
    let windowed = flag(text, Key::Windowed, false)?;
    let base_fov = integer(text, Key::BaseFov, 0)?;
    let fov = u32::try_from(base_fov)
        .ok()
        .filter(|f| *f <= MAX_BASE_FOV)
        .ok_or_else(|| Error::InvalidConfig(format!("BaseFOV must be 0..{MAX_BASE_FOV}")))?;
    let config = WidescreenConfig {
        enabled,
        res_x: u32::try_from(res_x).unwrap_or(u32::MAX),
        res_y: u32::try_from(res_y).unwrap_or(u32::MAX),
        windowed,
        keep_ui_aspect_ratio,
        base_fov: fov,
    };
    validate(&config)?;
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

impl<'a> Entry<'a> {
    /// The value: the text after `=` without a trailing inline comment, trimmed.
    fn value(&self) -> &'a str {
        &self.rest[..self.value_len()]
    }

    fn value_len(&self) -> usize {
        let end = comment_start(self.rest).unwrap_or(self.rest.len());
        self.rest[..end].trim_end().len()
    }

    /// The line with only the value replaced (inline comments are kept).
    fn with_value(&self, value: &str) -> String {
        let tail = &self.rest[self.value_len()..];
        format!("{}{value}{tail}{}", self.prefix, self.terminator)
    }
}

/// Start of an inline comment: `;` or `#` at the start or after whitespace.
fn comment_start(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    (0..bytes.len()).find(|&i| {
        matches!(bytes[i], b';' | b'#') && (i == 0 || bytes[i - 1].is_ascii_whitespace())
    })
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

/// The section named by a header line (everything up to the first `]`).
fn section_name(content: &str) -> Option<&str> {
    let rest = content.trim().strip_prefix('[')?;
    rest.split(']').next().map(str::trim)
}

/// How a file's bytes map to text; kept so a rewrite does not change the encoding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoding {
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
    /// Not valid UTF-8 (e.g. Windows-1252 comments). Every byte >= 0x80 is mapped
    /// to a private-use character and back, so rewriting preserves the file exactly.
    Legacy8Bit,
}

const LEGACY_BASE: u32 = 0xF700;

/// Decodes INI bytes: UTF-16 LE/BE (BOM required), UTF-8 with or without BOM,
/// anything else as [`Encoding::Legacy8Bit`]. Never fails, like the plugin.
pub fn decode(bytes: &[u8]) -> (String, Encoding) {
    match bytes {
        [0xFF, 0xFE, rest @ ..] => (decode_utf16(rest, false), Encoding::Utf16Le),
        [0xFE, 0xFF, rest @ ..] => (decode_utf16(rest, true), Encoding::Utf16Be),
        [0xEF, 0xBB, 0xBF, rest @ ..] => match std::str::from_utf8(rest) {
            Ok(text) => (text.to_owned(), Encoding::Utf8Bom),
            Err(_) => (decode_legacy(rest), Encoding::Legacy8Bit),
        },
        _ => match std::str::from_utf8(bytes) {
            Ok(text) => (text.to_owned(), Encoding::Utf8),
            Err(_) => (decode_legacy(bytes), Encoding::Legacy8Bit),
        },
    }
}

fn decode_utf16(bytes: &[u8], big_endian: bool) -> String {
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| {
            if big_endian {
                u16::from_be_bytes([c[0], c[1]])
            } else {
                u16::from_le_bytes([c[0], c[1]])
            }
        })
        .collect();
    String::from_utf16_lossy(&units)
}

fn decode_legacy(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|&b| {
            if b < 0x80 {
                char::from(b)
            } else {
                char::from_u32(LEGACY_BASE + u32::from(b)).unwrap_or('?')
            }
        })
        .collect()
}

/// Inverse of [`decode`].
pub fn encode(text: &str, encoding: Encoding) -> Vec<u8> {
    match encoding {
        Encoding::Utf8 => text.as_bytes().to_vec(),
        Encoding::Utf8Bom => [&[0xEF, 0xBB, 0xBF][..], text.as_bytes()].concat(),
        Encoding::Utf16Le => encode_utf16(text, &[0xFF, 0xFE], u16::to_le_bytes),
        Encoding::Utf16Be => encode_utf16(text, &[0xFE, 0xFF], u16::to_be_bytes),
        Encoding::Legacy8Bit => text
            .chars()
            .map(|c| match u32::from(c) {
                v if v < 0x80 => v as u8,
                v if (LEGACY_BASE + 0x80..=LEGACY_BASE + 0xFF).contains(&v) => {
                    (v - LEGACY_BASE) as u8
                }
                _ => b'?',
            })
            .collect(),
    }
}

fn encode_utf16(text: &str, bom: &[u8], to_bytes: fn(u16) -> [u8; 2]) -> Vec<u8> {
    let mut out = bom.to_vec();
    out.extend(text.encode_utf16().flat_map(to_bytes));
    out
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

    /// Same inputs as the plugin's own `Config::parse` tests (em4-asi `config.rs`);
    /// `true` = accepted. Keep both lists in sync.
    const PLUGIN_PARITY: &[(&str, bool)] = &[
        ("", true),
        (
            "[main]\nenabled=1\nresx = 2560\nRESY=1080 ; wide\nWindowed=1\nkeepuiaspectratio=0\nBaseFOV = 120\n",
            true,
        ),
        ("[OTHER]\nResX=9\n[MAIN]\nResX=0\n", true),
        ("[MAIN]\nEnabled=0\nResX=banana\n", true),
        ("[MAIN]\nEnabled=2\n", false),
        ("[MAIN]\nWindowed=yes\n", false),
        ("[MAIN]\nKeepUIAspectRatio=-1\n", false),
        ("[MAIN]\nBaseFOV=10000\n", false),
        ("[MAIN]\nBaseFOV=9999\n", true),
        ("[MAIN]\nBaseFOV=-5\n", false),
        ("[MAIN]\nResX=1920\n", false),
        ("[MAIN]\nResX=0\nResY=1080\n", false),
        ("[MAIN]\nResX=319\nResY=768\n", false),
        ("[MAIN]\nResX=1024\nResY=199\n", false),
        ("[MAIN]\nResX=16385\nResY=768\n", false),
        ("[MAIN]\nResX=1920x\nResY=1080\n", false),
        ("[MAIN]\nResX=99999999999\nResY=1080\n", false),
        ("[MAIN]\nResX=320\nResY=200\n", true),
        ("[MAIN]\nResX=16384\nResY=16384\n", true),
        ("[MAIN]\nResX=0\nResY=0\n", true),
        // Inline comments: only after whitespace (or at the start of the value).
        ("[MAIN]\nResX=1920;x\nResY=1080\n", false),
        ("[MAIN]\nResX=1920 ; x\nResY=1080 # y\n", true),
        ("[MAIN]\nResX=1920\t;x\nResY=1080\n", true),
        // Last assignment wins; earlier garbage is irrelevant.
        ("[MAIN]\nEnabled=7\nEnabled=1\n", true),
        ("[MAIN]\nEnabled=1\nEnabled=7\n", false),
        // Header forms the plugin accepts.
        ("[MAIN] ; c\nEnabled=2\n", false),
        ("[ main ]\nEnabled=2\n", false),
        ("[MAIN\nEnabled=2\n", false),
        // Comment lines are never assignments.
        ("[MAIN]\n; Enabled=2\n# Enabled=2\n", true),
        // Plain integer forms of i32::from_str.
        ("[MAIN]\nResX=+1920\nResY=1080\n", true),
        ("[MAIN]\nResX=1 920\nResY=1080\n", false),
        ("[MAIN]\nEnabled=\n", false),
    ];

    #[test]
    fn accepts_exactly_what_the_plugin_accepts() {
        for (text, accepted) in PLUGIN_PARITY {
            assert_eq!(parse(text).is_ok(), *accepted, "input {text:?}");
        }
    }

    #[test]
    fn parity_values_match_the_plugin_for_valid_input() {
        let c = parse("[main]\nenabled=1\nresx = 2560\nRESY=1080 ; wide\nWindowed=1\nkeepuiaspectratio=0\nBaseFOV = 120\n").unwrap();
        assert_eq!((c.res_x, c.res_y), (2560, 1080));
        assert!(c.windowed && !c.keep_ui_aspect_ratio && c.enabled);
        assert_eq!(c.base_fov, 120);
        let off = parse("[MAIN]\nEnabled=0\nResX=banana\n").unwrap();
        assert!(!off.enabled);
        assert_eq!(off.res_x, 0);
    }

    #[test]
    fn validate_matches_plugin_ranges() {
        let base = WidescreenConfig::default();
        let fov = |f| WidescreenConfig {
            base_fov: f,
            ..base.clone()
        };
        assert!(validate(&fov(9999)).is_ok());
        assert!(validate(&fov(10000)).is_err());
    }

    #[test]
    fn replaces_garbage_values_wholesale_and_keeps_comments() {
        let src = "[MAIN]\nResX = 19 20 ; keep\nResY = x\nEnabled = 1 # on\n";
        let out = apply(src, &cfg());
        assert!(out.contains("ResX = 2560 ; keep\n"), "{out}");
        assert!(out.contains("ResY = 1080\n"));
        assert!(out.contains("Enabled = 0 # on\n"));
        assert_eq!(parse(&out).unwrap(), cfg());
    }

    #[test]
    fn decodes_all_supported_encodings() {
        let text = "[MAIN]\r\nResX=800\r\nResY=600\r\n";
        let utf16 = |bom: [u8; 2], f: fn(u16) -> [u8; 2]| {
            let mut v = bom.to_vec();
            v.extend(text.encode_utf16().flat_map(f));
            v
        };
        let cases = [
            (text.as_bytes().to_vec(), Encoding::Utf8),
            (
                [&[0xEF, 0xBB, 0xBF][..], text.as_bytes()].concat(),
                Encoding::Utf8Bom,
            ),
            (utf16([0xFF, 0xFE], u16::to_le_bytes), Encoding::Utf16Le),
            (utf16([0xFE, 0xFF], u16::to_be_bytes), Encoding::Utf16Be),
        ];
        for (bytes, encoding) in cases {
            let (decoded, enc) = decode(&bytes);
            assert_eq!(enc, encoding);
            assert_eq!(decoded, text);
            assert_eq!(parse(&decoded).unwrap().res_x, 800);
            assert_eq!(encode(&decoded, enc), bytes, "{encoding:?} roundtrip");
        }
    }

    #[test]
    fn rewriting_keeps_the_encoding() {
        for (bom, f) in [
            ([0xFFu8, 0xFE], u16::to_le_bytes as fn(u16) -> [u8; 2]),
            ([0xFE, 0xFF], u16::to_be_bytes),
        ] {
            let mut bytes = bom.to_vec();
            bytes.extend("[MAIN]\r\nResX=1\r\n; note\r\n".encode_utf16().flat_map(f));
            let (text, enc) = decode(&bytes);
            let out = encode(&apply(&text, &cfg()), enc);
            assert_eq!(&out[..2], &bom);
            let (back, enc2) = decode(&out);
            assert_eq!(enc2, enc);
            assert_eq!(parse(&back).unwrap(), cfg());
            assert!(back.contains("; note\r\n"));
        }
        // UTF-8 BOM survives too.
        let (text, enc) = decode(b"\xEF\xBB\xBF[MAIN]\nEnabled=1\n");
        assert!(encode(&apply(&text, &cfg()), enc).starts_with(&[0xEF, 0xBB, 0xBF]));
    }

    #[test]
    fn non_utf8_files_are_read_and_rewritten_byte_exact_outside_values() {
        let src =
            b"; K\xfchl\r\n[MAIN]\r\nEnabled = 1\r\nResX = 0\r\nResY = 0\r\n; \xe4\xf6\xfc\r\n";
        let (text, enc) = decode(src);
        assert_eq!(enc, Encoding::Legacy8Bit);
        assert_eq!(parse(&text).unwrap(), WidescreenConfig::default());
        assert_eq!(encode(&text, enc), src);
        let out = encode(&apply(&text, &cfg()), enc);
        assert!(out.starts_with(b"; K\xfchl\r\n[MAIN]\r\n"));
        assert!(out.windows(7).any(|w| w == b"; \xe4\xf6\xfc\r\n"));
        assert_eq!(parse(&decode(&out).0).unwrap(), cfg());
    }
}
