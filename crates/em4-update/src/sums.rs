//! `SHA256SUMS` files and hashing.

use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use sha2::{Digest, Sha256};

/// The SHA-256 (lowercase hex) listed for `file_name`, if any.
///
/// Accepts the `sha256sum` layout: `<64 hex digits>`, whitespace, an optional `*`
/// (binary mode marker), then the file name.
pub fn find_hash(sums: &str, file_name: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let (hash, rest) = line.trim().split_once(char::is_whitespace)?;
        let name = rest.trim_start().trim_start_matches('*');
        let valid = hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit());
        (valid && name == file_name).then(|| hash.to_ascii_lowercase())
    })
}

/// SHA-256 of a file as lowercase hex.
pub fn sha256_file(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hex(&hasher.finalize()))
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const HASH: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    #[test]
    fn finds_the_right_line() {
        let other = "0".repeat(64);
        let sums = format!("{other}  a.zip\r\n{HASH}  b-setup.exe\n\n");
        assert_eq!(find_hash(&sums, "b-setup.exe").as_deref(), Some(HASH));
        assert_eq!(find_hash(&sums, "a.zip").as_deref(), Some(other.as_str()));
        assert_eq!(find_hash(&sums, "c.exe"), None);
    }

    #[test]
    fn understands_binary_marker_and_uppercase() {
        let sums = format!("{} *b-setup.exe", HASH.to_ascii_uppercase());
        assert_eq!(find_hash(&sums, "b-setup.exe").as_deref(), Some(HASH));
    }

    #[test]
    fn rejects_malformed_lines_and_partial_names() {
        assert_eq!(find_hash("abc  b-setup.exe", "b-setup.exe"), None);
        assert_eq!(
            find_hash(&format!("{HASH}  xb-setup.exe"), "b-setup.exe"),
            None
        );
        assert_eq!(find_hash(HASH, "b-setup.exe"), None);
        let bad = format!("{}zz  b-setup.exe", &HASH[..62]);
        assert_eq!(find_hash(&bad, "b-setup.exe"), None);
    }

    #[test]
    fn hashes_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("abc.txt");
        std::fs::write(&path, b"abc").unwrap();
        assert_eq!(sha256_file(&path).unwrap(), HASH);
    }
}
