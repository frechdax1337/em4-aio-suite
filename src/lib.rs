//! EM4 Memory Patcher.
//!
//! Emergency 4 is a 32-bit Windows program. Unless its PE header carries the
//! `IMAGE_FILE_LARGE_ADDRESS_AWARE` flag, Windows limits it to 2 GB of virtual
//! address space (4 GB on 64-bit Windows once the flag is set). Running out of
//! that space is the classic cause of "out of memory" crashes with large
//! mods and maps. This crate sets (or clears) that flag safely.

pub mod checksum;
pub mod cli;
pub mod detect;
pub mod i18n;
pub mod patcher;
pub mod pe;

#[cfg(test)]
mod testutil;
