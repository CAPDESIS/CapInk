//! CapInk Rendering Crate:
//! - Incremental 256×256 dirty-tile premultiplied BGRA8/RGBA8 software renderer (`software`)
//! - Windows GPU Direct2D 1.1 + Direct3D 11 + DirectComposition swapchain backend (`windows_d2d`)
//! - Crisp PNG export (`png`)

pub mod scene;
pub mod software;
#[cfg(target_os = "windows")]
pub mod windows_d2d;

pub use scene::*;
pub use software::{RenderStats, SoftwareTiledRenderer, encode_rgba_png};
#[cfg(target_os = "windows")]
pub use windows_d2d::WindowsD2dSurface;
