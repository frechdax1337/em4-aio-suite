# Development notes

Details that do not belong on the front page of the [README](../README.md).

## Build

Rust 1.85+ and the x86 target for the in-game plugin:

```powershell
rustup target add i686-pc-windows-msvc
cargo build --release --workspace     # target\release\em4-suite.exe, em4-suite-cli.exe
cargo test --workspace
scripts\build-installer.ps1           # dist\em4-aio-suite-v<version>-setup.exe
```

The setup (`em4-setup`) carries `em4-suite.exe` and `em4-suite-cli.exe` inside, so those are built first; the script does both
steps in order. A release tag must equal the crate version (the release workflow checks this): the program compares its own
version with the release tags.

The plugin crate `em4-asi` is compiled for `i686-pc-windows-msvc` by `em4-widescreen`'s build script
and embedded into the suite (set `EM4_ASI_DLL` to embed a prebuilt DLL instead).

## Workspace

| Crate | Purpose |
|---|---|
| `em4-core` | game install model, Steam detection, language, atomic file writes |
| `em4-memory` | PE parsing, Large Address Aware patch, backup/restore |
| `em4-asi` | the in-game widescreen plugin (x86 DLL, see its [README](../crates/em4-asi/README.md)) |
| `em4-widescreen` | installer and INI configuration for the plugin |
| `em4-mods` | mod install/uninstall/launch |
| `em4-install` | per-user installation: files, Start menu, uninstall entry, removal |
| `em4-update` | release check and verified download from GitHub |
| `em4-setup` | the installer / uninstaller / in-place updater (carries the program files) |
| `em4-suite` | the GUI and CLI |

## Features in detail

- **Memory patch:** keeps the PE checksum valid, writes an atomic, never-overwritten `<name>_backup.exe` first, can restore or
  unpatch. A separate *Back up exe only* function copies the executable without changing it.
- **Widescreen fix:** an in-process plugin (custom/desktop resolution, windowed mode, aspect-correct FOV, centered or stretched
  menu/HUD with matching mouse mapping). Installs as `dinput8.dll` (and loads other `scripts\*.asi`), or as
  `scripts\em4-widescreen.asi` next to a foreign ASI loader.
- **Mod manager:** installs from `.zip` / `.7z` / `.rar` or a folder (layout auto-detected, zip-slip safe, rollback on failure),
  starts the game with `-mod` (via `steam://run` for the Steam version so the argument is kept) and creates a desktop shortcut
  per mod (`.lnk`, or `.url` for Steam).

## Command line

`em4-suite-cli.exe`, with `--lang en|de` and `--game <exe or folder>`:

```powershell
em4-suite-cli status
em4-suite-cli memory patch            # also: info | backup | restore | unpatch | --dry-run | --no-backup
em4-suite-cli widescreen install
em4-suite-cli widescreen config --set ResX=2560 --set ResY=1440 --set Windowed=1
em4-suite-cli widescreen uninstall
em4-suite-cli mods install "C:\Downloads\SomeMod.zip"
em4-suite-cli mods launch SomeMod
em4-suite-cli mods shortcut SomeMod   # desktop shortcut
em4-suite-cli update check            # also: update install
```

## Updates

The **Update** tab checks the project's GitHub releases. By default the suite looks once a day when it starts (switch this off in
the tab) and asks before installing anything. An update is only downloaded when the release's `SHA256SUMS.txt` lists the file and
the hash matches; then the setup swaps the files in place and the suite restarts. Only a request to `api.github.com` is made,
with a generic user agent (`em4-aio-suite/<version>`), nothing about you or your games. A copy that was not installed with the
setup (portable ZIP) cannot replace itself and opens the release page instead.

The check protects against damaged downloads and wrong URLs; it does not protect against someone who can publish releases in the
project's GitHub repository, because the checksum comes from the same place. The setup and the programs are **not code-signed**,
so Windows SmartScreen may warn about an unknown publisher when you run a downloaded setup.

## Honest status

- Unit and integration tests cover all crates. The widescreen recogniser and patch plan were validated against a
  real Steam `Em4.exe`, and the plugin was smoke-tested in a scratch folder (it loads, recognises the engine, applies
  26 writes and the game then reports the requested resolution). **Rendering, menu/HUD centering and mouse hit-testing
  on ultra-wide screens still need a human with the full game.** Other executable builds are refused rather than guessed.
- The 7z/RAR path uses Windows' built-in `tar.exe`; only ZIP and corrupt-archive handling were exercised in tests.
- **The memory patch does not work on the Steam executable.** Steam wraps `Em4.exe` in a copy-protection stub that checks the
  file's header: any change, including the Large Address Aware flag, makes the game exit at once (verified: exit code 51).
  The suite detects the wrapper and refuses to patch it. The memory patch is for non-Steam executables (e.g. CD / DRM-free builds).
  The widescreen plugin does not touch the exe and works with the Steam version (it defers its patch until the wrapper has unpacked the code).
- The GUI was started and inspected, but not every button was clicked through.
