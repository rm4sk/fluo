//! Shared Fluo.Upscaler protocol. See docs/UPSCALER_IPC.md.
mod client;
pub use client::Client;
mod protocol;
pub use protocol::*;
