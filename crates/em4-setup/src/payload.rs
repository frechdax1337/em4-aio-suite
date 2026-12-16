//! The program files carried inside the setup.

use std::io::{Cursor, Read};

use em4_install::{CLI_EXE, GUI_EXE, PayloadFile};

static PAYLOAD_ZIP: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/payload.zip"));

/// Largest single file we are willing to unpack.
const MAX_FILE_BYTES: u64 = 256 * 1024 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub enum PayloadError {
    /// The setup was built without the program files.
    Missing,
    Corrupt(String),
}

/// Unpacks the embedded program files.
pub fn load() -> Result<Vec<PayloadFile>, PayloadError> {
    load_from(PAYLOAD_ZIP)
}

pub fn load_from(zip_bytes: &[u8]) -> Result<Vec<PayloadFile>, PayloadError> {
    let corrupt = |e: &dyn std::fmt::Display| PayloadError::Corrupt(e.to_string());
    let mut archive = zip::ZipArchive::new(Cursor::new(zip_bytes)).map_err(|e| corrupt(&e))?;
    let mut files = Vec::new();
    for index in 0..archive.len() {
        let entry = archive.by_index(index).map_err(|e| corrupt(&e))?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().to_owned();
        let mut data = Vec::new();
        entry
            .take(MAX_FILE_BYTES)
            .read_to_end(&mut data)
            .map_err(|e| corrupt(&e))?;
        files.push(PayloadFile { name, data });
    }
    let has = |wanted: &str| files.iter().any(|f| f.name == wanted && !f.data.is_empty());
    if has(GUI_EXE) && has(CLI_EXE) {
        Ok(files)
    } else {
        Err(PayloadError::Missing)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, data) in files {
            writer
                .start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            writer.write_all(data).unwrap();
        }
        writer.finish().unwrap().into_inner()
    }

    #[test]
    fn unpacks_a_complete_payload() {
        let zip = zip_of(&[(GUI_EXE, b"gui"), (CLI_EXE, b"cli"), ("LICENSE", b"text")]);
        let files = load_from(&zip).unwrap();
        assert_eq!(files.len(), 3);
        assert_eq!(files[0].name, GUI_EXE);
        assert_eq!(files[0].data, b"gui");
    }

    #[test]
    fn an_incomplete_payload_counts_as_missing() {
        let missing = |files: &[(&str, &[u8])]| load_from(&zip_of(files)).unwrap_err();
        assert_eq!(missing(&[]), PayloadError::Missing);
        assert_eq!(missing(&[(GUI_EXE, b"gui")]), PayloadError::Missing);
        assert_eq!(
            missing(&[(GUI_EXE, b""), (CLI_EXE, b"cli")]),
            PayloadError::Missing
        );
    }

    #[test]
    fn garbage_is_corrupt() {
        assert!(matches!(
            load_from(b"not a zip"),
            Err(PayloadError::Corrupt(_))
        ));
    }
}
