//! LCU filesystem-only discovery, loopback-only TLS REST/WAMP workers,
//! rune page syncing, and UX lifecycle safety guards.

pub mod client;
pub mod discovery;
pub mod live_game;
pub mod safety;
pub mod tls;

pub use client::{install_panic_ux_restore_hook, LcuHandle, WakeupCallback};
pub use discovery::{discover_lockfile, read_lockfile_from_path};
