# blade-graphics: our changes

## Upstream

- Crate: `blade-graphics` 0.7.0 from crates.io.
- Repository: <https://github.com/kvark/blade>, commit
  `896b1cc145b9ecb8e25032160356cb1e50e84296`, folder `blade-graphics`.
- License: MIT (`LICENSE-MIT` at the repository root).
- The pristine crate is in this repository's first commit, tagged
  `upstream/gpui-0.2.2`, at `blade-graphics/`:
  `git diff upstream/gpui-0.2.2 -M -- blade-graphics vendor/blade-graphics`
  shows everything below.

`README.md` is upstream's, unchanged; its links into `etc/` and its GLES
section no longer apply here.

## Changes

**Vulkan on Linux only** (commit `fb610ee`, "Linux Wayland only"). Skaera
then ran only on Wayland, so only the Vulkan backend was built.
- The Metal backend (`src/metal/`; back since, for iOS, below) and WebGL
  (`src/gles/web.rs`, `CANVAS_ID`) are gone.
- Every Windows, macOS, wasm and FreeBSD `cfg` is gone, the Linux side kept:
  `ExternalMemorySource::Win32` and `Win32KMT`, the Win32 external memory
  extension, and the Windows-only Intel descriptor pool workaround
  (`SystemBugs`).
- `Cargo.toml` loses those platforms' dependencies.

**No GLES backend** (when the crate moved to `vendor/`). `src/gles/` built
only with `--cfg gles`, which nothing sets, so it was never compiled. It is
gone, with its `cfg(gles)` dependencies (`khronos-egl`, `glow`,
`libloading`, naga's `glsl-out`) and the `check-cfg` that declared it;
`src/lib.rs` always uses `vulkan/mod.rs`, and `skaera-core` loses its
`cfg(gles)` declaration and the `Send` impl only GLES needed.

**dma-buf export and import**, for handing frames to the compositor without
a copy and drawing other processes' frames (commits `b7dd584`, `510b151`,
`1081b0e` and `ff6fc1a`):
- `VK_EXT_external_memory_dma_buf` where the device has it
  (`Context::supports_dma_buf`). A texture created with
  `ExternalMemorySource::Dma(None)` is laid out linearly, gets dedicated,
  device-local memory where the image allows it, as drivers require to
  share it; `Context::dma_buf_layout` gives its fd, offset and row pitch.
- `Context::submit_with_sync_file`: submits, and where
  `VK_KHR_external_semaphore_fd` exports `SYNC_FD` handles, also returns a
  sync file that signals when the work completes, so no CPU wait is needed.
- `src/vulkan/dma_buf.rs` (was `aera_dma_buf.rs`), with
  `VK_EXT_image_drm_format_modifier` on Vulkan 1.2:
  `Context::dma_buf_modifiers` lists the single-plane tiled layouts a format
  can be drawn into and exported with, `create_dma_buf_texture` creates an
  exported image in one of them, `dma_buf_modifier` reports a texture's
  modifier (0 for linear), and `import_dma_buf_texture` binds a dma-buf made
  elsewhere, with its explicit plane layout, to a memory type the buffer
  allows.

**Packaging leftovers removed**: `Cargo.lock` (commit `0d1849d`),
`Cargo.toml.orig` (commit `90939ee`), and `etc/`, about 2.5 MB of upstream's
docs and images (when the crate moved to `vendor/`).

**Surface formats follow the colour space, and can change** (phase 7, HDR).
Skaera's windows don't use Vulkan surfaces (`skaera-render`'s `frames.rs`), but
the swapchain path stays sound for anything that does:
- `ColorSpace` (`src/lib.rs`) gains `ExtendedLinear` (scRGB: 16-bit float
  with `EXTENDED_SRGB_LINEAR_EXT`) and `PassThroughFloat` (16-bit float with
  `PASS_THROUGH_EXT`, for an application that describes its colours to the
  compositor itself, as GTK does). `Linear` no longer asks for 8-bit UNORM
  with the extended colour space, which no 8-bit format can carry and which
  Mesa never offers on Mutter: it is plainly `B8G8R8A8_SRGB`.
- `Context::configure_surface` (`src/vulkan/surface.rs`) queries the
  surface's formats on every configuration and picks with
  `pick_surface_format`, falling back down each colour space's list to
  8-bit sRGB. Before, a reconfiguration kept the first format (so a change
  of colour space never took) and panicked on any format but
  `Bgra8Unorm`/`Bgra8UnormSrgb`; and an unsupported pair was only logged.
  Tested in `surface.rs`.

**`Context::dma_buf_linear_supported(format)`** (`src/vulkan/dma_buf.rs`,
phase 7): whether a format can be drawn into and exported as a linear
dma-buf, which `create_texture` with `ExternalMemorySource::Dma(None)`
makes and otherwise fails outright on. Skaera checks it before making
16-bit float frames for HDR where no tiled layout is shared with the
compositor.

**Shared images and mapped buffers**, for pictures an app writes itself on
the GPU or the CPU (`skaera::SharedImage`, `skaera::MappedImagePool`;
`docs/images.md`):
- `vulkan/shared_image.rs`: importing an image another Vulkan device on the
  same adapter exported as an `OPAQUE_FD`. The importer creates the same
  image (size, tiling, RGBA8 or RGBA16F), checks the device and driver
  UUIDs, and binds dedicated memory of the exporter's type and size.
  Ownership moves through `EXTERNAL` in `GENERAL` layout.
- `vulkan/mapped_buffer.rs`: a persistently mapped, coherent, CPU-cached
  storage buffer of tightly packed RGBA on the renderer's own device, at
  most 256 MiB, never exported.
- `mod.rs` exports both. `command.rs`, `init.rs` and `pipeline.rs` only
  take newer Rust's lints: elided lifetimes written as `'_`, and `u64::MAX`.

**`TextureFormat::R16Unorm` and `Rg16Unorm`** (`src/lib.rs`, `src/util.rs`,
`src/vulkan/mod.rs`): the planes of a ten-bit video frame, imported to be
sampled.

**Bindings used again** (`src/vulkan/command.rs`, `src/vulkan/mod.rs`):
`PipelineEncoder::bind_kept` binds a `KeptGroup` again for draws that share all of
their data, rather than making a descriptor set for each. `bind` is split into
`make_group` and `bind_group` for it.

**No `hidden-trait`** (`src/vulkan/*.rs`): what its macro wrote, each trait's
functions as the type's own, is written out. It brought an old `syn` with it.

**Taken from newer Blade**, adapted by hand and cut to what Skaera needs:
- `ContextDesc::ray_tracing` (upstream `c7edf7b`): off unless asked for.
  Before, every device that had ray tracing was opened with it.
- `Memory::Download` (upstream `3809bd7`): CPU-cached memory for what the CPU
  reads back. `skaera-render`'s shared-memory frames use it.
- `wait_for` returns `Result<bool, DeviceError>` (upstream `3064d69`), so a
  lost device is told apart from a timeout.
- `Context`'s `Drop` cleans up on a panic too (upstream `316c64e`), and frees
  memory that was never given back (upstream `33ad812`, which also names it).

**Buffers from other processes can't stop the app** (`src/vulkan/dma_buf.rs`,
`src/vulkan/resource.rs`): `import_dma_buf_texture` gives None for a size the
GPU doesn't take or memory it can't use, where it panicked, and owns the file
descriptor it's given, which was closed twice when binding failed.
`Capabilities::max_texture_side` is the most pixels a texture's side has.

**Shaders are compiled ahead of time** (`src/shader.rs`,
`src/vulkan/pipeline.rs`): `Shader` holds SPIR-V, written by the build script
of the crate that has the shaders, and a pipeline only puts each resource's
descriptor set and binding in it. Upstream compiles WGSL with `naga` whenever
a pipeline is made. Gone with it: `naga`, `codespan-reporting` and
`once_cell`, `create_shader`, pipeline constants, shader dumps, and vertex
buffers, which Skaera's shaders don't use.

**A computer with one GPU loads one driver** (`src/vulkan/driver.rs`,
`src/vulkan/init.rs`). The Vulkan loader loads every driver that's installed, to ask
each for its GPUs: 24 ms of an app's start with Mesa's seven, and 25 MB. With one
GPU, whose kernel driver is known here, the loader is handed its Vulkan driver alone
(`VK_LUNARG_direct_driver_loading`). With more GPUs, a setting that says which driver
or GPU to use, or anything amiss, Vulkan starts as it did.

**Metal, on iOS only** (`src/metal/`, `src/lib.rs`, `src/shader.rs`,
`Cargo.toml`). Upstream's backend from the tag above, chosen by `target_os` when
building, so Linux has none of it. What differs from upstream's:
- Shaders are compiled ahead of time here too: `Shader` holds Metal's own
  language, with each entry point's name there and the slot each of its resources
  has. The phone's driver compiles a shader's code once, and the context keeps it.
  Slot 30 (`SIZES_SLOT`) takes the lengths `naga` wants for arrays without one;
  Skaera's shaders never ask for a length, so they're zeros.
- `surface.rs` draws to a view whose own layer is a `CAMetalLayer`, rather than
  adding a layer to it, and `acquire_frame` gives None when the display lends no
  image. macOS's parts are gone.
- `wait_for` tells a lost device from a timeout, as the Vulkan backend does, and a
  frame iOS refused because the app was in the background from both.
- `bind_kept` binds again each time, as Metal has no sets of bindings to keep.
- `sharing.rs` stands in for what's Linux's alone: images and buffers of other
  programs are never there. It also has `wait_for_queue`, for the app going to the
  background.
- The features of the `objc2` crates it needs are named, rather than all of them.
