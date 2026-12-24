#![forbid(unsafe_code)]
#![deny(missing_docs)]
//! CapInk control and sync protocols:
//! - OSC 1.0 UDP commands (`/capink/*`)
//! - JSON-RPC bridge for Stream Deck & Bitfocus Companion
//! - LAN Mobile Companion 120Hz stroke packets (Android / iPadOS Apple Pencil)
//! - Sticker pack manifest types (no loader shipped, #213)

/// JSON-RPC / remote control command and response types.
pub mod control;
/// OSC 1.0 UDP packet parser, encoder, and command mapper.
pub mod osc;
/// Plain serde manifest types for sticker packs (no loader shipped).
pub mod stickers;

pub use control::{ControlRequest, ControlResponse, MobileStrokePacket, RemoteCommand};
pub use osc::{MAX_OSC_PACKET_BYTES, OscArg, OscError, OscMessage};
pub use stickers::{StickerItem, StickerManifest};
