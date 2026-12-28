//! Shaders compiled ahead of time: SPIR-V (for Metal, its own language), and
//! what a pipeline needs to know of it. An app's build script writes them (`skaera-render/build.rs`).

bitflags::bitflags! {
    /// What a shader does with a storage resource.
    #[derive(Copy, Clone, Debug, Default, Hash, Eq, PartialEq)]
    pub struct StorageAccess: u32 {
        const LOAD = 0x1;
        const STORE = 0x2;
        const ATOMIC = 0x4;
    }
}

/// Which part of a pipeline an entry point is.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ShaderStage {
    Vertex,
    Fragment,
    Compute,
}

impl From<ShaderStage> for super::ShaderVisibility {
    fn from(stage: ShaderStage) -> Self {
        match stage {
            ShaderStage::Compute => Self::COMPUTE,
            ShaderStage::Vertex => Self::VERTEX,
            ShaderStage::Fragment => Self::FRAGMENT,
        }
    }
}

/// A shader module, compiled.
pub struct Shader {
    pub entry_points: &'static [EntryPoint],
    /// Its structs, and how many bytes each takes.
    pub structs: &'static [(&'static str, u32)],
    /// Every entry point, in Metal's shading language.
    #[cfg(target_os = "ios")]
    pub code: &'static str,
}

/// One of its entry points: a SPIR-V module of its own, or a function.
pub struct EntryPoint {
    pub name: &'static str,
    pub stage: ShaderStage,
    pub workgroup_size: [u32; 3],
    #[cfg(target_os = "linux")]
    pub code: &'static [u32],
    /// What it's called in the shader's code.
    #[cfg(target_os = "ios")]
    pub function: &'static str,
    /// The resources it uses.
    pub globals: &'static [ShaderGlobal],
}

/// A resource an entry point uses.
pub struct ShaderGlobal {
    pub name: &'static str,
    pub binding: super::ShaderBinding,
    pub access: StorageAccess,
    /// Which word of the code is its descriptor set, and which its binding:
    /// a pipeline writes its own there, by the resource's name.
    #[cfg(target_os = "linux")]
    pub set_word: usize,
    #[cfg(target_os = "linux")]
    pub binding_word: usize,
    /// Its place among the entry point's buffers, textures or samplers.
    #[cfg(target_os = "ios")]
    pub slot: usize,
}

/// The slot of the buffer that tells a Metal function how long its arrays
/// are: the last there is.
#[cfg(target_os = "ios")]
pub(crate) const SIZES_SLOT: usize = 30;

impl Shader {
    pub fn at<'a>(&'a self, entry_point: &'a str) -> super::ShaderFunction<'a> {
        super::ShaderFunction {
            shader: self,
            entry_point,
        }
    }

    pub fn get_struct_size(&self, struct_name: &str) -> u32 {
        self.structs
            .iter()
            .find(|(name, _)| *name == struct_name)
            .unwrap_or_else(|| panic!("Struct '{struct_name}' is not found in the shader"))
            .1
    }

    pub fn check_struct_size<T>(&self) {
        use std::{any::type_name, mem::size_of};
        let name = type_name::<T>().rsplit("::").next().unwrap();
        assert_eq!(
            size_of::<T>(),
            self.get_struct_size(name) as usize,
            "Host struct '{name}' size doesn't match the shader"
        );
    }
}

#[cfg(target_os = "linux")]
impl EntryPoint {
    /// Its code with each resource where `group_layouts` have it, and what it
    /// does with them noted in `group_infos`.
    pub(crate) fn placed(
        &self,
        group_layouts: &[&crate::ShaderDataLayout],
        group_infos: &mut [crate::ShaderDataInfo],
    ) -> Vec<u32> {
        let mut code = self.code.to_vec();
        for global in self.globals {
            let (group, binding, wanted) = group_layouts
                .iter()
                .enumerate()
                .find_map(|(group, layout)| {
                    let mut bindings = layout.bindings.iter();
                    let binding = bindings.position(|(name, _)| *name == global.name)?;
                    Some((group, binding, layout.bindings[binding].1))
                })
                .unwrap_or_else(|| {
                    panic!(
                        "Unable to resolve binding for '{}' in '{}'",
                        global.name, self.name
                    )
                });
            assert_eq!(
                wanted, global.binding,
                "Mismatched type for binding '{}'",
                global.name
            );
            code[global.set_word] = group as u32;
            code[global.binding_word] = binding as u32;
            let info = &mut group_infos[group];
            info.visibility |= self.stage.into();
            info.binding_access[binding] |= global.access;
        }
        code
    }
}
