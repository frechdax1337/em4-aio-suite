//! The install manifest: a record of what this suite put into the game folder.
//!
//! Stored as simple `key=value` lines in `scripts/.em4suite-widescreen.manifest`:
//!
//! ```text
//! em4-widescreen-manifest=1
//! version=0.2.0
//! loader=1
//! loader_sha256=<hex of the dinput8.dll we installed>
//! file=dinput8.dll
//! ```
//!
//! `loader=1` means the suite installed `dinput8.dll`. The recorded hash lets us
//! notice if the user replaced it later, in which case we must not touch it.
//! While an update is in flight the manifest lists *both* the old and the new
//! hash (one `loader_sha256` line each), so a crash between the manifest write and
//! the loader swap can never make our own loader look foreign.

use std::fs;
use std::path::PathBuf;

use em4_core::GameInstall;

use crate::Error;

pub const FILE_NAME: &str = ".em4suite-widescreen.manifest";
const HEADER_KEY: &str = "em4-widescreen-manifest";
const FORMAT_VERSION: &str = "1";

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Manifest {
    /// Release version that was installed.
    pub version: String,
    /// SHA-256 (lowercase hex) of every `dinput8.dll` this suite may have put in
    /// place (two entries only while an update is in flight); empty = none.
    pub loader_sha256: Vec<String>,
    /// Files installed, relative to the game folder with `/` separators.
    pub files: Vec<String>,
}

pub fn path(game: &GameInstall) -> PathBuf {
    game.scripts_dir().join(FILE_NAME)
}

impl Manifest {
    /// True if `hash` (lowercase hex) is one of the loaders this suite installed.
    pub fn owns_loader(&self, hash: &str) -> bool {
        self.loader_sha256.iter().any(|h| h == hash)
    }

    pub fn serialize(&self) -> String {
        let mut out = format!("{HEADER_KEY}={FORMAT_VERSION}\nversion={}\n", self.version);
        if !self.loader_sha256.is_empty() {
            out.push_str("loader=1\n");
            for hash in &self.loader_sha256 {
                out.push_str(&format!("loader_sha256={hash}\n"));
            }
        }
        for file in &self.files {
            out.push_str(&format!("file={file}\n"));
        }
        out
    }

    /// Lenient parser: unknown lines are ignored; `None` if it is not a manifest.
    pub fn parse(text: &str) -> Option<Manifest> {
        let mut manifest = Manifest::default();
        let mut loader_flag = false;
        let mut header = false;
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = value.trim();
            match key.trim() {
                HEADER_KEY => header = value == FORMAT_VERSION,
                "version" => manifest.version = value.to_owned(),
                "loader" => loader_flag = value == "1",
                "loader_sha256" if !value.is_empty() => {
                    manifest.loader_sha256.push(value.to_ascii_lowercase());
                }
                "file" if !value.is_empty() => manifest.files.push(value.to_owned()),
                _ => {}
            }
        }
        if !loader_flag {
            manifest.loader_sha256.clear();
        }
        header.then_some(manifest)
    }
}

/// Reads the manifest; `None` if absent or unreadable/unrecognised.
pub fn read(game: &GameInstall) -> Option<Manifest> {
    let text = fs::read_to_string(path(game)).ok()?;
    Manifest::parse(&text)
}

/// Writes the manifest atomically.
pub fn write(game: &GameInstall, manifest: &Manifest) -> Result<(), Error> {
    let path = path(game);
    em4_core::fsutil::write_atomic(&path, manifest.serialize().as_bytes())
        .map_err(|source| Error::Io { path, source })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_with_loader() {
        let m = Manifest {
            version: "1.0".into(),
            loader_sha256: vec!["ab12".into(), "cd34".into()],
            files: vec!["dinput8.dll".into(), "scripts/x.asi".into()],
        };
        assert_eq!(Manifest::parse(&m.serialize()), Some(m));
    }

    #[test]
    fn roundtrip_without_loader() {
        let m = Manifest {
            version: "1.0".into(),
            loader_sha256: vec![],
            files: vec!["scripts/x.asi".into()],
        };
        let text = m.serialize();
        assert!(!text.contains("loader"));
        assert_eq!(Manifest::parse(&text), Some(m));
    }

    #[test]
    fn loader_requires_flag_and_hash() {
        let head = "em4-widescreen-manifest=1\nversion=1\n";
        assert_eq!(
            Manifest::parse(&format!("{head}loader=1\n"))
                .unwrap()
                .loader_sha256,
            Vec::<String>::new()
        );
        assert_eq!(
            Manifest::parse(&format!("{head}loader_sha256=ab\n"))
                .unwrap()
                .loader_sha256,
            Vec::<String>::new()
        );
    }

    #[test]
    fn rejects_foreign_text_and_tolerates_crlf() {
        assert_eq!(Manifest::parse("hello"), None);
        let m = Manifest::parse("em4-widescreen-manifest=1\r\nloader=1\r\nloader_sha256=AB\r\n");
        let m = m.unwrap();
        assert_eq!(m.loader_sha256, ["ab"]);
        assert!(m.owns_loader("ab") && !m.owns_loader("cd"));
    }
}
