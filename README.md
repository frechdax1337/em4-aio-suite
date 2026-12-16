# EM4 AIO Suite

<img src="assets/logo.png" width="96" align="right" alt="EM4 AIO Suite logo">

[Deutsch](README.de.md)

All-in-one tool for **Emergency 4** (Steam, CD, Deluxe, 911: First Responders) with a plain Windows
UI (standard controls, no theming) and a command-line twin. Everything is implemented in Rust;
nothing is downloaded at run time.

| Feature | What it does |
|---|---|
| **Memory patch** | Sets the *Large Address Aware* flag so the 32-bit game can use up to 4 GB instead of 2 GB (fixes "out of memory" crashes). **Not for the Steam exe** (copy-protection wrapper, see below); it is refused there. Keeps the PE checksum valid, writes an atomic never-overwritten `<name>_backup.exe` first, can restore or unpatch. |
| **Widescreen fix** | Our own in-process plugin: custom/desktop resolution, windowed mode, aspect-correct FOV, centered or stretched menu/HUD with matching mouse mapping. Installs as `dinput8.dll` (and loads other `scripts\*.asi`), or as `scripts\em4-widescreen.asi` next to a foreign ASI loader. Settings are edited in the UI. |
| **Mod manager** | Install mods from `.zip` / `.7z` / `.rar` or a folder (layout auto-detected, zip-slip safe, rollback on failure), list, uninstall, start the game with `-mod` (via `steam://run` for the Steam version so the argument is kept) and create a desktop shortcut per mod (`.lnk`, or `.url` for Steam). |

## Install and use

Download `em4-aio-suite-<version>-setup.exe` from [Releases](https://github.com/frechdax1337/em4-aio-suite/releases)
and run it. The setup installs for the current user only (no administrator rights, default folder
`%LOCALAPPDATA%\Programs\EM4 AIO Suite`), adds a **Start menu** entry (optionally a Desktop shortcut) and registers the
suite in Windows' *Installed apps*, where it can be uninstalled. The ZIP next to it is a portable copy.

Start the suite, pick the game's `.exe` (or press *Detect* for Steam installs). If the game lives in
`Program Files`, use *Restart as administrator*.

### Updates

The **Update** tab shows the installed version and checks the project's GitHub releases. By default the suite looks once a
day when it starts (switch this off in the tab) and asks before installing anything. An update is only downloaded when the
release's `SHA256SUMS.txt` lists the file and the hash matches; then the setup swaps the files in place and the suite restarts.
Only a request to `api.github.com` is made, with a generic user agent (`em4-aio-suite/<version>`), nothing about you or your games.
A copy that was not installed with the setup (portable ZIP) cannot replace itself and opens the release page instead.
`em4-suite-cli update check` / `update install` do the same on the command line.

CLI (`em4-suite-cli.exe`, `--lang en|de`, `--game <exe or folder>`):

```powershell
em4-suite-cli status
em4-suite-cli memory patch            # also: info | restore | unpatch | --dry-run | --no-backup
em4-suite-cli widescreen install
em4-suite-cli widescreen config --set ResX=2560 --set ResY=1440 --set Windowed=1
em4-suite-cli widescreen uninstall
em4-suite-cli mods install "C:\Downloads\SomeMod.zip"
em4-suite-cli mods launch SomeMod
em4-suite-cli mods shortcut SomeMod   # desktop shortcut
```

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
| `em4-asi` | the in-game widescreen plugin (x86 DLL, see its [README](crates/em4-asi/README.md)) |
| `em4-widescreen` | installer and INI configuration for the plugin |
| `em4-mods` | mod install/uninstall/launch |
| `em4-install` | per-user installation: files, Start menu, uninstall entry, removal |
| `em4-update` | release check and verified download from GitHub |
| `em4-setup` | the installer / uninstaller / in-place updater (carries the program files) |
| `em4-suite` | the GUI and CLI |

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
- The setup and the programs are **not code-signed**, so Windows SmartScreen may warn about an unknown publisher when you run a downloaded setup.
  The update check protects against damaged downloads and wrong URLs; it does not protect against someone who can publish releases in the
  project's GitHub repository, because the checksum comes from the same place.

## Credits

The memory-patch idea and the original tool: [Sabrina Annabel Sandford](https://github.com/annabelsandford/em4_mem_patch).
The widescreen fix design (what to correct in the engine) follows
[Simorss's Emergency 4 Widescreen Fix](https://github.com/Simorss/OldGamesFixes); our plugin is an independent
Rust implementation, no upstream code or binaries are included. ThirteenAG's Ultimate ASI Loader inspired the loader behaviour.

## License

BSD 3-Clause, see [LICENSE](LICENSE).
