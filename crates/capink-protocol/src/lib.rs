#![forbid(unsafe_code)]
//! CapInk control and sync protocols:
//! - OSC 1.0 UDP commands (`/capink/*`)
//! - JSON-RPC bridge for Stream Deck & Bitfocus Companion
//! - LAN Mobile Companion 120Hz stroke packets (Android / iPadOS Apple Pencil)
//! - Sticker pack `manifest.json` validation & strict SVG XSS sanitizer

pub mod control;
pub mod osc;
pub mod stickers;

pub use control::{
    ControlRequest, ControlResponse, MobileStrokePacket, PairingChallenge, RemoteCommand,
};
pub use osc::{MAX_OSC_PACKET_BYTES, OscArg, OscError, OscMessage};
pub use stickers::{
    StickerItem, StickerManifest, StickerPackError, sanitize_svg, validate_manifest,
};
