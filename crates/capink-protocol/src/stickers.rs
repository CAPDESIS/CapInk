//! Sticker pack manifest types.
//!
//! The product ships no sticker loader, manifest validator, or SVG
//! sanitizer (#213): these are plain serde data types only. The former
//! `validate_manifest` / `sanitize_svg` subsystems had no production
//! caller, so they were removed instead of being documented as live
//! controls.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StickerItem {
    pub id: String,
    pub title: String,
    pub path: String,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StickerManifest {
    pub manifest_version: u32,
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub license: String,
    pub tags: Vec<String>,
    pub items: Vec<StickerItem>,
}
