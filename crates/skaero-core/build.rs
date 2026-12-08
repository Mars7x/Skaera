#![allow(clippy::disallowed_methods, reason = "build scripts are exempt")]

//TODO: consider generating shader code for WGSL

fn main() {
    check_wgsl_shaders();
}

fn check_wgsl_shaders() {
    use std::path::PathBuf;
    use std::process;
    use std::str::FromStr;

    let shader_source_path = "./src/render/blade/shaders.wgsl";
    let shader_path = PathBuf::from_str(shader_source_path).unwrap();
    println!("cargo:rerun-if-changed={}", shader_path.display());

    let shader_source = std::fs::read_to_string(&shader_path).unwrap();

    match naga::front::wgsl::parse_str(&shader_source) {
        Ok(module) => {
            // Validated as Blade validates it when it loads the shader
            // (bindings are set up then), so type errors fail the build
            // rather than the first window.
            let flags =
                naga::valid::ValidationFlags::all() ^ naga::valid::ValidationFlags::BINDINGS;
            if let Err(e) = naga::valid::Validator::new(flags, naga::valid::Capabilities::empty())
                .validate(&module)
            {
                println!(
                    "cargo::error=WGSL shader validation failed:\n{}",
                    e.emit_to_string(&shader_source)
                );
                process::exit(1);
            }
        }
        Err(e) => {
            println!("cargo::error=WGSL shader compilation failed:\n{}", e);
            process::exit(1);
        }
    }
}
