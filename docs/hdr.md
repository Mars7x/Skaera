# HDR

On a display the desktop runs in HDR, Skaera draws a window in HDR while it
shows an HDR picture: 16 bits a channel in linear light, described to the
compositor through Wayland's colour-management protocol. The interface stays
at SDR reference white and looks as it does in SDR; only HDR pictures go
brighter, up to the display's peak. Otherwise, as GTK does, frames are 8-bit
sRGB, which the compositor shows at the display's SDR brightness: every part
of the desktop shows those right (GNOME 51.1's overview showed HDR frames
over-saturated), and they take half the memory.

The research behind this is `docs/research/hdr-and-image-decoders.md`
(section A).

## What apps see

- `Window::display_colour()` gives a `DisplayColour`: whether the window is
  drawn in HDR, SDR reference white (the desktop's SDR brightness, in
  cd/m²), the display's minimum and peak, and `headroom()` (peak over
  reference white; 1 in SDR).
- `Window::observe_display_colour` and `Context::observe_display_colour`
  call back when it changes: the window moved to another monitor, or HDR
  was turned on or off, or the SDR brightness changed. The window redraws
  itself; observers are for apps that show the state.
- Pictures need nothing: `img()` draws an HDR picture's HDR frames in a
  window drawn in HDR, and its tone-mapped 8-bit frames anywhere else.
  `RenderImage::hdr_peak()` says whether a picture is HDR.
- In tests, `VisualTestContext::simulate_display_colour` moves the test
  window to a display.

## Switches

| `SKAERA_HDR` | |
| --- | --- |
| unset | HDR on HDR displays while an HDR picture shows, where the compositor, GPU and driver allow it |
| `off` | always SDR |
| `on` | HDR wherever the compositor and GPU can draw it: on NVIDIA's proprietary driver too, and on an SDR display (with no headroom, where everything should look exactly as with `off`: a check of the HDR path) |

`RUST_LOG=skaera_wayland=info` logs the policy (what the compositor
offers, whether the frames can be HDR, the driver), what the compositor says
about each window's display, and what each window is drawn in.

## How it works

### Finding out what the display is (`skaera-wayland`: `display_colour.rs`, `wayland/colour.rs`)

1. At start, Skaera binds `wp_color_manager_v1` (version 2 at most:
   Mutter 51's) and notes what it offers: parametric descriptions,
   `set_luminances`, the extended linear transfer function, BT.2020
   primaries and the perceptual intent. All five are needed for HDR.
2. Each window asks for a feedback object on its surface and for its
   preferred image description, then that description's information:
   transfer function, luminances (minimum, maximum, reference white) and
   target luminance.
3. On `preferred_changed` / `preferred_changed2` it asks again. Events for
   a description that's been superseded are dropped, by generation.
4. The display is HDR when its transfer function is PQ or HLG, or its peak
   is more than 1.25 times reference white. Its peak is the target
   luminance's maximum; for PQ with no target, or a target of PQ's nominal
   10 000 cd/m² (which Mutter 51 sends when it doesn't know the panel's: seen
   on this machine), 1000 cd/m² is assumed, a common HDR monitor's. Workaround:
   goes when Mutter reports panels' real peaks.
5. `decide` makes that the window's `DisplayColour`, under the policy:
   the compositor's support, whether the window's frames can be 16-bit float
   (below), the driver, and `SKAERA_HDR`.
6. A window stays in SDR (`without_hdr`) unless its last frame showed an HDR
   picture (`Scene::shows_hdr_pictures`: a picture drawn from its
   tone-mapped frame in an SDR window carries its peak negated, so it's
   known). An HDR picture coming into view moves the window to HDR after
   that frame; the last one going moves it back.

All of this is pure logic, tested in `display_colour.rs`.

### Drawing HDR frames (`skaera-render`)

Skaera's windows don't use a Vulkan swapchain: frames are images the
renderer draws into and hands to the compositor as dma-bufs (or copies into
shared memory) (`frames.rs`). So the research's
`PASS_THROUGH` swapchain becomes, here, frames in DRM's
**ABGR16161616F** (with alpha) and **XBGR16161616F** (without), which is
Vulkan's `R16G16B16A16_SFLOAT`, with Skaera describing them itself: the
same model as GTK's, with no driver colour space involved.

- **Can the frames be HDR?** For dma-bufs, the compositor must take both
  formats (`zwp_linux_dmabuf_v1`) in a layout the GPU can draw and export:
  a tiled one both list, or linear where the compositor lists it and
  `dma_buf_linear_supported` (a Blade patch) says the GPU can. For shared
  memory, `wl_shm` must list both. `half_float_frames` decides, tested in
  `frames.rs`.
- **The description.** Extended linear light, BT.2020 primaries, and
  `set_luminances(min, peak, reference)` from the display's own
  description (rounded as the protocol carries them). The signal 0 to 1
  then spans the display's minimum to its peak, so reference white is
  written as `(reference − min) / (peak − min)`, and HDR pictures go up to
  1.0. Created when the window goes HDR, and set on the surface (with the
  perceptual intent) in the same commit as the first 16-bit frame; unset
  with the first 8-bit frame on the way back.
- **Switching.** `BladeRenderer::set_output` changes the frames' format,
  rebuilding the images, the path textures and the backdrop blur's copy,
  and taking the pipelines for that format from the context's cache (made
  the first time any window needs them). A change of luminances alone only
  changes a uniform.
- **The first frame waits for the display** (`wayland/window.rs`,
  `hold_first_frame`). The display's description arrives a few round trips
  after the window is made, after its first configure; a first frame drawn
  before it was drawn in SDR and at once again in HDR, making the frames'
  images and the pipelines twice (about 13 ms in a release build). Where the
  window could be HDR, its first frame waits for the answer (and the HDR
  description, when it goes HDR), at most 100 ms.
- **Drawing and blending.** The scene is drawn exactly as in SDR, by the
  same shaders with the same sRGB-encoded colours, blended by the GPU as
  sRGB values, as Mutter, KWin and GTK all blend: only into a 16-bit float
  target (`hdr_scene`, the frame's size) instead of the 8-bit frame. So
  text, translucent tints, shadows and the frosted glass (whose blur copies
  from that target) are exactly what SDR draws.
- **The output pass** (`fs_output`): one full-screen triangle reads the
  target and writes the frame: each pixel decoded with gamma 2.2 (the curve
  Mutter shows sRGB windows with, so the interface matches every other SDR
  window on the screen), converted from BT.709 to BT.2020 and scaled to
  reference white, with its alpha as it was (unpremultiplied and
  premultiplied again in a transparent window). It costs one read and one
  write of a 16-bit frame each frame, and the target's memory (8 bytes a
  pixel), in HDR only.
- **HDR pictures.** An HDR picture's frames go into a 16-bit float atlas
  texture (`AtlasTextureKind::PolychromeHdr`), in linear BT.2020 with 1.0
  at reference white, and its peak goes with each sprite. The shader tone
  maps it (below) to the display's headroom, converts it to BT.709 and
  encodes it with the same curve extended past 1.0 (and mirrored below 0,
  for colours outside sRGB's gamut), so in the target it's a value like any
  other, blended, blurred and clipped as the interface is, and the output
  pass decodes it back exactly: its highlights reach the frame at full
  brightness. (Drawing pictures after the output pass instead would put
  them over anything drawn on top of them, glass and menus included.) The
  picture's own reference white (PQ's 203 cd/m², by BT.2408) lands on the
  display's, as the protocol's anchoring asks.
- The backdrop blur's dither, there to hide 8-bit banding, is left out in
  HDR, whose target is 16-bit.

`skaera-render`'s `colour.rs` mirrors the encoding and the output pass and tests them:
any interface colour comes out as the light an SDR frame shows, at any
alpha; HDR values past white and outside sRGB come back exactly.

**Measured** on this machine (radv, Mutter, the monitor in HDR at reference
white 247 cd/m²), reading back the frames and decoding them: the `hdr`
example's interface (everything but its two pictures and the status line,
whose text differs) is within a mean of 0.05 sRGB levels (out of 255) of its
SDR frame, 99.99% of pixels within 1.4, at most 1.8; the `backdrop_blur`
example's frosted glass over art, within a mean of 0.12 and at most 1.8.
What's left is the SDR frame's 8-bit rounding between draws and its dither.
Reference white came out at 1.000 of `white`, the sunset's card at 0.998, and
its 2000 cd/m² sun at 4.0 times reference white (tone mapped to the assumed
1000 cd/m² peak).

### Tone mapping (`skaera_decode::hdr`, mirrored in `shaders.wgsl`)

On its brightest channel, keeping the hue: values below 60% of the
display's headroom pass untouched; above, an extended-Reinhard shoulder,
starting with slope 1, takes the picture's own peak exactly to the
display's. A picture that fits is left alone. For SDR (headroom 1), the
same curve makes an HDR picture's 8-bit frames: its reference white comes
out at about 80% linear (sRGB 230), its highlights brighter, never clipped.

### HDR pictures (`skaera-decode`)

`ImageColorSpace` says what a picture came in: `Srgb`, `Pq`, `Hlg` or
`LinearExtended`. Every picture's `DecodedImage::frames` are 8-bit sRGB (an
HDR one's tone mapped); an HDR picture also has `DecodedImage::hdr`: the same
frames in 16-bit float, linear BT.2020, 1.0 at SDR reference white, with
their peak.

| Format | HDR when | Decoded |
| --- | --- | --- |
| JPEG XL | its colour encoding (not ICC) has the PQ or HLG transfer function, or linear with an intensity target above 255 cd/m² | in 32-bit float by jxl-rs, which leaves PQ and HLG encoded; every frame of an animation |
| PNG (8 or 16 bits) | a `cICP` chunk with transfer 16 (PQ) or 18 (HLG), primaries 1 (BT.709), 9 (BT.2020) or 12 (P3), and RGB (matrix 0) | through `png` directly (the `image` crate ignores `cICP`), narrow range honoured; the first frame |

Then: PQ through its EOTF, HLG through its EOTF on the nominal 1000 cd/m²
display (BT.2100's OOTF, so HLG 75% is reference white), linear by its
intensity target; divided by 203; converted to BT.2020 (white points
adapted with Bradford); scaled down in 32-bit float with `fast_image_resize`;
and kept as 16-bit float beside the tone-mapped 8-bit frames.

**Through the sandbox:** a worker's reply carries the colour space (header
byte 6) and the peak (bytes 20 to 24); the memfd holds the 8-bit frames, then
each frame again in 16-bit float. The app checks the peak (1 to 64) and the
size as before, and turns any NaN, infinity or negative sample into 0 as it
copies the frames out, so a taken-over worker can't spread NaNs through a
frosted backdrop's blur. `docs/sandboxing.md`.

## Workarounds

- **NVIDIA's proprietary driver stays SDR**
  (`display_colour::driver_allows_hdr`). Its Wayland HDR has been unreliable
  (610.43.02 passes invalid HDR metadata through, and the compositor kills
  the client), and 16-bit float dma-buf frames haven't been tried on it.
  Skaera bypasses the driver's colour spaces, so this may be overcautious:
  it goes once HDR is checked on NVIDIA hardware with `SKAERA_HDR=on`. NVK
  isn't affected.
- **Idle HDR windows don't commit** (`wayland/window.rs`,
  `completed_frame`). Mutter 51 repaints a surface with an image description
  on every commit, even an empty one, and sends the next frame callback at
  once, so the empty commit an idle frame makes to ask for the next callback
  kept an idle HDR window committing at the display's refresh rate (about
  500 a second here). While a surface is described, an idle frame isn't
  committed; the redraw waker commits it when the window needs drawing. Goes
  when Mutter stops repainting for empty commits, or when idle frames stop
  asking for callbacks altogether.
- **An unknown peak is taken as 1000 cd/m²** (above).

## Not done yet

- **Gain-mapped photos** (a JPEG XL's `jhgm` box, Ultra HDR JPEG, AVIF and
  HEIC gain maps) show their SDR base picture. Applying a gain map needs its
  own parsing (`jxl-gainmap` for JPEG XL, an MPF/XMP reader for JPEG); the
  result would be an `hdr` frame set like any other, so it slots into
  `decode_hdr.rs` with nothing else changing.
- **10-bit video and other dma-buf frames with colour descriptions.**
  `paint_dma_buf` takes one BGRA plane and draws it as sRGB, like any
  colour. Aera has no video dma-buf
  path today; Skiff's store web view is SDR. The seam: `DmaBufFrame` would
  gain a format (DRM `ABGR2101010`, `P010`) and a colour description
  (transfer function, primaries, range), the import would pick its Vulkan
  format (and a YCbCr conversion for P010), and `fs_surface_rgba` would
  decode PQ or HLG as the HDR pictures' path does, feeding `blend_hdr_color`.
- **HDR pictures described by ICC profiles** are converted to sRGB as
  before (their highlights clip), as are APNGs with an HDR `cICP` (their
  first frame only would be HDR) and PNGs whose `cICP` says linear light.
- **Wide-gamut SDR pictures** (Display P3) are still converted to sRGB as
  they're decoded, so in an HDR (BT.2020) window they show sRGB's gamut,
  not their own.
- **Shown on an HDR display by eye:** not yet. On this machine (radv,
  Mutter, a monitor Mutter reports in PQ with reference white 247 cd/m²) the
  whole path ran: the description was accepted, 16-bit tiled dma-bufs
  were taken, no protocol errors, and read-back frames matched the SDR ones
  to within rounding (above). Whether it looks right is the check below.

## Checking on an HDR display

`cargo run -p skaera-examples --example hdr`, with the desktop in HDR:

1. **The top line** says "HDR on", with your SDR brightness as reference
   white. Turning HDR off in Settings (or dragging the window to an SDR
   monitor) switches it to "SDR" within a moment, and back.
2. **The interface** (the swatches, the two text cards, the tint rows)
   looks the same as with `SKAERA_HDR=off`: same greys, same text weight,
   same shadows, same glass. Compare by running both side by side: any
   difference at all is worth a note.
3. **The PQ gradient** brightens past the white "UI white" card from the
   203 mark on, keeps rising to about your display's peak and then flattens
   (no banding, no hard clip), and is black at the left.
4. **The sunset**: its card on the left matches "UI white" beside it; the
   sun is clearly brighter than any white in the interface, with a soft
   glow, not a flat disc.
5. **Skiff and Aera** in HDR look as they do in SDR (Skiff: the frosted
   sidebar and cards, hover tints, dark mode). Their own pictures stay SDR:
   Skiff builds its covers itself, and Aera's previews come from its own
   worker, which takes the 8-bit frames (an HDR JPEG XL's preview is now
   tone mapped rather than clipped). Pictures shown through `img()` with a
   path are the ones drawn in HDR.
6. With `SKAERA_HDR=on` on an SDR monitor, everything looks exactly as with
   `SKAERA_HDR=off`.
