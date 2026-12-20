//! In-process runtime (32-bit Windows, inside `Em4.exe`).
//!
//! | module | role |
//! |---|---|
//! | `entry` | `DllMain`, `InitializeASI`; decides whether the plugin acts at all |
//! | `state` | the one global state: settings, paths, event store, event file |
//! | `mem` | safe reads, protected writes |
//! | `game` | resolves and validates every engine address and export |
//! | `hooks` | main-loop call, logger output, CINT message callback |
//! | `jobs` | queue of requests that must run on the main thread |
//! | `cint` | `G__calc` and the reflection walk for the API dump |
//! | `pipe` | the named pipe server and request dispatch |
//! | `diag` | the plugin's own diagnostics log |

mod cint;
mod diag;
mod entry;
mod game;
mod hooks;
mod jobs;
mod mem;
mod pipe;
mod state;
