//! The one Vulkan driver a computer with one GPU needs, handed to the Vulkan
//! loader (`VK_LUNARG_direct_driver_loading`).
//!
//! By itself the loader loads every driver that's installed, to ask each for its
//! GPUs. Mesa's are seven or more, one of which draws without a GPU and brings
//! LLVM. That was 24 ms of an app's start, and 25 MB for as long as it's open.

use std::{
    env, ffi, fs,
    path::{Path, PathBuf},
};

/// Settings that say which driver or GPU to use: it's the loader's and Mesa's to
/// follow them.
const CHOICES: &[&str] = &[
    "DRI_PRIME",
    "MESA_VK_DEVICE_SELECT",
    "VK_ADD_DRIVER_FILES",
    "VK_DRIVER_FILES",
    "VK_ICD_FILENAMES",
    "VK_LOADER_DRIVERS_DISABLE",
    "VK_LOADER_DRIVERS_SELECT",
];

/// Where a driver starts, loaded for as long as the app runs.
pub(super) struct Driver {
    pub get_instance_proc_addr: ash::vk::PFN_vkGetInstanceProcAddrLUNARG,
}

/// The driver of the only GPU there is. None if there are more, or none, or if
/// it isn't one that's known here: then the loader looks for itself.
pub(super) fn of_the_only_gpu() -> Option<Driver> {
    if CHOICES.iter().any(|name| env::var_os(name).is_some()) {
        return None;
    }
    let kernels = kernels_driver(Path::new("/sys/class/drm"))?;
    let name = vulkan_driver(&kernels)?;
    let library = folders()
        .iter()
        .find_map(|folder| manifest(folder, name))?;
    log::info!("One GPU, of {kernels}: loading {}", library.display());
    load(&library)
}

/// The name of the kernel's driver for the only GPU there is.
fn kernels_driver(gpus: &Path) -> Option<String> {
    let mut gpus = fs::read_dir(gpus)
        .ok()?
        .flatten()
        .filter(|entry| entry.file_name().as_encoded_bytes().starts_with(b"renderD"));
    let (gpu, another) = (gpus.next()?, gpus.next());
    if another.is_some() {
        return None;
    }
    let driver = fs::read_link(gpu.path().join("device/driver")).ok()?;
    Some(driver.file_name()?.to_str()?.to_owned())
}

/// What the manifest of the Vulkan driver for a kernel's driver is called, up to
/// its `_icd`.
fn vulkan_driver(kernels: &str) -> Option<&'static str> {
    Some(match kernels {
        "adreno" | "msm" | "msm_dpu" | "msm_dsi" | "msm_mdp" | "msm_mdss" => "freedreno",
        "amdgpu" => "radeon",
        "asahi" => "asahi",
        "i915" | "xe" => "intel",
        "nouveau" => "nouveau",
        "nvidia" => "nvidia",
        "panfrost" | "panthor" => "panfrost",
        "v3d" => "broadcom",
        _ => return None,
    })
}

/// Where manifests are, in the order the loader looks.
fn folders() -> Vec<PathBuf> {
    let set = |name| env::var_os(name).filter(|value| !value.is_empty());
    let home = set("HOME").map(PathBuf::from);
    let own = |name, usual| {
        let own = set(name).map(PathBuf::from);
        own.or_else(|| Some(home.as_ref()?.join(usual)))
    };
    let shared = |name, usual: &str| {
        let shared = set(name).unwrap_or_else(|| usual.into());
        env::split_paths(&shared).collect::<Vec<_>>()
    };
    let mut folders = Vec::new();
    folders.extend(own("XDG_CONFIG_HOME", ".config"));
    folders.extend(shared("XDG_CONFIG_DIRS", "/etc/xdg"));
    folders.push("/etc".into());
    folders.extend(own("XDG_DATA_HOME", ".local/share"));
    folders.extend(shared("XDG_DATA_DIRS", "/usr/local/share:/usr/share"));
    for folder in &mut folders {
        folder.push("vulkan/icd.d");
    }
    folders
}

/// The library the driver's manifest in `folder` names.
fn manifest(folder: &Path, driver: &str) -> Option<PathBuf> {
    // `intel_icd.x86_64.json`, `nvidia_icd.json`.
    let ours = |name: &str| {
        let rest = name.strip_prefix(driver)?.strip_prefix("_icd")?;
        let architecture = rest.strip_suffix(".json")?.trim_start_matches('.');
        (architecture.is_empty() || architecture == env::consts::ARCH).then_some(())
    };
    let manifest = fs::read_dir(folder)
        .ok()?
        .flatten()
        .find(|entry| entry.file_name().to_str().and_then(ours).is_some())?;
    library(&fs::read_to_string(manifest.path()).ok()?, folder)
}

/// The library a manifest names. With a folder it's a path, from the manifest's
/// own; without one it's for the system to find.
fn library(manifest: &str, folder: &Path) -> Option<PathBuf> {
    let (_, rest) = manifest.split_once("\"library_path\"")?;
    let (between, rest) = rest.split_once('"')?;
    let (library, _) = rest.split_once('"')?;
    if between.trim() != ":" || library.is_empty() || library.contains('\\') {
        return None;
    }
    match library.contains('/') {
        true => Some(folder.join(library)),
        false => Some(library.into()),
    }
}

fn load(library: &Path) -> Option<Driver> {
    type GetInstanceProcAddr = unsafe extern "system" fn(
        ash::vk::Instance,
        *const ffi::c_char,
    ) -> ash::vk::PFN_vkVoidFunction;
    // SAFETY: a Vulkan driver of the system's, which the loader would load too,
    // and a function every one has.
    unsafe {
        let library = libloading::Library::new(library)
            .inspect_err(|error| log::warn!("Couldn't load it: {error}"))
            .ok()?;
        let start = *library
            .get::<GetInstanceProcAddr>(b"vk_icdGetInstanceProcAddr\0")
            .ok()?;
        // Its threads and its functions are used until the app ends.
        std::mem::forget(library);
        Some(Driver {
            get_instance_proc_addr: Some(start),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn only_one_gpu_is_taken() {
        let gpus = env::temp_dir().join(format!("blade-gpus-{}", std::process::id()));
        let add = |name: &str, driver: &str| {
            let device = gpus.join(name).join("device");
            fs::create_dir_all(&device).unwrap();
            symlink(Path::new("../../bus/drivers").join(driver), device.join("driver")).unwrap();
        };
        assert_eq!(kernels_driver(&gpus), None);
        add("card0", "amdgpu");
        assert_eq!(kernels_driver(&gpus), None);
        add("renderD128", "amdgpu");
        assert_eq!(kernels_driver(&gpus).as_deref(), Some("amdgpu"));
        add("renderD129", "nvidia");
        assert_eq!(kernels_driver(&gpus), None);
        fs::remove_dir_all(gpus).unwrap();
    }

    #[test]
    fn a_manifest_names_its_library() {
        let folder = Path::new("/usr/share/vulkan/icd.d");
        let of = |library: &str| format!(r#"{{ "ICD": {{ "library_path" : "{library}" }} }}"#);
        let found = |library: &str| super::library(&of(library), folder);
        assert_eq!(found("/usr/lib/a.so"), Some("/usr/lib/a.so".into()));
        assert_eq!(found("libGLX_nvidia.so.0"), Some("libGLX_nvidia.so.0".into()));
        assert_eq!(found("../a.so"), Some(folder.join("../a.so")));
        assert_eq!(found(""), None);
        assert_eq!(found(r"a\u0062.so"), None);
        assert_eq!(super::library("{}", folder), None);
        assert_eq!(super::library(r#"{"library_path": 1, "a": "b"}"#, folder), None);
    }

    #[test]
    fn a_manifest_is_of_the_driver_and_the_architecture() {
        let folder = env::temp_dir().join(format!("blade-icds-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let add = |name: &str, library: &str| {
            fs::write(folder.join(name), format!(r#"{{"library_path": "{library}"}}"#)).unwrap();
        };
        add("intel_hasvk_icd.json", "old.so");
        add("intel_icd.other.json", "other.so");
        add("radeon_icd.json", "radeon.so");
        assert_eq!(manifest(&folder, "intel"), None);
        add(&format!("intel_icd.{}.json", env::consts::ARCH), "intel.so");
        assert_eq!(manifest(&folder, "intel"), Some("intel.so".into()));
        assert_eq!(manifest(&folder, "radeon"), Some("radeon.so".into()));
        fs::remove_dir_all(folder).unwrap();
    }
}
