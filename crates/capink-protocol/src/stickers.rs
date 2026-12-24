//! Sticker pack manifest types.
//!
//! The product ships no sticker loader, manifest validator, or SVG
//! sanitizer (#213): these are plain serde data types only. The former
//! `validate_manifest` / `sanitize_svg` subsystems had no production
//! caller, so they were removed instead of being documented as live
//! controls.

use serde::{Deserialize, Serialize};

/// Metadata describing a single sticker entry in a [`StickerManifest`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StickerItem {
    /// Stable identifier unique within the manifest.
    pub id: String,
    /// Human-readable display title.
    pub title: String,
    /// Relative path to the sticker asset inside the pack.
    pub path: String,
    /// Free-form search tags for categorizing the sticker.
    pub tags: Vec<String>,
}

/// Top-level manifest schema for a sticker pack archive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StickerManifest {
    /// Schema revision number for the manifest format.
    pub manifest_version: u32,
    /// Unique identifier for the sticker pack.
    pub id: String,
    /// Human-readable pack name.
    pub name: String,
    /// Semantic or display version string for the pack.
    pub version: String,
    /// Author or publisher name.
    pub author: String,
    /// License identifier covering the pack assets.
    pub license: String,
    /// Pack-level categorization tags.
    pub tags: Vec<String>,
    /// Sticker entries included in the pack.
    pub items: Vec<StickerItem>,
}
