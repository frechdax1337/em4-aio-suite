//! In-process runtime for the 32-bit game: everything that needs the Win32 API
//! or real addresses. The pure core in the parent crate decides *what* to
//! patch; this layer only snapshots the module, applies the plan, owns the
//! hook entry points and implements the loader/proxy exports.
//!
//! Safety convention: each `unsafe` block states the invariant it relies on.

mod bootstrap;
mod display;
mod entry;
mod hooks;
mod loader;
mod log;
mod memory;
mod paths;
mod proxy;
mod snapshot;
mod trigger;
