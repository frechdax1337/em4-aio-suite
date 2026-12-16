//! A small log in `%TEMP%`, because silent and update runs have no window to say what happened.

use std::fs::OpenOptions;
use std::io::Write;

const FILE_NAME: &str = "em4-aio-suite-setup.log";
const MAX_BYTES: u64 = 64 * 1024;

pub fn line(text: &str) {
    let path = std::env::temp_dir().join(FILE_NAME);
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX_BYTES) {
        let _ = std::fs::remove_file(&path);
    }
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{text}");
    }
}
