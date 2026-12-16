//! Finds Steam installations of Emergency 4 so users need not browse for them.

use std::env;
use std::path::{Path, PathBuf};

const GAME_DIRS: &[&str] = &["EMERGENCY 4 Deluxe", "Emergency 4"];
const EXECUTABLES: &[&str] = &["em4.exe", "Em4Deluxe.exe"];

/// All existing Emergency 4 executables found in Steam libraries.
pub fn find_executables() -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = Vec::new();
    for library in steam_libraries() {
        for exe in candidates(&library) {
            if exe.is_file() && !found.iter().any(|f| same_file(f, &exe)) {
                found.push(exe);
            }
        }
    }
    found
}

fn candidates(library: &Path) -> impl Iterator<Item = PathBuf> + '_ {
    let common = library.join("steamapps").join("common");
    GAME_DIRS.iter().flat_map(move |dir| {
        let dir = common.join(dir);
        EXECUTABLES.iter().map(move |exe| dir.join(exe))
    })
}

fn steam_libraries() -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = ["ProgramFiles(x86)", "ProgramFiles"]
        .iter()
        .filter_map(env::var_os)
        .map(|base| PathBuf::from(base).join("Steam"))
        .collect();
    roots.push(PathBuf::from(r"C:\Program Files (x86)\Steam"));

    let mut libraries = roots.clone();
    for root in &roots {
        let vdf = root.join("steamapps").join("libraryfolders.vdf");
        if let Ok(text) = std::fs::read_to_string(vdf) {
            libraries.extend(parse_library_folders(&text));
        }
    }
    libraries.dedup();
    libraries
}

/// Extracts the `"path"` entries from Steam's `libraryfolders.vdf`.
pub fn parse_library_folders(vdf: &str) -> Vec<PathBuf> {
    vdf.lines()
        .filter_map(|line| {
            let mut tokens = quoted_tokens(line);
            let key = tokens.next()?;
            let value = tokens.next()?;
            key.eq_ignore_ascii_case("path")
                .then(|| PathBuf::from(value.replace("\\\\", "\\")))
        })
        .collect()
}

fn quoted_tokens(line: &str) -> impl Iterator<Item = &str> {
    // Splitting on `"` puts the quoted strings at the odd positions.
    line.split('"').skip(1).step_by(2)
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_libraryfolders_vdf() {
        let vdf = r#"
"libraryfolders"
{
	"0"
	{
		"path"		"C:\\Program Files (x86)\\Steam"
		"label"		""
	}
	"1"
	{
		"path"		"D:\\SteamLibrary"
	}
}"#;
        assert_eq!(
            parse_library_folders(vdf),
            vec![
                PathBuf::from(r"C:\Program Files (x86)\Steam"),
                PathBuf::from(r"D:\SteamLibrary")
            ]
        );
    }

    #[test]
    fn ignores_unrelated_lines() {
        assert!(parse_library_folders("\"label\"\t\"path\"\n{\n}").is_empty());
    }

    #[test]
    fn candidate_paths_are_built_per_library() {
        let all: Vec<_> = candidates(Path::new("D:/Lib")).collect();
        assert_eq!(all.len(), GAME_DIRS.len() * EXECUTABLES.len());
        assert!(all.contains(&PathBuf::from(
            "D:/Lib/steamapps/common/EMERGENCY 4 Deluxe/em4.exe"
        )));
    }
}
