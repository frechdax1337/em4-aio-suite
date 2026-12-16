# EM4 AIO Suite

[Deutsch](README.de.md)

All-in-one tool for **Emergency 4** (Steam, CD, Deluxe, 911: First Responders) with a plain Windows
UI (standard controls, no theming) and a command-line twin. Everything is implemented in Rust;
nothing is downloaded at run time.

| Feature | What it does |
|---|---|
| **Memory patch** | Sets the *Large Address Aware* flag so the 32-bit game can use up to 4 GB instead of 2 GB (fixes "out of memory" crashes). **Not for the Steam exe** (copy-protection wrapper, see below); it is refused there. Keeps the PE checksum valid, writes an atomic never-overwritten `<name>_backup.exe` first, can restore or unpatch. |
| **Widescreen fix** | Our own in-process plugin: custom/desktop resolution, windowed mode, aspect-correct FOV, centered or stretched menu/HUD with matching mouse mapping. Installs as `dinput8.dll` (and loads other `scripts\*.asi`), or as `scripts\em4-widescreen.asi` next to a foreign ASI loader. Settings are edited in the UI. |
| **Mod manager** | Install mods from `.zip` / `.7z` / `.rar` or a folder (layout auto-detected, zip-slip safe, rollback on failure), list, uninstall, start the game with `-mod` (via `steam://run` for the Steam version so the argument is kept) and create a desktop shortcut per mod (`.lnk`, or `.url` for Steam). |

## Use

Download the ZIP from [Releases](https://github.com/frechdax1337/em4-aio-suite/releases), unpack it and
start `em4-suite.exe`. Pick the game's `.exe` (or press *Detect* for Steam installs). If the game lives in
`Program Files`, use *Restart as administrator*.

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
```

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

## Credits

The memory-patch idea and the original tool: [Sabrina Annabel Sandford](https://github.com/annabelsandford/em4_mem_patch).
The widescreen fix design (what to correct in the engine) follows
[Simorss's Emergency 4 Widescreen Fix](https://github.com/Simorss/OldGamesFixes); our plugin is an independent
Rust implementation, no upstream code or binaries are included. ThirteenAG's Ultimate ASI Loader inspired the loader behaviour.

## License

BSD 3-Clause, see [LICENSE](LICENSE).
