//! The shaders (`shaders.wgsl`), which `build.rs` compiles.

use blade_graphics::{
    EntryPoint, Shader, ShaderBinding, ShaderGlobal, ShaderStage, StorageAccess,
};

pub(crate) static SHADERS: Shader = include!(concat!(env!("OUT_DIR"), "/shaders.rs"));
