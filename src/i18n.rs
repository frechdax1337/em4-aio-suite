//! English and German user-facing texts.

use std::env;
use std::path::Path;

use clap::ValueEnum;

use crate::patcher::{BackupStatus, Error, Inspection, PatchOutcome, UnpatchOutcome};
use crate::pe::PeFormat;

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Lang {
    #[value(name = "en")]
    En,
    #[value(name = "de")]
    De,
}

impl Lang {
    /// `EM4P_LANG`, then the usual POSIX locale variables; English otherwise.
    pub fn from_environment() -> Self {
        ["EM4P_LANG", "LC_ALL", "LC_MESSAGES", "LANG"]
            .iter()
            .filter_map(|var| env::var(var).ok())
            .find(|v| !v.is_empty())
            .map_or(Self::En, |v| Self::from_tag(&v))
    }

    fn from_tag(tag: &str) -> Self {
        if tag.to_ascii_lowercase().starts_with("de") {
            Self::De
        } else {
            Self::En
        }
    }
}

fn pick<'a>(lang: Lang, en: &'a str, de: &'a str) -> &'a str {
    match lang {
        Lang::En => en,
        Lang::De => de,
    }
}

pub fn patched(lang: Lang, path: &Path, outcome: &PatchOutcome) -> String {
    let p = path.display();
    match outcome {
        PatchOutcome::AlreadyPatched => match lang {
            Lang::En => format!("{p}: already patched, nothing to do"),
            Lang::De => format!("{p}: bereits gepatcht, nichts zu tun"),
        },
        PatchOutcome::WouldPatch => match lang {
            Lang::En => format!("{p}: would be patched (dry run, nothing written)"),
            Lang::De => format!("{p}: würde gepatcht (Testlauf, nichts geschrieben)"),
        },
        PatchOutcome::Patched { backup } => {
            let head = match lang {
                Lang::En => format!("{p}: patched, up to 4 GB of memory are usable now"),
                Lang::De => format!("{p}: gepatcht, bis zu 4 GB Speicher nutzbar"),
            };
            format!("{head}\n{}", backup_line(lang, backup))
        }
    }
}

fn backup_line(lang: Lang, status: &BackupStatus) -> String {
    match (status, lang) {
        (BackupStatus::Created(b), Lang::En) => format!("  backup created: {}", b.display()),
        (BackupStatus::Created(b), Lang::De) => format!("  Sicherung erstellt: {}", b.display()),
        (BackupStatus::AlreadyExists(b), Lang::En) => {
            format!("  existing backup kept: {}", b.display())
        }
        (BackupStatus::AlreadyExists(b), Lang::De) => {
            format!("  vorhandene Sicherung beibehalten: {}", b.display())
        }
        (BackupStatus::Skipped, Lang::En) => "  no backup (--no-backup)".into(),
        (BackupStatus::Skipped, Lang::De) => "  keine Sicherung (--no-backup)".into(),
    }
}

pub fn unpatched(lang: Lang, path: &Path, outcome: UnpatchOutcome) -> String {
    let p = path.display();
    match (outcome, lang) {
        (UnpatchOutcome::Unpatched, Lang::En) => format!("{p}: patch removed"),
        (UnpatchOutcome::Unpatched, Lang::De) => format!("{p}: Patch entfernt"),
        (UnpatchOutcome::NotPatched, Lang::En) => format!("{p}: was not patched"),
        (UnpatchOutcome::NotPatched, Lang::De) => format!("{p}: war nicht gepatcht"),
    }
}

pub fn restored(lang: Lang, path: &Path, backup: &Path) -> String {
    match lang {
        Lang::En => format!("{}: restored from {}", path.display(), backup.display()),
        Lang::De => format!(
            "{}: wiederhergestellt aus {}",
            path.display(),
            backup.display()
        ),
    }
}

pub fn inspection(lang: Lang, path: &Path, info: &Inspection) -> String {
    let yes = pick(lang, "yes", "ja");
    let no = pick(lang, "no", "nein");
    let flag = |b: bool| if b { yes } else { no };

    let kind = match (info.format, info.is_x86_32bit) {
        (PeFormat::Pe32, true) => "PE32 (x86)".to_owned(),
        (PeFormat::Pe32, false) => format!("PE32 (machine 0x{:04X})", info.machine),
        (PeFormat::Pe32Plus, _) => format!("PE32+ (machine 0x{:04X})", info.machine),
    };
    let checksum = if info.checksum_stored == 0 {
        pick(lang, "not set", "nicht gesetzt").to_owned()
    } else {
        let valid = info.checksum_stored == info.checksum_computed;
        format!(
            "0x{:08X} ({})",
            info.checksum_stored,
            pick(
                lang,
                if valid { "valid" } else { "mismatch" },
                if valid { "gültig" } else { "abweichend" }
            )
        )
    };
    let backup = info
        .backup
        .as_ref()
        .map_or_else(|| no.to_owned(), |b| b.display().to_string());

    match lang {
        Lang::En => format!(
            "{}\n  format:               {kind}\n  size:                 {} bytes\n  large address aware:  {}\n  checksum:             {checksum}\n  backup present:       {backup}",
            path.display(),
            info.size,
            flag(info.large_address_aware)
        ),
        Lang::De => format!(
            "{}\n  Format:               {kind}\n  Größe:                {} Bytes\n  Large Address Aware:  {}\n  Prüfsumme:            {checksum}\n  Sicherung vorhanden:  {backup}",
            path.display(),
            info.size,
            flag(info.large_address_aware)
        ),
    }
}

pub fn error(lang: Lang, err: &Error) -> String {
    match (err, lang) {
        (Error::Io { path, source }, Lang::En) => {
            format!("{}: I/O error: {source}", path.display())
        }
        (Error::Io { path, source }, Lang::De) => {
            format!(
                "{}: Ein-/Ausgabefehler: {source} (Schreibschutz? Spiel läuft noch? Als Administrator starten)",
                path.display()
            )
        }
        (Error::InvalidPe { path, reason }, Lang::En) => {
            format!(
                "{}: not a valid Windows executable ({reason})",
                path.display()
            )
        }
        (Error::InvalidPe { path, reason }, Lang::De) => {
            format!(
                "{}: keine gültige Windows-Programmdatei ({reason})",
                path.display()
            )
        }
        (Error::Not32BitX86(path), Lang::En) => {
            format!(
                "{}: not a 32-bit x86 executable, nothing to patch",
                path.display()
            )
        }
        (Error::Not32BitX86(path), Lang::De) => {
            format!(
                "{}: keine 32-Bit-x86-Programmdatei, nichts zu patchen",
                path.display()
            )
        }
        (Error::NoBackup(path), Lang::En) => {
            format!(
                "no backup found at {} (try the `unpatch` command instead)",
                path.display()
            )
        }
        (Error::NoBackup(path), Lang::De) => {
            format!(
                "keine Sicherung gefunden unter {} (stattdessen `unpatch` versuchen)",
                path.display()
            )
        }
    }
}

pub fn detect_none(lang: Lang) -> &'static str {
    pick(
        lang,
        "No Steam installation of Emergency 4 found. Pass the path to em4.exe explicitly.",
        "Keine Steam-Installation von Emergency 4 gefunden. Pfad zur em4.exe bitte direkt angeben.",
    )
}

pub fn detect_found(lang: Lang) -> &'static str {
    pick(lang, "Found:", "Gefunden:")
}

pub fn summary(lang: Lang, failed: usize) -> String {
    match lang {
        Lang::En => format!("{failed} file(s) failed"),
        Lang::De => format!("{failed} Datei(en) fehlgeschlagen"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_tags() {
        assert_eq!(Lang::from_tag("de_DE.UTF-8"), Lang::De);
        assert_eq!(Lang::from_tag("DE"), Lang::De);
        assert_eq!(Lang::from_tag("en_US"), Lang::En);
        assert_eq!(Lang::from_tag("C"), Lang::En);
    }
}
