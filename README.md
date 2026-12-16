# EM4 Memory Patcher (Rust)

[Deutsch](README.de.md)

A clean, dependency-light reimplementation of [annabelsandford/em4_mem_patch](https://github.com/annabelsandford/em4_mem_patch)
as a single static command-line tool. It removes the 2 GB address-space ceiling that makes
**Emergency 4** (`em4.exe`, `Em4Deluxe.exe`) crash with "out of memory" on big maps and mods.

## How it works

Emergency 4 is a 32-bit program. Without the `IMAGE_FILE_LARGE_ADDRESS_AWARE` flag in its PE
header, Windows gives it 2 GB of address space; with the flag, up to 4 GB on 64-bit Windows.
`em4p` sets exactly that one flag (a single bit in the COFF `Characteristics` field) and, if the
file carries a PE checksum, recomputes it. Nothing else in the file is touched. The unit tests
assert this byte-for-byte.

Safety properties:

- A backup `<name>_backup.exe` is created first and **never overwritten**, so re-patching cannot
  destroy your original.
- Writes are atomic (temp file + rename); a failure never leaves a half-written executable.
- Idempotent: patching an already patched file is a no-op.
- Refuses anything that is not a valid 32-bit x86 PE file.
- `--dry-run` shows what would happen.

## Usage

```powershell
em4p detect                                     # find Steam installs of Emergency 4
em4p info    "D:\Games\Emergency 4\em4.exe"     # show patch status
em4p patch   "D:\Games\Emergency 4\em4.exe" "D:\Games\Emergency 4\Em4Deluxe.exe"
em4p restore "D:\Games\Emergency 4\em4.exe"     # put the backup back
em4p unpatch "D:\Games\Emergency 4\em4.exe"     # clear the flag in place, no backup needed
```

Add `--lang de` (or `en`) for German/English output; by default it follows `EM4P_LANG` / `LANG`.
If writing fails, close the game and run the tool as administrator when the game lives in
`Program Files`.

## Build

```powershell
cargo build --release      # target\release\em4p.exe
cargo test
```

Requires Rust 1.85+. The only runtime dependency is `clap`.

## What differs from the original

- **Different mechanism.** The original `mempatch.c` writes `3 GB` to a fixed offset of the
  optional header. For PE32 files that offset (`0x34`) is the reserved `Win32VersionValue` field,
  not a memory limit, and for PE32+ it overlaps the subsystem version. The documented way to
  lift the limit is the Large Address Aware flag, which is what this tool sets.
- **No GUI, no bundled executables.** The original ships `EM4P.exe` (a .NET GUI) plus the
  `em4.st` / `911.st` binaries; its "overhaul" of the game executable and the Steam/version
  choice are not reproduced here, because there is no source for them in that repository. This
  tool patches your own executable in place and needs no per-version data.
- Support for any number of files per call, localization (en/de), tests and CI.

Credit for the idea and the original tool goes to Sabrina Annabel Sandford.

## License

BSD 3-Clause, same as the original. See [LICENSE](LICENSE).
