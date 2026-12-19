# Images

`img(...)` draws pictures from files, embedded assets and bytes in memory
through one shared loader in `crates/skaera-core/src/images/`. It decodes
each picture at the size it's shown, off the main thread, into one cache
with a memory budget. The decoders are in `crates/skaera-decode/`, which
has no UI dependencies, and everything not compiled into the app is decoded
in sandboxed worker processes (`docs/sandboxing.md`).

## Formats

| Format | Decoder | Animates | Colour profile | Notes |
| --- | --- | --- | --- | --- |
| PNG, APNG | `image` (`png`) | APNG | iCCP; `cICP` for HDR | HDR (PQ, HLG) through `png` directly |
| JPEG | `image` (`zune-jpeg`) | | ICC | EXIF orientation applied |
| WebP | `image` (`image-webp`) | yes | ICCP | EXIF orientation applied (stills) |
| GIF | `image` (`gif`) | yes | | |
| JPEG XL | `jxl` (jxl-rs) 0.8 | yes | ICC or its own encoding | orientation applied by jxl-rs; HDR (PQ, HLG, linear) in float |
| SVG | resvg | | | drawn at the size shown |
| ICO, BMP | `image` | | | Windows icons, the largest image of an `.ico`; for apps that show programs' own icons (Skiff's daemon) |

Everything is pure Rust. The `image` crate stays for PNG, JPEG, WebP and
GIF rather than calling `png`, `zune-jpeg` and `image-webp` directly: it
wraps exactly those crates, hands over each format's ICC profile and EXIF
orientation, and its `Frame` is what `RenderImage` holds, which Skiff and
Aera build images from themselves. Going around it would add code and
change public types for no speed. New crates: `jxl` (with `jxl_simd`,
`jxl_transforms`, `jxl_macros`), `fast_image_resize` and `moxcms` (0.7,
the version both `image` 0.25.8 and `jxl` use, so there's one copy).

## Decoding

`skaera::decode_image(bytes, target)` is public, for apps that decode on
their own threads; it decodes in a sandboxed worker, and
`decode_trusted_image` in-process, for bytes compiled into the app. Under
them, `skaera_decode::decode_image` (and `decode_first_frame`, for a still
of an animation) sniffs the format from the first bytes, then:

1. decodes at full size;
2. scales down to the target in linear light with `fast_image_resize`
   (sRGB to 16-bit linear, Catmull-Rom, premultiplied alpha, back to
   sRGB), one frame at a time for animations;
3. turns the picture upright by its EXIF orientation;
4. converts its ICC profile to sRGB with moxcms (cached transforms; only RGB
   profiles: a CMYK JPEG's pixels are already RGB by then, and a grey
   profile's curve is left out);
5. swaps to the BGRA the renderer takes.

Scaling comes before orientation and colour so those run on the small
picture. The resize treats the source as sRGB-curved; for Display P3 that's
exact, for Adobe RGB (gamma 2.2) close.

`DecodeTarget` is `Scale(f)` (`ORIGINAL` is `Scale(1.0)`) or
`Fit { width, height, cover }` in device pixels. Raster pictures are never
scaled up; an SVG is drawn at exactly the size asked. `probe_image` reads a
picture's size (upright) without decoding it.

An SVG's `<image>` may only name a `data:` URL: usvg would otherwise read
any file it names, relative to the current folder, so a picture from the
web could draw a local file into itself.

Decoded pictures carry `ImageColorSpace` on `DecodedImage` and
`RenderImage::color_space()`: `Srgb`, or for HDR pictures `Pq`, `Hlg` or
`LinearExtended`. An HDR picture (a JPEG XL or a PNG with a `cICP` chunk
saying PQ or HLG) also carries `DecodedImage::hdr`: its frames in 16-bit
float, linear BT.2020 with 1.0 at SDR reference white, which a window drawn
in HDR shows at their true brightness; its 8-bit frames are tone mapped
from them. `docs/hdr.md`.

A `RenderImage` decoded smaller than the picture keeps laying out at the
picture's own size: its scale factor is the decoded width over the
picture's width (the mechanism SVGs already used at twice their size).

### Workarounds and gaps

- **No downscaling while decoding.** JPEG could decode at 1/2, 1/4 or 1/8
  in its DCT; zune-jpeg can't yet (zune-image#434, #103), and
  `jpeg-decoder`, which can, is in maintenance mode and would be a second
  JPEG decoder. jxl-rs can't decode at reduced resolution either
  (libjxl/jxl-rs#857), and stopping after its 1:8 LF pass isn't possible
  through its API when the whole file is given at once (the TOC isn't
  public). So both decode at full size and resize: use DCT scaling and the
  LF pass when those land. Meanwhile a decoder thread's peak memory is about
  three times the full picture (8-bit pixels plus a 16-bit linear copy).
- **Short frame delays.** GIF, APNG and animated WebP frames asking for
  10 ms or less are shown for 100 ms, as browsers do; animations are made
  to look right there, and a delay of 0 would redraw every frame. It stays.
- **HDR described by an ICC profile** (rather than a JPEG XL colour encoding
  or a PNG `cICP` chunk) is converted to sRGB like any profile, so its
  highlights clip; gain-mapped photos show their SDR base (`docs/hdr.md`).
- **No JPEG XL ICC fixture.** There's no JXL encoder here that writes an
  ICC profile; the test checks the profile jxl-rs reports for a P3 file is
  converted, not a decoded file.
- **PNG eXIf orientation** isn't applied (the `image` crate doesn't read it).

## The loader

`img()` sends a picture through the loader when its source is a path, an
embedded asset or an `Image`, and no image cache was given with
`.image_cache(...)` or `image_cache(...)` (those keep their own, full-size
loading). `ImageSource::Render` and `Custom` are drawn as they are, so
Skiff's cover art (built as `RenderImage`s) is unchanged.

- **Sized at paint.** Each frame, `paint` asks for the picture decoded for
  its bounds times the window's scale, by object fit: `Cover` and `Fill`
  cover the box, `Contain` and `ScaleDown` fit inside it, `None` uses its own
  size. `.decode_size(size)` asks for another size instead (the biggest an
  animation will grow it to, say). Changing the window's scale gives new
  sizes, so an SVG is drawn again at the new scale.
- **Size buckets.** Boxes are rounded up (to 16 pixels below 128, then an
  eighth of the power of two: 300 is 320, 1000 is 1024), so small changes
  reuse what's decoded. A decoded picture from a tenth smaller to 60% bigger
  than asked is shown instead of decoding again (a cover lifting on hover),
  and a raster picture shown bigger than its own size decodes once, at its
  own size.
- **Layout.** Any decoded size lays a picture out. When nothing is decoded
  yet and the element has an auto width or height, the loader probes its
  size first (a cheap header read), then it lays out and decodes. Elements
  with both sizes set decode in one step.
- **While loading,** another decoded size is shown if there is one, else the
  loading element (`with_loading`) after `LOADING_DELAY`, as before.
- **Off the main thread.** As many decoders as there are sandboxed workers
  (`min(cores - 1, 4)`) run as tasks on the background executor, each
  taking the newest request (the most recently asked for) until none are
  left, and handing it to a worker (embedded assets decode in the task
  itself). Without workers, `cores - 1` (at most 8) decode in-process. A
  view is woken when its picture arrives.
- **Cancelling.** A request lives as long as it's asked for again in each
  frame of its window. When a window draws a frame without it (the picture
  scrolled away, or its view stopped showing it), the queued request is
  dropped before decoding. Pictures outside the content mask (plus a
  256-point margin) aren't asked for at all. Running decodes finish.
- **The cache** is keyed by source and size bucket, with a memory budget
  (256 MiB; `cx.set_image_memory_budget(bytes)`). After each frame, over the
  budget, the least recently shown pictures go, and their textures leave the
  windows' atlases. Pictures any window showed in its last frame are never
  evicted. Failures are kept only while they're shown, so a picture that
  failed (a cover not yet downloaded) is read again when it next comes into
  view. `ImageSource::remove_asset` forgets a source, for a file that
  changed.
- `cx.image_loader_stats()` reports what's cached, queued, decoded,
  cancelled and evicted.

A view drawn from a reused paint (`AnyView::cached`) doesn't call `paint`,
so its pictures don't count as shown and can be evicted, which leaves the
reused scene drawing a freed texture until the view draws again. None of
Skiff, Aera and Luma caches views; an app that does should give its
pictures a budget to match.

## Pictures an app makes

Two kinds of picture come from the app rather than the loader, for live
previews drawn as fast as they change:

- **`SharedImage`**: an image another Vulkan device in the same process
  writes, on the same adapter, shared through its dedicated allocation's
  `OPAQUE_FD` (`SharedImageDescriptor`): RGBA8, or RGBA16F linear BT.2020
  with its peak for HDR. Each publication holds a lease on the allocation
  until the scene and every submission that sampled it have retired; an
  importer that can't take it (another adapter, another driver) reports
  so, and the app falls back.
- **`MappedImagePool`**: the app writes tightly packed pixels straight into
  storage on the window's own device (`MappedWriter`), sRGB RGBA8 or, with
  `new_hdr`, linear BT.2020 RGBA32Float. A slot is lent for writing only
  when no frame or submission holds it; a pool stops at four slots or
  512 MiB, each slot at 256 MiB. Without a single live renderer and
  compatible memory, frames go through a transfer into a texture instead.

Both draw with the image element's layout, fit, clipping and rounded
corners. On an SDR display an HDR frame's primaries are converted and its
highlights compressed above 0.75. They're Vulkan-only and never decoded:
the pixels are the app's own.

## Aera

Aera's previews don't move onto the loader: it decodes every file in its
own sandboxed worker (one process per file, seccomp, re-executing itself),
in `aera-core`, which has no UI dependency. Inside that worker, PNG, JPEG,
WebP, GIF and now JPEG XL go through `skaera_decode::decode_first_frame`,
so its previews get colour profiles converted to sRGB and scaling in
linear light. Its HEIC, AVIF, video, camera-raw, executable-icon and SVG
previews stay its own. Its worker's memory limit for thumbnails rose from
256 to 512 MiB, as scaling in linear light takes a 16-bit copy of the
whole photo. Aera also calls `skaera::sandbox::dispatch()` first, for the
pictures it shows through `img()`.

## Benchmark

`cargo run --release -p skaera-examples --example image_grid` opens a
1280 × 800 grid of 400 pictures (1600 × 2400 JPEG covers, 2400 × 1600 PNG
photos, 1000 × 1500 WebP covers, SVGs and small JPEG XLs), times the first
screen, scrolls to the end a screen a frame, and prints memory. `--full`
loads through a `retain_all` image cache instead, as `img()` did before.
`--workers N` sizes the sandbox's pool; `SKAERA_NO_SANDBOX=1` decodes
in-process. The table below is in-process; `docs/sandboxing.md` compares
the sandbox.

On a Ryzen desktop (radv), December 2026:

| | First screen | Scrolled to the end | Resident memory | Decoded |
| --- | --- | --- | --- | --- |
| Shared loader | 516 ms | 979 ms | 594 MB, then 899 MB | 54, then 113 (287 cancelled), 14 MB cached |
| Full size (`--full`) | 6264 ms | 6772 ms | 5516 MB | all 400 at full size |

Resident memory with the loader is mostly not pictures (the cache holds
14 MB): it's the GPU driver and the decoder threads' freed full-size buffers,
which the allocator keeps.

## Tests

- `crates/skaera-decode/tests/decoding.rs`: each format's size, scaling,
  alpha, animation frames and delays, an animation's first frame alone,
  EXIF orientation, ICC conversion, SVG at any size, errors, and HDR: PQ and
  HLG JPEG XLs (`hdr_pq.jxl`, `hdr_hlg.jxl`, made with ffmpeg's libjxl)
  decoding to the right luminances, scaling, and PNGs with a `cICP` chunk. Fixtures
  are made in the test where an encoder exists; `tests/fixtures/` holds a
  lossless JPEG XL, a five-frame JPEG XL from jxl-rs's test data, and an
  animated WebP.
- `crates/skaera-decode/tests/sandbox.rs`: the same decoders through
  sandboxed workers (`docs/sandboxing.md`).
- `images/loader.rs`: size buckets, reuse of close sizes, newest first,
  cancellation, eviction order, on-screen protection, failure retry, probes,
  and two tests drawing `img()` in a test window.
- `skaera-decode`'s `resize.rs`, `color.rs` and `decode.rs`: linear-light
  averaging, alpha without colour bleed, profile conversion, and an SVG
  that can't draw a local file into itself.
