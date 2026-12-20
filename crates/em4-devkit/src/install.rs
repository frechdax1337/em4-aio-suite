//! Installing and removing the plugin file in a game folder, and finding a built plugin DLL.
//!
//! The plugin is a plain file, `<game>\scripts\em4-devkit.asi`, loaded by the suite's
//! `dinput8.dll` proxy (or another ASI loader). It stays inactive until it is switched on for a
//! game process (`EM4_DEVKIT=1`) or in `scripts\em4-devkit.ini`, so an installed plugin does not
//! change the game for anyone who starts it the normal way.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// File name of the plugin inside the game's `scripts` folder.
pub const PLUGIN_FILE: &str = "em4-devkit.asi";
/// File name of the DLL that `cargo build -p em4-devkit --lib --target i686-pc-windows-msvc`
/// produces.
pub const BUILT_DLL: &str = "em4devkit.dll";
/// Folder (inside `scripts`) where the plugin keeps its event file and staged scripts.
pub const WORK_DIR: &str = "em4-devkit";

/// `<game>\scripts\em4-devkit.asi`.
pub fn plugin_path(game_dir: &Path) -> PathBuf {
    game_dir.join("scripts").join(PLUGIN_FILE)
}

/// Is the plugin file present in `game_dir`?
pub fn is_installed(game_dir: &Path) -> bool {
    plugin_path(game_dir).is_file()
}

/// Is `bytes` a 32-bit x86 PE DLL (the only kind the game can load)?
pub fn is_x86_dll(bytes: &[u8]) -> bool {
    let Some(pe) = bytes
        .get(0x3C..0x40)
        .and_then(|b| b.try_into().ok())
        .map(u32::from_le_bytes)
    else {
        return false;
    };
    let pe = pe as usize;
    bytes.get(pe..pe + 4) == Some(b"PE\0\0")
        && bytes.get(pe + 4..pe + 6) == Some(&[0x4C, 0x01])
        && bytes
            .get(pe + 22..pe + 24)
            .is_some_and(|c| u16::from_le_bytes([c[0], c[1]]) & 0x2000 != 0)
}

/// Places where a built plugin DLL is looked for, relative to the folder of the running program:
/// next to it (a copy shipped with the tools), and the x86 release folder of the same cargo
/// target directory (a developer build: `target\release\x.exe` next to
/// `target\i686-pc-windows-msvc\release\em4devkit.dll`).
pub fn dll_candidates(program_dir: &Path) -> Vec<PathBuf> {
    let x86 = |up: &Path| {
        up.join("i686-pc-windows-msvc")
            .join("release")
            .join(BUILT_DLL)
    };
    let mut out = vec![program_dir.join(BUILT_DLL)];
    if let Some(parent) = program_dir.parent() {
        out.push(x86(parent));
        if let Some(grand) = parent.parent() {
            out.push(x86(grand));
        }
    }
    out
}

/// The first candidate of [`dll_candidates`] that is a usable x86 DLL. A host build also leaves
/// an x64 `em4devkit.dll` next to the programs; that one is skipped.
pub fn find_built_dll(program_dir: &Path) -> Option<PathBuf> {
    dll_candidates(program_dir)
        .into_iter()
        .find(|p| fs::read(p).is_ok_and(|b| is_x86_dll(&b)))
}

/// [`find_built_dll`] for the folder of the running program.
pub fn find_dll_near_program() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    find_built_dll(exe.parent()?)
}

/// Copies the DLL at `dll` to `<game>\scripts\em4-devkit.asi` and returns the target path.
pub fn install(game_dir: &Path, dll: &Path) -> io::Result<PathBuf> {
    let bytes = fs::read(dll)?;
    if !is_x86_dll(&bytes) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{} is not a 32-bit x86 DLL", dll.display()),
        ));
    }
    let target = plugin_path(game_dir);
    if let Some(dir) = target.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(&target, &bytes)?;
    Ok(target)
}

/// Removes `<game>\scripts\em4-devkit.asi`. Returns `false` if it was not there. The plugin's
/// log and work folder stay (they hold the last session's events).
pub fn uninstall(game_dir: &Path) -> io::Result<bool> {
    match fs::remove_file(plugin_path(game_dir)) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The smallest header `is_x86_dll` accepts: MZ stub, PE signature at 0x40, i386, DLL flag.
    fn fake_x86_dll() -> Vec<u8> {
        let mut b = vec![0u8; 0x80];
        b[0] = b'M';
        b[1] = b'Z';
        b[0x3C] = 0x40;
        b[0x40..0x44].copy_from_slice(b"PE\0\0");
        b[0x44..0x46].copy_from_slice(&[0x4C, 0x01]);
        b[0x40 + 22..0x40 + 24].copy_from_slice(&0x2102u16.to_le_bytes());
        b
    }

    #[test]
    fn recognises_x86_dlls_only() {
        assert!(is_x86_dll(&fake_x86_dll()));
        assert!(!is_x86_dll(b"MZ"));
        assert!(!is_x86_dll(&[0u8; 512]));
        let mut x64 = fake_x86_dll();
        x64[0x44..0x46].copy_from_slice(&[0x64, 0x86]);
        assert!(!is_x86_dll(&x64));
        let mut exe = fake_x86_dll();
        exe[0x40 + 22..0x40 + 24].copy_from_slice(&0x0102u16.to_le_bytes());
        assert!(!is_x86_dll(&exe), "an .exe is not a DLL");
    }

    #[test]
    fn candidates_cover_a_developer_build() {
        let dir = Path::new(r"C:\w\target\release");
        let c = dll_candidates(dir);
        assert_eq!(c[0], dir.join(BUILT_DLL));
        assert_eq!(
            c[1],
            Path::new(r"C:\w\target\i686-pc-windows-msvc\release").join(BUILT_DLL)
        );
    }

    #[test]
    fn install_and_uninstall() {
        let dir = std::env::temp_dir().join(format!("em4-devkit-install-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let game = dir.join("game");
        fs::create_dir_all(&game).unwrap();
        let good = dir.join(BUILT_DLL);
        fs::write(&good, fake_x86_dll()).unwrap();
        let bad = dir.join("x64.dll");
        fs::write(&bad, b"MZ nothing").unwrap();

        assert!(!is_installed(&game));
        assert!(install(&game, &bad).is_err());
        assert!(!is_installed(&game), "a rejected DLL leaves nothing behind");
        let target = install(&game, &good).unwrap();
        assert_eq!(target, plugin_path(&game));
        assert!(is_installed(&game));
        assert_eq!(find_built_dll(&dir), Some(good));
        assert!(uninstall(&game).unwrap());
        assert!(!uninstall(&game).unwrap());
        assert!(!is_installed(&game));
        let _ = fs::remove_dir_all(&dir);
    }
}
