# HDR output on GNOME/Wayland, and pure-Rust image decoding (December 2026)

These notes are for Skaera (the Wayland-only GPUI fork, with blade-graphics vendored at
`/var/home/andrew/Projects/skaera/vendor/blade-graphics`).

Releases checked: Mutter 51.2 (2026-12-01), Mesa main (Dec 2026), wayland-protocols 1.50 (2026-10-29), GTK 4.24.2 / 4.25.1.

Where a finding comes from reading source rather than docs, the file is linked.

---

## A. HDR

### A1. What Mutter 51 supports in `wp_color_manager_v1`

Source: [mutter 51.2 `src/wayland/meta-wayland-color-management.c`](https://gitlab.gnome.org/GNOME/mutter/-/blob/51.2/src/wayland/meta-wayland-color-management.c). The functions that matter are `color_manager_send_supported_events` (about line 1833) and `wayland_tf_to_clutter`. The file is identical on `main`.

- **Protocol version:** Mutter advertises version **2** (`META_WP_COLOR_MANAGEMENT_VERSION 2`, [meta-wayland-versions.h](https://gitlab.gnome.org/GNOME/mutter/-/blob/51.2/src/wayland/meta-wayland-versions.h)). The protocol itself is still in `staging/` and is at version 3 upstream; version 3 adds `create_windows_bt2100` ([color-management-v1.xml](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/main/staging/color-management/color-management-v1.xml)). Mutter first merged the protocol in GNOME 48 ([Phoronix](https://www.phoronix.com/news/GNOME-wp_color_management_v1)), and moved to version 2 in GNOME 50 ([Phoronix](https://phoronix.com/news/gnome-50-color-management-v2)).
- **Features advertised:**
  - `icc_v2_v4`
  - `parametric`
  - `set_primaries`
  - `set_tf_power`
  - `set_luminances`
- **Features not advertised:**
  - `set_mastering_display_primaries`. Mutter also posts an `unsupported_feature` protocol error on `set_mastering_luminance`.
  - `extended_target_volume`
  - `windows_scrgb`. `create_windows_scrgb` posts a protocol error.
  - `windows_bt2100`
  - `set_max_cll` and `set_max_fall` are accepted and ignored.
- **Render intents:** perceptual only.
- **Named transfer functions:**
  - `gamma22`
  - `gamma28`
  - `st2084_pq`
  - `bt1886`
  - `ext_linear`
  - `srgb` on version 1, which Mutter treats as gamma 2.2. On version 2 it is replaced by `compound_power_2_4`.
  - **No HLG.**
- **Named primaries:**
  - `srgb`
  - `bt2020`
  - `ntsc`
  - `pal`
  - `display_p3`
  - Arbitrary primaries are accepted through `set_primaries`.
- **Image descriptions:** parametric and ICC are both accepted. `get_preferred_parametric` is the same as `get_preferred`, because Mutter's preferred description is always parametric.
- **wl_shm formats** (list in [meta-wayland-buffer.c](https://gitlab.gnome.org/GNOME/mutter/-/blob/51.2/src/wayland/meta-wayland-buffer.c), about line 1050):
  - ARGB/XRGB/ABGR/XBGR **2101010**
  - ARGB/XRGB/ABGR/XBGR **16161616F**
  - 8888 and YUV formats
- **linux-dmabuf formats:** whatever EGL reports through `eglQueryDmaBufFormatsEXT`, filtered to formats Mutter knows ([meta-wayland-dma-buf.c `init_formats`](https://gitlab.gnome.org/GNOME/mutter/-/blob/51.2/src/wayland/meta-wayland-dma-buf.c)). On AMD and Intel this includes ABGR16161616F and the 2101010 family.
- **Compositing:** Mutter blends in a gamma 2.2 sRGB-style space unless linear blending is forced. When the luminance is adapted to the blending space it is scaled relative to `ref` ([clutter-color-state-params.c](https://gitlab.gnome.org/GNOME/mutter/-/blob/51.2/clutter/clutter/clutter-color-state-params.c), `get_blending`). It has tone-mapping uniforms (`tone_mapping_ref_lum`).

### A1b. Vulkan WSI: which `VkColorSpaceKHR` values Mesa exposes on Wayland

Source: [Mesa `src/vulkan/wsi/wsi_common_wayland.c`](https://gitlab.freedesktop.org/mesa/mesa/-/blob/main/src/vulkan/wsi/wsi_common_wayland.c). See `colorspace_mapping[]` and `wsi_wl_display_determine_colorspaces`.

- **Since when:** Mesa **25.1.0** added the Wayland colour-management protocol and VK_EXT_hdr_metadata to WSI. The commits are 789507c9 and 4b663d56 from 2025-02 ([25.1.0 release notes](https://docs.mesa3d.org/relnotes/25.1.0.html)). It is common code, so it covers RADV, ANV and NVK alike.
- **Always exposed:** `SRGB_NONLINEAR` and `PASS_THROUGH_EXT`.
- **Exposed when the compositor advertises the matching primaries and TF:**

  | Colour space | Primaries | TF |
  |---|---|---|
  | `DISPLAY_P3_NONLINEAR` | p3 | srgb |
  | `DISPLAY_P3_LINEAR` | p3 | ext_linear |
  | `BT709_LINEAR` | srgb | ext_linear |
  | `BT709_NONLINEAR` | srgb | bt1886 |
  | `BT2020_LINEAR` | bt2020 | ext_linear |
  | `HDR10_ST2084` | bt2020 | PQ |
  | `HDR10_HLG` | bt2020 | HLG |
  | `ADOBERGB_LINEAR` | adobe | ext_linear |
  | `EXTENDED_SRGB_LINEAR` (scRGB) | srgb | ext_linear, and also needs the `extended_target_volume` feature |

- **What that means on Mutter 51:** Mesa binds Mutter's colour manager at version 1, because Mesa binds version 3 if it is offered and otherwise version 1. That gives these colour spaces:
  - `SRGB_NONLINEAR`
  - `PASS_THROUGH`
  - `DISPLAY_P3_NONLINEAR`
  - `DISPLAY_P3_LINEAR`
  - `BT709_LINEAR`
  - `BT709_NONLINEAR`
  - `BT2020_LINEAR`
  - **`HDR10_ST2084`**
- **Not available on Mutter:**
  - `EXTENDED_SRGB_LINEAR` (scRGB), because Mutter lacks `extended_target_volume`.
  - `HDR10_HLG`, because Mutter has no HLG TF.
- **Formats:** every colour space is crossed with every format the compositor offers. That includes `R16G16B16A16_SFLOAT` (from ABGR16161616F), `A2B10G10R10_UNORM_PACK32` and `A2R10G10B10_UNORM_PACK32`.
- **How Mesa applies a colour space:** Mesa makes its own `wp_color_management_surface_v1` for any colour space other than SRGB/PASS_THROUGH. It builds a parametric description from named primaries and TF, plus `max_cll`/`max_fall` from VK_EXT_hdr_metadata. **It never sends `set_luminances`.**
- **NVIDIA proprietary driver:** it reportedly implemented VK_EXT_hdr_metadata on Wayland in 580.94.11 ([Phoronix via webpronews](https://www.webpronews.com/nvidias-linux-driver-leap-hdr-metadata-unlocks-new-era-for-wayland-gaming)). However, 610.43.02 passes invalid HDR metadata through, and the compositor kills the client for it ([NVIDIA forum](https://forums.developer.nvidia.com/t/610-43-02-invalid-hdr-metadata-min-lum-max-lum-passed-through-to-wayland-compositor-unfiltered-causing-client-termination-system-wide-hdr-also/374323)). I have not verified which colour spaces NVIDIA exposes.

### A2. How a client learns the display is HDR, and follows changes

1. Bind `wp_color_manager_v1`, then call `get_surface_feedback(wl_surface)`. Several feedback objects per surface are allowed; only `get_surface` is limited to one per surface (error `surface_exists`) ([spec](https://wayland.app/protocols/color-management-v1)).
2. Call `feedback.get_preferred()`, which gives a `wp_image_description_v1`. Wait for `ready`/`ready2`, then call `get_information()`. The information events are:
   - `primaries_named` and `primaries`
   - `tf_named` (or `tf_power`)
   - **`luminances(min_lum×10⁴, max_lum, reference_lum)`**
   - `target_primaries` and `target_luminance`
   - `done`

   Mutter fills these from the output's `ClutterColorState` (`send_information_from_params`):
   - An HDR output shows `tf_named = st2084_pq`, `primaries = bt2020`, and `reference_lum` equal to the user's SDR-content brightness.
   - An SDR output shows `srgb`/`gamma22` primaries and TF with SDR luminances.
   - **Rule for the client:** HDR means `tf == st2084_pq` (or `max_lum > reference_lum`). Use `reference_lum` as UI white, and `max_lum` (or `target_luminance.max`) as headroom.
3. **Following changes:** the feedback object sends `preferred_changed2(id_hi, id_lo)` on version 2 and later, or `preferred_changed(id)` on version 1. Mutter sends it when the surface's main monitor changes (`on_main_monitor_changed`) or when the output's colour state changes, for example when the user switches HDR on or off or changes the brightness. On that event, get the preferred description again, then reconfigure the swapchain and image description.

### A3. Which path to take, and what other projects do

- **GTK 4.18+ (4.24 now):** creates the Vulkan swapchain with **`VK_COLOR_SPACE_PASS_THROUGH_EXT`** (it prefers pass-through over sRGB). Formats are B8G8R8A8 for U8 and R16G16B16A16_SFLOAT for FLOAT16 ([gdkvulkancontext.c](https://gitlab.gnome.org/GNOME/gtk/-/blob/main/gdk/gdkvulkancontext.c), about line 1437). It then drives `wp_color_manager_v1` itself ([gdk/wayland/gdkwaylandcolor.c](https://gitlab.gnome.org/GNOME/gtk/-/blob/main/gdk/wayland/gdkwaylandcolor.c)):
  - It creates parametric descriptions for srgb, srgb-linear, rec2100-pq and rec2100-linear, without `set_luminances`, so protocol defaults apply. PQ has a 203 cd/m² reference.
  - It calls `set_image_description` per frame colour state.
  - It reads `luminances`/`reference_lum` from the preferred description.
  - Depth is chosen from content and the surface's preferred colour state (`gdk_vulkan_context_begin_frame`).
- **Mesa-WSI-colour-space path:** this is what games and mpv/libplacebo (`gpu-next` with `waylandvk`) use. They pick `HDR10_ST2084` and write PQ-encoded BT.2020 in the shader ([Arch wiki HDR](https://wiki.archlinux.org/title/HDR)).
- **Chromium:** implements color-management-v1 directly in its Ozone/Wayland code ([itsfoss](https://itsfoss.com/news/chromium-native-hdr-support-wayland/)).
- **Firefox:** implements it directly behind `gfx.wayland.hdr`. It still has gaps around metadata and formats ([bug 2057751](https://bugzilla.mozilla.org/show_bug.cgi?id=2057751)).
- **KWin:** supports `extended_target_volume`, scRGB and HLG, so it is more permissive than Mutter ([Xaver's blog series](https://planet.kde.org/xavers-blog-2024-11-05-hdr-and-color-management-in-kwin-part-5-hdr-on-sdr-laptops)).

**Recommendation for Skaera: the GTK model.** Use a `PASS_THROUGH` swapchain and speak `wp_color_manager_v1` directly.

Why this path:
- Skaera has to bind the protocol anyway, just to learn whether the output is HDR and what `reference_lum` is. Vulkan has no query for that.
- With Mesa's colour spaces, Mesa owns the surface's `wp_color_management_surface_v1`. Skaera then cannot set luminances, and a second `get_surface` would be a protocol error.
- PASS_THROUGH is always exposed by Mesa. It keeps one code path for SDR and HDR, and lets Skaera tag SDR frames as sRGB explicitly too.

The protocol bindings are available: `wayland-protocols` **0.32.x** has `wp::color_management::v1` under the `staging` feature. That copy carries the version-3 XML. Skaera is still on **0.31.2**, which does not have it ([crates.io](https://crates.io/crates/wayland-protocols)).

The simplest working alternative, if speed of shipping matters more than control: request `HDR10_ST2084` plus `A2B10G10R10_UNORM_PACK32` and PQ-encode in the final shader, with UI white at PQ(203 cd/m²). Mutter anchors 203 to the output's reference white. You still need a feedback object to decide when to switch. The costs are that you depend on each driver's WSI, NVIDIA is shaky, and you get no luminance control.

**What blade-graphics needs** (`vendor/blade-graphics/src/lib.rs`, `src/vulkan/surface.rs`):

1. **`ColorSpace` enum** (lib.rs:1110). Today it is `{Linear, Srgb}`. Add `PassThrough`, plus a requested **format class**. For example, add `SurfaceConfig::format: SurfaceFormatRequest { Bgra8, Rgba16Float, Rgb10a2 }`, or one combined enum such as `{Srgb, Linear, PassThroughF16, PassThrough10Bit, Hdr10Pq}`.
2. **`Context::configure_surface`** (surface.rs:236–295):
   - The "retaining current format" branch reuses the old format and **panics** on anything other than Bgra8Unorm/Bgra8UnormSrgb. It has to re-query `get_physical_device_surface_formats` and allow a format change when the colour space or format request changes. Toggling HDR needs a new format, and `old_swapchain` recreation handles that.
   - Add mappings:
     - `Rgba16Float` to `(R16G16B16A16_SFLOAT, PASS_THROUGH_EXT)`
     - `Rgb10a2Unorm` to `(A2B10G10R10_UNORM_PACK32, PASS_THROUGH_EXT or HDR10_ST2084_EXT)`
     - `Bgra8Unorm` to `(B8G8R8A8_UNORM, PASS_THROUGH_EXT)`, falling back to `SRGB_NONLINEAR`
   - `TextureFormat::Rgba16Float` and `Rgb10a2Unorm` already exist and map (vulkan/mod.rs:526, 550).
   - Fall back cleanly, without just logging an error, when the pair is not in `supported_formats`.
   - The existing `Linear` path asks for `B8G8R8A8_UNORM` with `EXTENDED_SRGB_LINEAR_EXT`. Mesa never exposes that on Mutter, and it is meaningless for 8-bit, so it always falls back to `B8G8R8A8_SRGB`. Remove it or repurpose it.
3. `VK_EXT_swapchain_colorspace` is already enabled when present (init.rs:381). VK_EXT_hdr_metadata is not needed on the PASS_THROUGH path.
4. **Skaera renderer** (`crates/skaera-core/src/render/blade/renderer.rs:516`, which hard-codes `ColorSpace::Srgb`):
   - Pipelines must be rebuilt when `surface.info().format` changes.
   - The final pass must write either linear fp16 (HDR) or sRGB-encoded 8-bit (SDR).
   - Skaera's Wayland layer must create the `wp_color_management_surface_v1` and set the image description before the first commit with the new format. In HDR the description is `primaries bt2020 or srgb`, `tf ext_linear`, `set_luminances(min, max_lum, ref_lum)` taken from the preferred description. In SDR it is sRGB/gamma22, or none.

### A4. Keeping UI at SDR reference white, and blending in linear light

- **Protocol rule (anchoring):** "an input signal level of 'reference_lum' on one image description and another input signal level of 'reference_lum' on another image description should produce the same output level" (`set_luminances`). So declare `reference_lum` and put UI white exactly there.
  - **ext_linear with explicit luminances:** the signal range 0..1 spans min..max, so UI white is `ref_lum / max_lum`. Render internally with 1.0 = reference white, then multiply by `ref/max` in the last pass. Highlights then go up to `max/ref`. Without `extended_target_volume` (not on Mutter), signal above 1.0 is not guaranteed, so set `max_lum` explicitly; leaving the defaults gives max = ref = 80. **Verify this on hardware.**
  - **PQ:** UI white is PQ(203) with the default luminances, or PQ(ref) if you set luminances.
- **GTK:** does not set luminances. It converts sRGB to rec2100 with SDR white at the PQ 203 cd/m² reference. It still **blends in the non-linear sRGB space by default**; linear blending is only on with `GDK_DEBUG=linear` (`gdk_color_state_get_no_srgb_tf` in [gdkcolorstate.c](https://gitlab.gnome.org/GNOME/gtk/-/blob/main/gdk/gdkcolorstate.c); background in [The colors of GTK](https://blog.gtk.org/2024/08/11/the-colors-of-gtk/)).
- **KWin:** blended in linear in 6.0. It moved to **gamma 2.2 blending** in 6.2 for speed and because people expect sRGB-style blending ([part 4: nonlinear blending](https://planet.kde.org/xavers-blog-2024-11-01-hdr-and-color-management-in-kwin-part-4-nonlinear-blending)). SDR content maps to the user's "SDR brightness" reference ([part 5](https://planet.kde.org/xavers-blog-2024-11-05-hdr-and-color-management-in-kwin-part-5-hdr-on-sdr-laptops)). Mutter also blends in gamma 2.2 by default.
- **Implication for Skaera:** linear blending is correct and easy in an fp16 target. Gradients, shadows, blur and image scaling improve. But **text antialiasing and thin strokes look lighter or thinner in linear**, and translucent UI colours tuned in sRGB will shift. GPUI's text shader applies its own gamma/contrast correction to glyph coverage, so keep coverage blending perceptual (or keep that correction) while blending colours linearly. Check that SDR and HDR modes look the same on an SDR monitor.

---

## B. Pure-Rust image decoding

### B1. jxl-rs (crate **`jxl`**, repo [libjxl/jxl-rs](https://github.com/libjxl/jxl-rs))

- **Latest version:** **0.8.0** (2026-10-19) ([release](https://github.com/libjxl/jxl-rs/releases/tag/v0.8.0)).
  - The 0.7.x line came out in Sept 2026.
  - 0.8 brings about a 1.3× mean speed-up (up to about 2×) and 0.25–0.85× memory.
  - 0.8 also replaced the typestate API with an **event-based `JxlDecoder`**.
  - lcms2 was replaced by moxcms (PR #993), so the crate is now pure Rust.
- **Status:** the README calls it "high-performance, conforming, and memory-safe". It says it is the JPEG XL decoder used in **Chrome/Chromium and Firefox**, and that performance "closely matches (and sometimes exceeds)" libjxl, with better progressive rendering and less memory ([README](https://github.com/libjxl/jxl-rs)). It is not yet the official ISO reference. Level 5 is the default and Level 10 is opt-in (`ProfileLevel::Main10`). It is fuzzed and has shuttle concurrency tests. I found no published pass percentage for the conformance suite; a fork reported 17/23 in Dec 2025 ([zenjxl-decoder](https://docs.rs/crate/zenjxl-decoder/0.3.8/source/README.md)), but that is old.
- **Licence:** BSD-3-Clause. **MSRV:** 1.89.
- **unsafe:** small (about 86 occurrences in `jxl`), and reviewed by an unsafe expert per the README.
- **SIMD:** `jxl_simd` with SSE4.2, AVX, AVX-512 and NEON, plus simd128 for wasm. All are on by default with runtime dispatch.
- **API** (`jxl::api`):
  - `JxlDecoder::new(JxlDecoderOptions)`
  - `process(&mut input, Option<&mut [JxlOutputBuffer]>, Option<&mut dyn JxlParallelRunner>) -> Event`, where `Event` is one of:
    - `NeedMoreInput{size_hint}`
    - `BasicInfo`
    - `FrameHeader`
    - `FrameComplete{has_more_frames}`
    - `Complete`
  - Input is pushed incrementally (it streams). The caller owns the output buffers. `flush_pixels()` draws whatever is decoded so far, for progressive display.
  - Parallelism comes through a caller-supplied runner trait, not built-in rayon.
- **Progressive decoding:** yes. `flush_pixels` gives LF and partial previews, and the 0.7.0 notes call out improved progressive rendering. Open gaps:
  - [#730 unimplemented types of progressive decoding](https://github.com/libjxl/jxl-rs/issues/730)
  - [#1037 VarDCT LF preview waits for HfGlobal](https://github.com/libjxl/jxl-rs/issues/1037)
- **Downscaled decode: not available.** These are open:
  - [#857 reduced-resolution (LF-only) API](https://github.com/libjxl/jxl-rs/issues/857)
  - [#933 cropped decoding](https://github.com/libjxl/jxl-rs/issues/933)

  The workaround is to stop after the LF pass (1:8) and flush.
- **Animation:** yes, with frame headers and durations (`JxlAnimation`, `JxlFrameHeader`). `coalescing` is optional. A `scan_frames_only` pass plus `start_new_frame(seek_target)` lets you seek. APNG output in the CLI is still buggy ([#859](https://github.com/libjxl/jxl-rs/issues/859)).
- **HDR:**
  - Transfer functions: `PQ`, `HLG`, `Linear`, `SRGB`, `BT709`, `DCI` and `Gamma`.
  - Output: `f16` and `f32` (`rgba_f16`, `rgba_f32`), and u16.
  - `desired_intensity_target` enables tone mapping.
  - A separate `jxl-gainmap` crate parses `jhgm` gain-map boxes.
- **Colour output:**
  - `embedded_color_profile()` returns `JxlColorProfile::{Simple(JxlColorEncoding), Icc(bytes)}`, and `output_color_profile()` is available too.
  - XYB images default to the embedded encoding, or to sRGB / linear sRGB for float output. Non-XYB images output in their embedded profile, which may be ICC.
  - In 0.8 there is **no public setter for an arbitrary output profile**. Convert to the display space yourself (moxcms).
- **Alpha:** yes, with `AlphaMode::{AsIs, Premultiplied, Unpremultiplied}` added in 0.8.
- **Extra channels:** yes, per channel (`extra_channel_format`). Spot colours can be rendered (`render_spot_colors`).
- **CMYK:** yes, with `cmyk8` interleaved output since 0.7.0.
- **Metadata:** Exif and XMP boxes come through `request_aux_boxes`.
- **Not supported:** JPEG reconstruction from `jbrd` ([#590](https://github.com/libjxl/jxl-rs/issues/590)).
- **Integration:** `jxl-image-rs-integration` registers a decoding hook with the `image` crate.
- **Alternative:** `jxl-oxide` 0.12.6 (May 2026, MIT/Apache) is mature, but jxl-rs is now the browser-backed choice.

### B2. Other formats (crates.io data, Dec 2026)

| Need | Crate | Version | Notes |
|---|---|---|---|
| PNG | `png` | 0.18.1 | MSRV 1.73, essentially no unsafe, fdeflate-based, APNG, 16-bit. `zune-png` 0.5.2 (MSRV 1.87) has SIMD unfiltering and is usually faster, but is less battle-tested and has an open APNG bug ([zune-image#372](https://github.com/etemesi254/zune-image/issues/372)). |
| WebP | `image-webp` | 0.2.5 (2026-12-02) | Decodes lossy, lossless, alpha and animation. Encodes lossless only. Pure Rust; lossy decode is slower than libwebp. |
| SVG | `resvg` | 0.51.0 (2026-12) | MSRV 1.89. CPU rendering through tiny-skia. |
| JPEG | `zune-jpeg` | 0.5.15 | SIMD IDCT, used by `image` 0.25. **No DCT scaling** ([zune-image#434](https://github.com/etemesi254/zune-image/issues/434) and #103 are open). `jpeg-decoder` 0.3.2 does have `scale()` at 1/8, 1/4 and 1/2 (in `decoder.rs`), but it is "in maintenance mode" and its last release was 2025-06. |
| Resize | `fast_image_resize` | 6.2.0 | SSE4.1, AVX2, NEON and wasm SIMD. u8, u16 and f32 pixels, with alpha premultiply helpers. |
| ICC / CMS | `moxcms` | 0.9.2 | BSD-3/Apache, pure Rust, SIMD. Used by `image` and now by jxl-rs. `lcms2` 6.3 is a C binding (MIT), and is the most complete. `qcms` 0.3.0 (2024) is Firefox's, narrow and stale on crates.io. |

### B3. Recommended stack

- **JPEG XL:** `jxl` 0.8.
  - Use `rgba_f16` output for HDR images and `rgba8` for SDR.
  - For progressive display, drive it incrementally and call `flush_pixels`.
  - Do thumbnails by stopping at the LF pass, until #857 lands.
- **JPEG:** `zune-jpeg`. To get cheap large-JPEG thumbnails, either vendor `jpeg-decoder` just for `scale()`, or decode full size and resize. I suggest decoding full size and resizing with `fast_image_resize`, then dropping that once zune#434 lands.
- **PNG:** `png` 0.18 (the safest choice). Switch to `zune-png` only if profiling shows PNG decode is a bottleneck.
- **WebP:** `image-webp`.
- **SVG:** `resvg` 0.51.
- **Resize:** `fast_image_resize`. Resize in linear light: convert u8 sRGB to f32 or u16 linear, resize, then convert back.
- **Colour:** `moxcms` for ICC to display-space conversion, sharing the same CMS as jxl-rs. Convert everything into Skaera's render space (linear sRGB/BT.2020 in fp16 when HDR) at upload time.
