//! Where things go.

use std::path::{Path, PathBuf};

use em4_core::folders;

use crate::{Error, PRODUCT};

/// `%LOCALAPPDATA%\Programs\EM4 AIO Suite`.
pub fn default_install_dir() -> Option<PathBuf> {
    folders::local_app_data().map(|base| base.join("Programs").join(PRODUCT))
}

/// All folders an installation touches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Locations {
    pub install_dir: PathBuf,
    /// The Start menu folder that holds our shortcut (created on install).
    pub start_menu_dir: PathBuf,
    /// The Desktop, for the optional shortcut.
    pub desktop_dir: Option<PathBuf>,
}

impl Locations {
    /// The current user's locations, installing into `install_dir` (default folder if `None`).
    pub fn for_current_user(install_dir: Option<PathBuf>) -> Result<Self, Error> {
        let install_dir = match install_dir {
            Some(dir) => dir,
            None => default_install_dir().ok_or(Error::NoFolder("local application data"))?,
        };
        let programs = folders::programs().ok_or(Error::NoFolder("Start menu"))?;
        Ok(Locations {
            install_dir,
            start_menu_dir: programs.join(PRODUCT),
            desktop_dir: folders::desktop(),
        })
    }

    pub fn gui_exe(&self) -> PathBuf {
        self.install_dir.join(crate::GUI_EXE)
    }

    pub fn setup_exe(&self) -> PathBuf {
        self.install_dir.join(crate::SETUP_EXE)
    }

    pub fn start_menu_link(&self) -> PathBuf {
        self.start_menu_dir.join(format!("{PRODUCT}.lnk"))
    }

    pub fn desktop_link(&self) -> Option<PathBuf> {
        self.desktop_dir
            .as_ref()
            .map(|dir| dir.join(format!("{PRODUCT}.lnk")))
    }
}

/// Does `a` name the same folder as `b`? (Case-insensitive, ignores a trailing separator.)
pub fn same_folder(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| {
        let canonical = p.canonicalize().unwrap_or_else(|_| p.to_owned());
        canonical
            .to_string_lossy()
            .trim_start_matches(r"\\?\")
            .trim_end_matches(['\\', '/'])
            .to_lowercase()
    };
    norm(a) == norm(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_folder_is_below_programs() {
        let dir = default_install_dir().unwrap();
        assert!(dir.ends_with(Path::new("Programs").join(PRODUCT)));
    }

    #[test]
    fn locations_name_their_files() {
        let loc = Locations {
            install_dir: PathBuf::from("C:\\x\\App"),
            start_menu_dir: PathBuf::from("C:\\menu\\EM4 AIO Suite"),
            desktop_dir: Some(PathBuf::from("C:\\desk")),
        };
        assert_eq!(loc.gui_exe(), PathBuf::from("C:\\x\\App\\em4-suite.exe"));
        assert_eq!(loc.setup_exe(), PathBuf::from("C:\\x\\App\\em4-setup.exe"));
        assert_eq!(
            loc.start_menu_link(),
            PathBuf::from("C:\\menu\\EM4 AIO Suite\\EM4 AIO Suite.lnk")
        );
        assert_eq!(
            loc.desktop_link(),
            Some(PathBuf::from("C:\\desk\\EM4 AIO Suite.lnk"))
        );
    }

    #[test]
    fn folder_comparison_ignores_case_and_trailing_separator() {
        let dir = tempfile::tempdir().unwrap();
        let upper = PathBuf::from(dir.path().to_string_lossy().to_uppercase());
        let with_slash = PathBuf::from(format!("{}\\", dir.path().display()));
        assert!(same_folder(dir.path(), &with_slash));
        assert!(same_folder(dir.path(), &upper));
        assert!(!same_folder(
            dir.path(),
            Path::new("C:\\definitely\\elsewhere")
        ));
    }
}
