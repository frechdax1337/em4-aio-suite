# em4-asi

In-process widescreen support for **Emergency 4 (Vision 7.1 engine, 32-bit)**, shipped as one
x86 DLL that runs either as a `dinput8.dll` proxy (with a small ASI loader) or as a plain ASI
plugin. It is a from-scratch Rust re-implementation of what the community
*Emergency 4 Widescreen Fix* by **Simorss** does (`OldGamesFixes/Emergency4`, no licence). The
suite does **not** download that fix; no upstream code or text is copied. The byte signatures are
facts about the game's compiled code and were re-derived and re-verified against the real
executable. Thanks to Simorss for the design that made this possible, and to ThirteenAG's
*Ultimate ASI Loader* for the `dinput8.dll` + `InitializeASI` convention this plugin follows
(nothing of it is bundled).

## What it does

All changes are made **in memory**; the game EXE and `em4.cfg` are never written.

* custom resolution (`ResX`/`ResY`; both `0` = desktop mode of the monitor under the mouse at start)
* windowed / fullscreen
* horizontal FOV correction that keeps the vertical FOV (`BaseFOV` can override the focal value)
* menu/HUD either **centred with the original 1024x768 proportions** (`KeepUIAspectRatio=1`) or
  stretched, with matching drawing, hit-testing, mouse mapping and clipping

## Modes (chosen by the DLL's own file name)

| file name | mode | behaviour |
|---|---|---|
| `dinput8.dll` | **proxy** | exports `DirectInput8Create` (+ `DllCanUnloadNow`, `DllGetClassObject`, `DllRegisterServer`, `DllUnregisterServer`, `GetdfDIJoystick`) forwarding to the system `dinput8.dll` (SysWOW64, loaded lazily); patches the game at `DLL_PROCESS_ATTACH`; loads `scripts\*.asi` and `plugins\*.asi` on the first `DirectInput8Create` call |
| anything else, e.g. `scripts\em4-widescreen.asi` | **ASI** | for users who already have a foreign ASI loader as `dinput8.dll`; the patch runs when the loader calls the exported `InitializeASI` |

Exports of the DLL: `DirectInput8Create`, `DllCanUnloadNow`, `DllGetClassObject`,
`DllRegisterServer`, `DllUnregisterServer`, `GetdfDIJoystick`, `InitializeASI` (plus `DllMain`).
Rust already emits the undecorated names for these `extern "system"` functions on i686; a test
(`tests/dll_exports.rs`, `EM4_ASI_DLL=<path>`) parses the PE export table to prove it.

### Install layout

```text
<game folder>\Em4.exe
<game folder>\dinput8.dll                          proxy mode (this DLL)
<game folder>\scripts\em4-widescreen.ini         settings (proxy mode)
<game folder>\scripts\em4-widescreen.log         written by the plugin
<game folder>\scripts\*.asi, plugins\*.asi         other ASI plugins, loaded by the proxy
```

ASI mode: the same names, `em4-widescreen.ini` / `em4-widescreen.log`, in the folder that
contains the `.asi` (the installer puts it into `scripts\`, so installer and plugin agree). The
names deliberately differ from the upstream fix's `Emergency4.WidescreenFix.*` so the two never
share files. The proxy skips `em4-widescreen.asi` and `Emergency4.WidescreenFix.asi` (the feature is
embedded) and logs that; other plugins load in case-insensitive name order, per folder (`scripts`,
then `plugins`), and a failing `LoadLibrary` is logged with the Windows error code.
If the INI is *missing*, defaults apply (enabled, desktop resolution, fullscreen, centred UI); an
INI that exists but cannot be read, or holds an invalid value, stops initialisation (logged).
Requires Windows 10 or newer (the Rust standard library imports `bcryptprimitives` /
`WaitOnAddress`).

### INI (`[MAIN]`)

| key | default | meaning |
|---|---|---|
| `Enabled` | `1` | `0` = leave the game untouched |
| `ResX`, `ResY` | `0` | both `0` = desktop resolution of the monitor under the mouse; otherwise both within `320..16384` x `200..16384` |
| `Windowed` | `0` | `1` windowed, `0` fullscreen (forces the engine's `r_fullscreen`) |
| `KeepUIAspectRatio` | `1` | `1` centred 4:3 menu/HUD, `0` stretched |
| `BaseFOV` | `0` | `0` keep the config's focal value (aspect-corrected); `1..9999` explicit 4:3 focal baseline (a focal parameter, **not** degrees) |

Any invalid value (non-integer, out of range, only one of ResX/ResY) aborts initialisation *before*
any write; the reason is in the log. Inline comments (`; ...` after whitespace) are accepted.
Restart the game after editing.

## Timing: the Steam executable is encrypted

The Steam release of `Em4.exe` (the one the suite targets) is wrapped by a copy-protection stub:
on disk the `.text` section is encrypted (entropy ~8.0), the stub decrypts it when the entry
point runs. A `DllMain` patch therefore cannot see any code. The plugin handles this:

1. At attach (proxy) / `InitializeASI` (ASI) it tries to recognise the code. If it is plain
   (GOG, unwrapped, or already unpacked) it patches immediately.
2. If the recogniser fails **and** the code section looks encrypted, it routes up to three
   C-runtime start-up imports of the main module (`msvcr71!__set_app_type`, `__getmainargs`,
   `_initterm`; IAT slots only) through shims. The first call happens on the main thread, after
   the wrapper unpacked the code, outside the loader lock and *before* the CRT runs the static
   initialisers that construct the CVars. The shims put the original imports back, retry
   recognition/patching once, and forward the call.

So the CVar hooks always catch the engine's config load. If a start is late (e.g. a foreign loader
calls `InitializeASI` after start-up), already constructed CVars are forced directly.

Under the loader lock only memory scans, `VirtualProtect`, file I/O and a display-mode query are
done; third-party plugins are loaded later, in `DirectInput8Create`.

Failure behaviour: recognition, planning and configuration errors are logged and leave the game
untouched. Panics are **not** contained: the embedded build uses `panic = "abort"` (workspace
release default; build with `CARGO_PROFILE_RELEASE_PANIC=abort`), so a bug that panics ends the
process. The hot paths (hook wrappers, CRT shims) are written without indexing, `unwrap` or
overflow-prone arithmetic.

Before it does anything observable the plugin identifies the host: the main module must import
`vBase71.dll` and a `VisRenderer_cl` method from `vision71.dll` (import names survive the
copy-protection wrapper, so both the encrypted and an unpacked executable pass). In any other
process it stays silent: no log, no `scripts` folder, no mutex, no hooks, no plugin loading. A
disabled INI (`Enabled = 0`) likewise touches nothing (no log is written or truncated). The log is
only opened once this copy will act, after a per-process named mutex was claimed (so a second
copy, e.g. proxy plus an `.asi`, neither patches twice nor truncates the first copy's log). The DLL
is pinned before any shim or detour can point into it, and the deferred-start shims restore an
import slot only if it still holds the plugin's own shim.

## Design

Pure core (compiles/tests on any host) + runtime (`#[cfg(all(windows, target_arch = "x86"))]`).

| module | role |
|---|---|
| `image` | read-only mapped PE32 view (file-mapped like the loader, or a live snapshot): sections, import names, entropy |
| `pattern` | wildcard signatures restricted to executable sections; "exactly one hit" rule |
| `recognize` | builds a `Layout` of every address needed, or says what failed and why |
| `geometry`, `enforce` | aspect / focal / UI-canvas maths; which CVar value is forced |
| `stubs`, `plan` | machine-code byte builders and the byte-exact `Plan` (`Write{rva, expected, replacement}` + gateways) |
| `txn` | all-or-nothing application through the `MemoryWriter` trait |
| `config` | INI parsing and validation |
| `rt::*` | snapshot, `LiveModule` (VirtualProtect/FlushInstructionCache), hook wrappers, CRT trigger, display query, loader, exports, `DllMain` |

### What is recognised (and why those bytes)

Recognition is by structure, not file name or hash, and requires **original** constants (a changed
executable is refused rather than patched twice):

* camera: `push 4/3f` in front of the imported `PerspectiveToAngles@VisRenderer_cl` call - the
  only place the world aspect lives; also yields the `r_fov` value address.
* GUI: the root-element constructor (outer clip `1024x768`, `SetPosition(0,0)` call), the four
  GUI converters (`fld [screen]; fmul x; fmul [1/canvas]` and the inverse) which share the
  `r_xres`/`r_yres` globals, the SSE mouse mapper, and every reader of the shared `1/768` constant.
* CVars: static initialisers of `r_xres`, `r_yres`, `r_fov` (name string + object address must
  match the GUI/camera operands), the integer CVar constructor's setter, the family of five typed
  setters (frames `0x60`x2, `0x20`x2, `0xA0`, common `test [this+6],1` body) and the
  `r_fullscreen` boolean CVar and its setter. Ambiguous or missing anchors refuse.

### The plan

* camera aspect immediate := `width/height`
* write order is by dependency, not address (`plan::Stage`): constants and stub bodies, then
  operand switches, then the call redirect, and the five detours last;
* five setters: `jmp` into `extern "fastcall"` wrappers (`thiscall` with one stack argument is
  binary-identical to `fastcall(this, edx, arg)`); the replaced first instruction
  (`mov eax, fs:[0]`, 6 position-independent bytes) is copied into a gateway that jumps back.
  After a successful assignment the wrapper forces float/int/bool views of `r_xres`, `r_yres`,
  `r_fullscreen` and the corrected focal for `r_fov` (the string view is left alone, so the
  engine's own config writer keeps the user's values). Only the outermost nested setter call
  enforces, so the focal correction cannot be applied twice.
* centred UI: canvas/mouse/root-clip constants become `res/scale` with
  `scale = min(w/1024, h/768)`, `1/width` is rewritten in place, `1/height` (shared with unrelated
  code) gets a private copy in a `0xCC` alignment gap and all GUI readers are repointed, and the
  root `SetPosition` call is redirected through two chained stubs (in other `0xCC` gaps) that
  overwrite its stacked `x`/`y` arguments with the centring offset.
* Machine code is emitted as plain byte vectors in `stubs` (five instruction shapes) instead of
  `global_asm!`/naked functions: no assembler dependency, stable Rust, and the displacements are
  unit-tested by decoding them again.

Application (`txn::apply`): expected bytes are compared with live memory first; page protections
for all ranges are lifted before the first write; any failing write or cache flush rolls back all
bytes; protections are restored (a restore failure is only a warning); overlapping writes are
rejected when the plan is built. The runtime allocates the gateway block, makes it RX, pins the
module and publishes the policy before the first detour is written.

### Already patched / modified executables

Recognition demands the original values. An executable (or process) that was already patched by
another tool - or by this plugin - is **refused cleanly** (`camera aspect ... is X instead of 4:3:
the executable was already modified`); nothing is written. Earlier on-disk patches must be
restored first. (Upstream additionally "normalises" some older patches; we deliberately do not.)

## Building

```text
CARGO_PROFILE_RELEASE_PANIC=abort cargo build -p em4-asi --release --target i686-pc-windows-msvc
```

The VC++ runtime should be linked statically so the DLL has no dependency beyond Windows itself
(`kernel32`, `user32`, `ntdll`, ...): build with `RUSTFLAGS="-C target-feature=+crt-static"`
(e.g. a root `.cargo/config.toml` entry for `[target.i686-pc-windows-msvc]`). Without it the DLL
needs `VCRUNTIME140.dll` and the UCRT forwarders.

## Validation

Automated (`cargo test -p em4-asi`; also green natively with `--target i686-pc-windows-msvc`):

* unit tests: INI validation, geometry (UI centred/undistorted on 21:9, 5:4, 4:3; vertical FOV
  preserved), enforcement policy, stub encodings, wildcard patterns;
* `tests/synthetic.rs`: a hand-assembled PE32 containing every anchor shape (no game files
  needed): recognition, plan contents, transactional apply, rollback at **every** write index,
  flush/unprotect/restore failures, live-byte mismatch, overlap rejection, dependency write order,
  host identification, byte-flip refusal in
  every anchor family, ambiguity, encrypted code, already-patched refusal;
* `tests/real_exe.rs`: the same against the real executable (`EM4_TEST_EXE`, default Steam path),
  skipped when absent (also: positive host identification of the real, encrypted executable and
  rejection of the game's helper DLLs). The Steam file is encrypted, so recognition tests need an unpacked image
  (`EM4_TEST_EXE_UNPACKED`, e.g. a memory dump written back into a copy of the PE); with the
  encrypted file the test asserts the clean "encrypted or packed" refusal. Run with `--nocapture`
  for the recognised layout and each plan listing;
* `tests/dll_exports.rs` (`EM4_ASI_DLL`): export table contains the required undecorated names.

Runtime smoke (scratch copy of the game without `Data`, never the real folder): proxy mode on the
wrapped Steam executable deferred, recognised and applied 26 writes; the game's own log then
reported `Setting screen mode to x:2560 / y:1080` windowed, and reading the process memory showed
`r_xres/r_yres/r_fullscreen/aspect/GUI canvas` as planned and `r_fov` scaled
(`350 * 4/3 / (2560/1080) = 196.875`). ASI mode (a copy loaded by the proxy's plugin loader) and
the late-start path were exercised the same way, as were invalid-INI and stretched-UI runs. The
game then exits with an access violation in its own font loading because `Data` is missing; the
unpatched game does exactly the same.

### Not validated (needs a human with the full game)

* actual rendering: that the picture, menu and HUD look right and the mouse hits what is drawn on
  real ultra-wide / odd resolutions (the sign and offsets of the root translation follow the
  upstream design; they were verified in the planner, not visually);
* behaviour across game builds other than the one Steam executable (sha256 `dc33176d...b9a879`);
  other builds that differ in these code shapes are refused, not guessed;
* other ASI loaders' timing in ASI mode beyond the generic late-start path;
* long gameplay sessions (e.g. menus that re-assign CVars at runtime) and monitor changes after
  start (resolution is fixed for the process lifetime).
