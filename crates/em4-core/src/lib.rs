//! Shared building blocks of the EM4 AIO suite.

pub mod detect;
pub mod folders;
pub mod fsutil;
pub mod game;
pub mod lang;
pub mod shortcut;

pub use game::{GameError, GameInstall};
pub use lang::Lang;
