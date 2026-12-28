mod bounds_tree;
mod path_builder;
pub(crate) mod scene;
// Only a phone's screen has edges a window's content keeps clear of.
#[cfg(any(target_os = "ios", test))]
mod spread;
mod svg_renderer;

pub(crate) use bounds_tree::*;
pub use path_builder::*;
// The scene's types apps use; the rest of it, what the renderer reads, is
// public at `skaera::platform`.
pub(crate) use scene::*;
pub use scene::{
    BorderStyle, DmaBufFrame, Path, TransformationMatrix, VideoColour, VideoFrame,
};
pub use svg_renderer::*;
