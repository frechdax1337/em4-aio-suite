//! UI language selection (English / German).

use std::env;
use std::str::FromStr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Lang {
    #[default]
    En,
    De,
}

impl Lang {
    /// `EM4P_LANG`, then the POSIX locale variables, then (on Windows) the
    /// user's UI language; English otherwise.
    pub fn from_environment() -> Self {
        ["EM4P_LANG", "LC_ALL", "LC_MESSAGES", "LANG"]
            .iter()
            .filter_map(|var| env::var(var).ok())
            .find(|v| !v.is_empty())
            .map(|v| Self::from_tag(&v))
            .or_else(system_ui_language)
            .unwrap_or(Self::En)
    }

    pub fn from_tag(tag: &str) -> Self {
        if tag.to_ascii_lowercase().starts_with("de") {
            Self::De
        } else {
            Self::En
        }
    }
}

impl FromStr for Lang {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_ascii_lowercase().as_str() {
            "en" => Ok(Self::En),
            "de" => Ok(Self::De),
            other => Err(format!("unknown language `{other}` (use `en` or `de`)")),
        }
    }
}

#[cfg(windows)]
fn system_ui_language() -> Option<Lang> {
    // SAFETY: GetUserDefaultUILanguage takes no arguments and has no failure mode we rely on.
    let id = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() };
    const LANG_GERMAN: u16 = 0x07;
    Some(if id & 0x3FF == LANG_GERMAN {
        Lang::De
    } else {
        Lang::En
    })
}

#[cfg(not(windows))]
fn system_ui_language() -> Option<Lang> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_and_parsing() {
        assert_eq!(Lang::from_tag("de_DE.UTF-8"), Lang::De);
        assert_eq!(Lang::from_tag("en_US"), Lang::En);
        assert_eq!("DE".parse::<Lang>(), Ok(Lang::De));
        assert!("fr".parse::<Lang>().is_err());
    }
}
