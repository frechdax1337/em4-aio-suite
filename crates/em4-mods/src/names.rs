//! Mod-name validation and archive path sanitising.

use std::path::PathBuf;

use crate::Error;

/// Characters Windows does not allow in a file name component.
const INVALID_CHARS: &[char] = &['<', '>', ':', '"', '|', '?', '*', '/', '\\'];

/// Longest mod folder name accepted (Windows component limit).
const MAX_NAME_LEN: usize = 255;

/// Device names Windows reserves, with or without an extension.
const RESERVED: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$", "COM1", "COM2", "COM3", "COM4", "COM5",
    "COM6", "COM7", "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8",
    "LPT9",
];

fn is_reserved(component: &str) -> bool {
    let stem = component.split('.').next().unwrap_or(component);
    RESERVED.iter().any(|r| stem.eq_ignore_ascii_case(r))
}

/// Checks that `name` is usable as a single folder name below `Mods`.
///
/// Rejects empty names, `.`/`..`, hidden (dot-prefixed) names, path separators,
/// characters Windows forbids, reserved device names and trailing dots/spaces.
pub fn validate_name(name: &str) -> Result<(), Error> {
    let bad = || Error::InvalidName(name.to_owned());
    if name.is_empty() || name.len() > MAX_NAME_LEN || name.starts_with('.') {
        return Err(bad());
    }
    if name.ends_with('.') || name.ends_with(' ') || name.starts_with(' ') {
        return Err(bad());
    }
    if name
        .chars()
        .any(|c| c.is_control() || INVALID_CHARS.contains(&c))
    {
        return Err(bad());
    }
    if is_reserved(name) {
        return Err(bad());
    }
    Ok(())
}

/// Makes one archive path component safe to create on Windows.
fn sanitize_component(component: &str) -> String {
    let replaced: String = component
        .chars()
        .map(|c| {
            if c.is_control() || INVALID_CHARS.contains(&c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = replaced.trim_end_matches(['.', ' ']);
    let mut out = if trimmed.is_empty() {
        "_".to_owned()
    } else {
        trimmed.to_owned()
    };
    if is_reserved(&out) {
        out.insert(0, '_');
    }
    out
}

/// Turns a raw archive entry name into a safe relative path.
///
/// Backslashes count as separators, `.` and empty components are dropped, and
/// every component is sanitised. Absolute paths, drive prefixes and `..` are
/// errors (zip-slip). `Ok(None)` means the entry names the archive root itself.
pub fn safe_relative_path(raw: &str) -> Result<Option<PathBuf>, String> {
    let normalized = raw.replace('\\', "/");
    if normalized.starts_with('/') {
        return Err(format!("absolute path `{raw}`"));
    }
    let mut out = PathBuf::new();
    for (index, part) in normalized.split('/').enumerate() {
        match part {
            "" | "." => {}
            ".." => return Err(format!("path escapes the target folder: `{raw}`")),
            _ => {
                if index == 0 && has_drive_prefix(part) {
                    return Err(format!("drive-qualified path `{raw}`"));
                }
                out.push(sanitize_component(part));
            }
        }
    }
    Ok(if out.as_os_str().is_empty() {
        None
    } else {
        Some(out)
    })
}

fn has_drive_prefix(component: &str) -> bool {
    let mut chars = component.chars();
    matches!((chars.next(), chars.next()), (Some(c), Some(':')) if c.is_ascii_alphabetic())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_ordinary_names() {
        for name in [
            "MyMod",
            "My Mod 2.0",
            "Mod_v1-final",
            "Ümläut",
            "COM10",
            "a.b",
        ] {
            assert!(validate_name(name).is_ok(), "{name}");
        }
    }

    #[test]
    fn rejects_bad_names() {
        let long = "x".repeat(300);
        for name in [
            "", ".", "..", ".hidden", "a/b", "a\\b", "../x", "C:", "a:b", "a<b", "a>b", "a\"b",
            "a|b", "a?b", "a*b", "CON", "con", "NUL.txt", "Com1", "lpt9.x", "trail.", "trail ",
            " lead", "ctl\u{1}", &long,
        ] {
            assert!(
                matches!(validate_name(name), Err(Error::InvalidName(_))),
                "{name:?} should be rejected"
            );
        }
    }

    #[test]
    fn normalises_separators_and_dots() {
        let p = safe_relative_path("a\\b//./c.txt").unwrap().unwrap();
        assert_eq!(p, PathBuf::from("a").join("b").join("c.txt"));
        assert_eq!(safe_relative_path("./").unwrap(), None);
        assert_eq!(safe_relative_path("").unwrap(), None);
    }

    #[test]
    fn rejects_escapes() {
        for raw in [
            "../evil",
            "a/../../evil",
            "a\\..\\..\\evil",
            "/abs",
            "\\abs",
            "\\\\server\\share\\x",
            "C:/x",
            "c:\\x",
            "C:evil",
        ] {
            assert!(safe_relative_path(raw).is_err(), "{raw}");
        }
    }

    #[test]
    fn sanitises_components() {
        let p = safe_relative_path("a?b/NUL/x.\u{2}y/end. ")
            .unwrap()
            .unwrap();
        assert_eq!(
            p,
            PathBuf::from("a_b").join("_NUL").join("x._y").join("end")
        );
        // A colon deeper in the path cannot form a drive prefix or stream name.
        let p = safe_relative_path("a/file.txt:stream").unwrap().unwrap();
        assert_eq!(p, PathBuf::from("a").join("file.txt_stream"));
    }
}
