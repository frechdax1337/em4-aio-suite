<img src="assets/logo.png" width="96" align="right" alt="EM4 AIO Suite logo">

# EM4 AIO Suite

Memory patch, widescreen fix and mod manager for **Emergency 4**: one small Windows app, nothing to download at run time.

[Download](https://github.com/frechdax1337/em4-aio-suite/releases) · [Deutsch](README.de.md)

<p align="center">
  <img src="docs/screenshots/memory-en.png" width="48%" alt="Memory patch">
  <img src="docs/screenshots/widescreen-en.png" width="48%" alt="Widescreen fix">
</p>
<p align="center">
  <img src="docs/screenshots/mods-en.png" width="48%" alt="Mod manager">
  <img src="docs/screenshots/setup-en.png" width="48%" alt="Setup">
</p>

## What it does

- **Memory patch**: lets the 32-bit game use 4 GB instead of 2 GB (fixes "out of memory" crashes). Writes a backup first.
- **Widescreen fix**: any or desktop resolution, windowed mode, correct field of view, centered menu and HUD.
- **Mod manager**: install mods from `.zip` / `.7z` / `.rar` or a folder, start the game with a mod, desktop shortcut per mod.
- **Updates**: the app checks GitHub releases and updates itself (SHA-256 verified).

## Install

Download `em4-aio-suite-<version>-setup.exe` from [Releases](https://github.com/frechdax1337/em4-aio-suite/releases) and run it.
No administrator rights needed; it adds a Start menu entry and can be uninstalled under *Installed apps*.
The ZIP next to it is a portable copy.

Start the suite and pick the game's `.exe` (or press *Detect* for Steam installs).

## Good to know

- **The memory patch does not work on the Steam exe.** Steam's copy protection makes the game quit after any change to the file,
  so the suite refuses it there. The widescreen fix and the mod manager work with Steam.
- Beta: the widescreen fix loads and patches the game, but how menu and HUD look on ultra-wide screens is not verified yet.
  Reports are welcome: [open an issue](https://github.com/frechdax1337/em4-aio-suite/issues).
- The programs are not code-signed, so Windows SmartScreen may warn when you run the setup.

A command line twin (`em4-suite-cli`), build instructions and technical notes are in [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md).

## Credits

Memory patch idea and original tool: [Sabrina Annabel Sandford](https://github.com/annabelsandford/em4_mem_patch).
The widescreen fix follows the design of [Simorss's Emergency 4 Widescreen Fix](https://github.com/Simorss/OldGamesFixes);
the plugin here is an independent Rust implementation without upstream code. ThirteenAG's Ultimate ASI Loader inspired the loader behaviour.

BSD 3-Clause, see [LICENSE](LICENSE).
