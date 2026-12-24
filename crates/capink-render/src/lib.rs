#![deny(missing_docs)]

//! CapInk Rendering Crate:
//! - Incremental 256×256 dirty-tile premultiplied BGRA8/RGBA8 software renderer (`software`)
//! - Windows GPU Direct2D 1.1 + Direct3D 11 + DirectComposition swapchain backend (`windows_d2d`)
//! - Crisp PNG export (`png`)

/// Shared surface trait, errors, contrast helpers, and scene policy palettes.
pub mod scene;
/// Cross-platform 256×256 dirty-tile software renderer and PNG encoder.
pub mod software;
/// Windows Direct2D 1.1 + Direct3D 11 + DirectComposition rendering surface.
#[cfg(target_os = "windows")]
pub mod windows_d2d;

pub use scene::*;
pub use software::{RenderStats, SoftwareTiledRenderer, encode_rgba_png};
#[cfg(target_os = "windows")]
pub use windows_d2d::WindowsD2dSurface;
