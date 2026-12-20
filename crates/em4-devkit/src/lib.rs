//! Emergency 4 developer bridge ("EM4 Modkit" devkit, stages D1-D4).
//!
//! One crate, two artefacts:
//!
//! * the **plugin** (`em4devkit.dll`, installed as `scripts\em4-devkit.asi`), loaded into
//!   `Em4.exe` 1.3f by the suite's `dinput8.dll` proxy. It stays silent unless it is switched
//!   on explicitly (environment variable `EM4_DEVKIT=1` or `Enabled = 1` in
//!   `scripts\em4-devkit.ini`). Switched on, it
//!   - copies every engine log line and every CINT script error (with process, file and
//!     line) into memory and `scripts\em4-devkit\events.jsonl` (D1, "ears"),
//!   - optionally suppresses the blocking "Script Error" message box (test mode),
//!   - serves a local named pipe (`\\.\pipe\em4-devkit`) that runs console commands,
//!     CINT expressions and scripts on the game's main thread (D2, "mouth"),
//!   - dumps objects, the script API (CINT reflection) and screenshots (D3, "eyes");
//! * the **client** `em4-devkit.exe`: talks to the pipe, starts the game for unattended test
//!   runs and writes a report (D4).
//!
//! Layering:
//!
//! | module | role |
//! |---|---|
//! | [`protocol`] | JSON-lines wire format shared by plugin and client |
//! | [`logstore`], [`cinterr`] | log ring buffer with waiting, assembly of CINT error fragments |
//! | [`gvalue`] | decoding of CINT's 32-byte `G__value` |
//! | [`scripts`] | generated EM4 scripts (object dump) and the parser for their output |
//! | [`text`] | Windows-1252 decoding of engine strings |
//! | [`config`] | INI / environment switches |
//! | [`install`] | plugin file in the game folder, finding a built plugin DLL |
//! | [`engine`] | the `Em4.exe` 1.3f addresses and the bytes expected there |
//! | [`client`], [`testrun`] (Windows) | pipe client, game launcher and scenario runner |
//! | `rt` (x86 Windows only) | hooks, main-thread job queue, pipe server, exports |

pub mod cinterr;
pub mod config;
pub mod engine;
pub mod gvalue;
pub mod install;
pub mod logstore;
pub mod protocol;
pub mod scripts;
pub mod text;

#[cfg(windows)]
pub mod client;
#[cfg(windows)]
pub mod testrun;

#[cfg(all(windows, target_arch = "x86"))]
mod rt;
