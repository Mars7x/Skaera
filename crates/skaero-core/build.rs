#![allow(clippy::disallowed_methods, reason = "build scripts are exempt")]

//TODO: consider generating shader code for WGSL

fn main() {
    println!("cargo::rustc-check-cfg=cfg(gles)");

    check_wgsl_shaders();
}

fn check_wgsl_shaders() {
    use std::path::PathBuf;
    use std::process;
    use std::str::FromStr;

    let shader_source_path = "./src/platform/blade/shaders.wgsl";
    let shader_path = PathBuf::from_str(shader_source_path).unwrap();
    println!("cargo:rerun-if-changed={}", &shader_path.display());

    let shader_source = std::fs::read_to_string(&shader_path).unwrap();

    match naga::front::wgsl::parse_str(&shader_source) {
        Ok(_) => {
            // All clear
        }
        Err(e) => {
            println!("cargo::error=WGSL shader compilation failed:\n{}", e);
            process::exit(1);
        }
    }
}
