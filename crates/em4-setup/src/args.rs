//! Command line of the setup program.

use std::path::PathBuf;

use em4_core::Lang;
use em4_install::flags;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mode {
    /// The wizard (or a silent install with `--silent`).
    Install,
    /// Silent in-place update, started by the suite itself.
    Update,
    Uninstall,
    /// Second stage of the uninstaller, running from a temporary copy; carries the install folder.
    UninstallStage2(PathBuf),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Args {
    pub mode: Mode,
    pub silent: bool,
    pub dir: Option<PathBuf>,
    pub desktop_shortcut: bool,
    pub wait_pid: Option<u32>,
    pub restart: bool,
    pub lang: Option<Lang>,
}

impl Args {
    pub fn parse<I, S>(args: I) -> Result<Args, String>
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let mut out = Args {
            mode: Mode::Install,
            silent: false,
            dir: None,
            desktop_shortcut: false,
            wait_pid: None,
            restart: false,
            lang: None,
        };
        let mut args = args.into_iter().map(Into::into);
        while let Some(arg) = args.next() {
            let mut value = |name: &str| {
                args.next()
                    .filter(|v| !v.is_empty())
                    .ok_or_else(|| format!("{name} needs a value"))
            };
            match arg.as_str() {
                flags::UPDATE => out.mode = Mode::Update,
                flags::UNINSTALL => out.mode = Mode::Uninstall,
                flags::UNINSTALL_STAGE2 => {
                    out.mode =
                        Mode::UninstallStage2(PathBuf::from(value(flags::UNINSTALL_STAGE2)?));
                }
                flags::SILENT => out.silent = true,
                flags::RESTART => out.restart = true,
                flags::DESKTOP_SHORTCUT => out.desktop_shortcut = true,
                flags::DIR => out.dir = Some(PathBuf::from(value(flags::DIR)?)),
                flags::WAIT_PID => {
                    let text = value(flags::WAIT_PID)?;
                    out.wait_pid = Some(text.parse().map_err(|_| {
                        format!("{} needs a number, got {text:?}", flags::WAIT_PID)
                    })?);
                }
                "--lang" => {
                    let text = value("--lang")?;
                    out.lang = Some(
                        text.parse()
                            .map_err(|_| format!("unknown language {text:?}"))?,
                    );
                }
                other => return Err(format!("unknown option {other:?}")),
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Args, String> {
        Args::parse(args.iter().copied())
    }

    #[test]
    fn no_arguments_means_the_wizard() {
        let args = parse(&[]).unwrap();
        assert_eq!(args.mode, Mode::Install);
        assert!(!args.silent && args.dir.is_none() && args.wait_pid.is_none());
    }

    #[test]
    fn the_flags_the_suite_uses_are_understood() {
        // exactly what em4_install::spawn_update passes
        let args = parse(&[flags::UPDATE, flags::WAIT_PID, "4242", flags::RESTART]).unwrap();
        assert_eq!(args.mode, Mode::Update);
        assert_eq!(args.wait_pid, Some(4242));
        assert!(args.restart);
    }

    #[test]
    fn registry_uninstall_commands_are_understood() {
        // QuietUninstallString and UninstallString as written by em4-install
        let quiet = parse(&[flags::UNINSTALL, flags::SILENT]).unwrap();
        assert_eq!(quiet.mode, Mode::Uninstall);
        assert!(quiet.silent);
        assert_eq!(parse(&[flags::UNINSTALL]).unwrap().mode, Mode::Uninstall);
    }

    #[test]
    fn install_options() {
        let args = parse(&[
            flags::SILENT,
            flags::DIR,
            "C:\\Apps\\EM4",
            flags::DESKTOP_SHORTCUT,
            "--lang",
            "de",
        ])
        .unwrap();
        assert!(args.silent && args.desktop_shortcut);
        assert_eq!(args.dir, Some(PathBuf::from("C:\\Apps\\EM4")));
        assert_eq!(args.lang, Some(Lang::De));
    }

    #[test]
    fn stage_two_carries_the_folder() {
        let args = parse(&[flags::UNINSTALL_STAGE2, "C:\\x", flags::SILENT]).unwrap();
        assert_eq!(args.mode, Mode::UninstallStage2(PathBuf::from("C:\\x")));
    }

    #[test]
    fn bad_input_is_reported() {
        assert!(parse(&["--nope"]).is_err());
        assert!(parse(&[flags::DIR]).is_err());
        assert!(parse(&[flags::WAIT_PID, "abc"]).is_err());
        assert!(parse(&["--lang", "xx"]).is_err());
    }
}
