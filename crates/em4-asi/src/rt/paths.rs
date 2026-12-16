//! Which role this DLL plays and where its INI / log live.

use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use windows_sys::Win32::Foundation::HMODULE;
use windows_sys::Win32::System::LibraryLoader::GetModuleFileNameW;

/// Name the proxy role is selected by.
const PROXY_NAME: &str = "dinput8";
/// Directory (beside the game) that holds INI and log in proxy mode.
const SCRIPTS: &str = "scripts";
/// INI/log base name in EVERY mode. It deliberately differs from the upstream
/// fix's `Emergency4.WidescreenFix.*` so the two can never share files.
const BASE_NAME: &str = "em4-widescreen";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Installed as `dinput8.dll`: forwards DirectInput and loads `*.asi`.
    Proxy,
    /// Any other file name: a plain ASI plugin loaded by someone else.
    Asi,
}

#[derive(Debug, Clone)]
pub struct Paths {
    pub mode: Mode,
    pub module: PathBuf,
    pub dir: PathBuf,
    pub ini: PathBuf,
    pub log: PathBuf,
}

pub fn path_of_module(module: HMODULE) -> Option<PathBuf> {
    let mut buf = vec![0u16; 32768];
    // SAFETY: `buf` is a valid writable buffer of the stated length.
    let n = unsafe { GetModuleFileNameW(module, buf.as_mut_ptr(), buf.len() as u32) } as usize;
    (n > 0 && n < buf.len()).then(|| PathBuf::from(OsString::from_wide(&buf[..n])))
}

pub fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain(Some(0)).collect()
}

impl Paths {
    pub fn for_module(module: HMODULE) -> Option<Paths> {
        let path = path_of_module(module)?;
        let dir = path.parent()?.to_path_buf();
        let stem = path.file_stem()?.to_string_lossy().to_ascii_lowercase();
        // Proxy mode keeps its files in `scripts\` beside the game; an ASI lives
        // in `scripts\` already (the installer puts it there) and keeps them
        // in its own folder. Either way the names are the same.
        let (mode, home) = if stem == PROXY_NAME {
            (Mode::Proxy, dir.join(SCRIPTS))
        } else {
            (Mode::Asi, dir.clone())
        };
        let ini = home.join(format!("{BASE_NAME}.ini"));
        let log = home.join(format!("{BASE_NAME}.log"));
        Some(Paths {
            mode,
            module: path,
            dir,
            ini,
            log,
        })
    }
}
