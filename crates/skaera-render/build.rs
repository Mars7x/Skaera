#![allow(clippy::disallowed_methods, reason = "build scripts are exempt")]

//! Compiles the shaders (`src/shaders.wgsl`) to SPIR-V, one module for each
//! entry point, so an app starts with them ready and holds no compiler. For
//! iOS, to one source in Metal's language, which the system compiles and
//! keeps. An error in them fails the build.

use naga::{
    AddressSpace, Module, ShaderStage, StorageAccess, TypeInner,
    back::{msl, spv},
    proc::Layouter,
    valid::{self, ModuleInfo},
};
use std::fmt::Write as _;

const SHADERS: &str = "src/shaders.wgsl";

fn main() {
    println!("cargo:rerun-if-changed={SHADERS}");
    println!("cargo:rerun-if-changed=build.rs");
    let source = std::fs::read_to_string(SHADERS).unwrap();
    match compile(&source) {
        Ok(compiled) => {
            let out = std::env::var("OUT_DIR").unwrap();
            std::fs::write(format!("{out}/shaders.rs"), compiled).unwrap();
        }
        Err(error) => {
            println!("cargo::error=The shaders can't be compiled:");
            error.lines().for_each(|line| println!("cargo::error={line}"));
            std::process::exit(1);
        }
    }
}

/// The shaders as the Rust that `skaera-render` includes: a
/// `blade_graphics::Shader`.
fn compile(source: &str) -> Result<String, String> {
    let mut module = naga::front::wgsl::parse_str(source).map_err(|e| e.emit_to_string(source))?;
    // Each resource has a binding of its own for now. The renderer puts the
    // one its pipeline has there.
    for (at, (_, global)) in module.global_variables.iter_mut().enumerate() {
        if !matches!(global.space, AddressSpace::Private | AddressSpace::WorkGroup) {
            let binding = at as u32;
            global.binding = Some(naga::ResourceBinding { group: 0, binding });
        }
    }
    let info = valid::Validator::new(valid::ValidationFlags::all(), valid::Capabilities::empty())
        .validate(&module)
        .map_err(|e| e.emit_to_string(source))?;
    let mut layouter = naga::proc::Layouter::default();
    layouter.update(module.to_ctx()).map_err(|e| e.to_string())?;

    let mut out = String::from("Shader {\n    entry_points: &[\n");
    let metal = match std::env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("ios") => Some(write_metal(&mut out, &module, &info, &layouter)?),
        _ => {
            write_spirv(&mut out, &module, &info, &layouter)?;
            None
        }
    };
    out.push_str("    ],\n    structs: &[\n");
    for (handle, ty) in module.types.iter() {
        if let (Some(name), TypeInner::Struct { .. }) = (&ty.name, &ty.inner) {
            writeln!(out, "({name:?}, {}),", layouter[handle].size).unwrap();
        }
    }
    out.push_str("    ],\n");
    if let Some(code) = metal {
        writeln!(out, "    code: {code:?},").unwrap();
    }
    out.push_str("}\n");
    Ok(out)
}

/// Writes each entry point as a SPIR-V module.
fn write_spirv(
    out: &mut String,
    module: &Module,
    info: &ModuleInfo,
    layouter: &Layouter,
) -> Result<(), String> {
    let options = spv::Options {
        lang_version: (1, 3),
        flags: spv::WriterFlags::FORCE_POINT_SIZE,
        zero_initialize_workgroup_memory: spv::ZeroInitializeWorkgroupMemoryMode::None,
        force_loop_bounding: false,
        ..Default::default()
    };
    for entry in &module.entry_points {
        let pipeline = spv::PipelineOptions {
            shader_stage: entry.stage,
            entry_point: entry.name.clone(),
        };
        let code = spv::write_vec(module, info, &options, Some(&pipeline))
            .map_err(|e| format!("{}: {e}", entry.name))?;
        begin_entry(out, entry)?;
        for (set_word, binding_word, at) in bindings(&code) {
            let (_, global) = module.global_variables.iter().nth(at as usize).unwrap();
            let place = format!("set_word: {set_word}, binding_word: {binding_word}");
            write_global(out, module, layouter, global, &place)?;
        }
        writeln!(out, "], code: &{code:?} }},").unwrap();
    }
    Ok(())
}

/// Writes each entry point's resources, numbered among the entry point's
/// buffers, textures or samplers. Returns the source with them all in.
fn write_metal(
    out: &mut String,
    module: &Module,
    info: &ModuleInfo,
    layouter: &Layouter,
) -> Result<String, String> {
    /// `SIZES_SLOT` in Blade's `shader.rs`.
    const SIZES_SLOT: u8 = 30;
    let mut options = msl::Options {
        // iOS 15's.
        lang_version: (2, 4),
        zero_initialize_workgroup_memory: false,
        force_loop_bounding: false,
        ..Default::default()
    };
    let mut entries = Vec::new();
    for (at, entry) in module.entry_points.iter().enumerate() {
        let mut places = msl::EntryPointResources {
            sizes_buffer: Some(SIZES_SLOT),
            ..Default::default()
        };
        let mut globals = Vec::new();
        let (mut buffers, mut textures, mut samplers) = (0, 0, 0);
        let next = |count: &mut u8| {
            *count += 1;
            *count - 1
        };
        for (handle, global) in module.global_variables.iter() {
            let Some(binding) = global.binding else {
                continue;
            };
            if info.get_entry_point(at)[handle].is_empty() {
                continue;
            }
            let mut target = msl::BindTarget::default();
            let slot = match module.types[global.ty].inner {
                TypeInner::Image { .. } => *target.texture.insert(next(&mut textures)),
                TypeInner::Sampler { .. } => {
                    let slot = next(&mut samplers);
                    target.sampler = Some(msl::BindSamplerTarget::Resource(slot));
                    slot
                }
                _ => *target.buffer.insert(next(&mut buffers)),
            };
            places.resources.insert(binding, target);
            globals.push((global, slot));
        }
        if buffers > SIZES_SLOT {
            return Err(format!("{}: more buffers than Metal has room for", entry.name));
        }
        options.per_entry_point_map.insert(entry.name.clone(), places);
        entries.push(globals);
    }
    let (code, names) =
        msl::write_string(module, info, &options, &Default::default()).map_err(|e| e.to_string())?;
    for ((entry, globals), name) in module.entry_points.iter().zip(entries).zip(names.entry_point_names) {
        let name = name.map_err(|e| format!("{}: {e}", entry.name))?;
        begin_entry(out, entry)?;
        for (global, slot) in globals {
            write_global(out, module, layouter, global, &format!("slot: {slot}"))?;
        }
        writeln!(out, "], function: {name:?} }},").unwrap();
    }
    Ok(code)
}

fn begin_entry(out: &mut String, entry: &naga::EntryPoint) -> Result<(), String> {
    let stage = match entry.stage {
        ShaderStage::Vertex => "Vertex",
        ShaderStage::Fragment => "Fragment",
        ShaderStage::Compute => "Compute",
        _ => return Err(format!("{}: a stage Skaera has no use for", entry.name)),
    };
    writeln!(
        out,
        "EntryPoint {{ name: {:?}, stage: ShaderStage::{stage}, workgroup_size: {:?}, globals: &[",
        entry.name, entry.workgroup_size
    )
    .unwrap();
    Ok(())
}

/// Writes a resource an entry point uses, and its `place` there.
fn write_global(
    out: &mut String,
    module: &Module,
    layouter: &Layouter,
    global: &naga::GlobalVariable,
    place: &str,
) -> Result<(), String> {
    let name = global.name.as_deref().unwrap();
    let (binding, access) = match (&module.types[global.ty].inner, global.space) {
        (TypeInner::Image { .. }, _) => ("Texture".to_owned(), StorageAccess::empty()),
        (TypeInner::Sampler { .. }, _) => ("Sampler".to_owned(), StorageAccess::empty()),
        (_, AddressSpace::Storage { access }) => ("Buffer".to_owned(), access),
        (_, AddressSpace::Uniform) => {
            let size = layouter[global.ty].size;
            (format!("Plain {{ size: {size} }}"), StorageAccess::empty())
        }
        _ => return Err(format!("{name}: a resource Skaera has no use for")),
    };
    writeln!(
        out,
        "ShaderGlobal {{ name: {name:?}, binding: ShaderBinding::{binding}, \
         access: StorageAccess::from_bits_truncate({}), {place} }},",
        access.bits()
    )
    .unwrap();
    Ok(())
}

/// Where each resource's descriptor set and binding are in a module's words,
/// and the binding that's there.
fn bindings(code: &[u32]) -> Vec<(usize, usize, u32)> {
    const HEADER: usize = 5;
    const OP_DECORATE: u32 = 71;
    const BINDING: u32 = 33;
    const DESCRIPTOR_SET: u32 = 34;
    let (mut sets, mut found) = (std::collections::BTreeMap::new(), Vec::new());
    let mut at = HEADER;
    while at < code.len() {
        let (length, op) = ((code[at] >> 16) as usize, code[at] & 0xffff);
        if op == OP_DECORATE {
            match code[at + 2] {
                DESCRIPTOR_SET => drop(sets.insert(code[at + 1], at + 3)),
                BINDING => found.push((code[at + 1], at + 3)),
                _ => {}
            }
        }
        at += length;
    }
    let placed = |(id, binding): (u32, usize)| (sets[&id], binding, code[binding]);
    found.into_iter().map(placed).collect()
}
