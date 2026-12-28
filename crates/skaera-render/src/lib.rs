//! Skaera's renderer: draws a window's [`Scene`](skaera_core::platform::Scene)
//! with Vulkan through Blade, into frames handed to the compositor as
//! dma-bufs (or copied into shared memory where that isn't possible), in
//! 8-bit sRGB or, on an HDR display, 16-bit linear light (`docs/hdr.md`).
//!
//! It knows nothing of Wayland: `skaera-wayland`'s windows own a
//! [`BladeRenderer`] each, hand it the scene to draw, and attach the frame
//! it returns ([`Drawn`]) to their surface. Its seam with the core is
//! `skaera::platform`: the scene's primitives, the
//! [`PlatformAtlas`](skaera_core::platform::PlatformAtlas) the window
//! rasterizes sprites into ([`BladeAtlas`]), and the window's
//! [`DisplayColour`](skaera_core::DisplayColour), which picks
//! [`OutputColour`].
//!
//! On iOS it draws with Metal instead, into the images a window's
//! `CAMetalLayer` lends it.

mod atlas;
mod backdrop;
/// The HDR output pass, mirrored from the shaders for tests.
#[cfg(test)]
mod colour;
mod context;
#[cfg_attr(target_os = "ios", path = "damage_left_out.rs")]
mod damage;
#[cfg(target_os = "linux")]
mod frames;
#[cfg(target_os = "ios")]
#[path = "layer_frames.rs"]
mod frames;
mod mapped_images;
mod renderer;
mod shaders;
mod shared_images;
mod shelves;

/// Blade's GPU types, as the renderer's API uses them.
pub use blade_graphics as gpu;

pub use atlas::*;
pub use context::*;
#[cfg(target_os = "ios")]
pub use frames::FrameFormat;
#[cfg(target_os = "linux")]
pub use frames::{
    ABGR16161616F, ARGB8888, Drawn, FRAMES, FrameFormat, Layouts, Sharing, XBGR16161616F, XRGB8888,
};
pub use renderer::*;
