//! Emergency 4 widescreen plugin: pure recognition/planning core plus, on
//! 32-bit Windows, the in-process runtime (dinput8.dll proxy / ASI plugin).
//!
//! The crate re-implements, from scratch, what the community "Emergency 4
//! Widescreen Fix" (Simorss) does; see the README for credits and design.
//!
//! Layering:
//!
//! | module | role |
//! |---|---|
//! | [`image`], [`pattern`] | read-only mapped PE view, wildcard signatures |
//! | [`recognize`] | finds every engine anchor, refuses on any doubt |
//! | [`geometry`], [`enforce`] | aspect / focal / UI-canvas maths, CVar policy |
//! | [`stubs`], [`plan`] | machine-code builders, byte-exact patch plan |
//! | [`txn`] | all-or-nothing application through [`txn::MemoryWriter`] |
//! | [`config`] | INI parsing and validation |
//! | `rt` (x86 Windows only) | snapshot, hooks, loader, exports, `DllMain` |

pub mod config;
pub mod enforce;
pub mod error;
pub mod geometry;
pub mod image;
pub mod pattern;
pub mod plan;
pub mod recognize;
pub mod stubs;
pub mod txn;

#[cfg(all(windows, target_arch = "x86"))]
mod rt;
