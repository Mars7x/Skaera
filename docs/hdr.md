# HDR

How Skaera shows HDR pictures, which are brighter than ordinary white, and what
an app can do with them. It's for Linux: on iOS they're shown in ordinary brightness.

- [What an app needs to do](#what-an-app-needs-to-do)
- [Turning HDR on or off](#turning-hdr-on-or-off)
- [HDR pictures](#hdr-pictures)
- [How it works](#how-it-works)
- [Known limits](#known-limits)
- [Workarounds](#workarounds)
- [Checking on an HDR display](#checking-on-an-hdr-display)

## What an app needs to do

Nothing. When the desktop runs a display in HDR, a window showing an HDR
picture through `img()` is drawn in HDR. The interface looks the same as
always, and only the picture goes brighter. Every other window stays in SDR
(ordinary brightness), which takes half the memory.

For an app that wants to know:

| Call | Gives |
| --- | --- |
| `Window::display_colour()` | Whether the window is drawn in HDR, the brightness of white, the display's range, and `headroom()`: how much brighter than white it goes |
| `Window::observe_display_colour`, `Context::observe_display_colour` | A call when that changes |
| `RenderImage::hdr_peak()` | Whether a picture is HDR, and how bright it gets |
| `VisualTestContext::simulate_display_colour` | A pretend display, for tests |

## Turning HDR on or off

Set the `SKAERA_HDR` environment variable:

| Value | Meaning |
| --- | --- |
| Not set | HDR on an HDR display while an HDR picture shows |
| `off` | Always SDR |
| `on` | HDR for HDR pictures wherever the compositor and GPU can draw it, even on an SDR display or NVIDIA's own driver |

`RUST_LOG=skaera_wayland=info` logs what the compositor offers and what each
window is drawn in.

## HDR pictures

| Format | Is HDR when |
| --- | --- |
| JPEG XL | Its colour encoding is PQ or HLG, or linear light brighter than 255 cd/m² |
| PNG | It has a `cICP` chunk saying PQ or HLG, with BT.709, BT.2020 or Display P3 colours |

PQ and HLG are the two usual ways to store HDR brightness.

Each HDR picture is decoded twice over: 16-bit frames at full brightness, in
`DecodedImage::hdr`, and ordinary 8-bit frames for SDR windows. In the 16-bit
frames, 1.0 is SDR white (203 cd/m²) and colours are linear BT.2020.

Highlights brighter than the display can show are eased down to its peak. This
is called tone mapping. Anything under 60% of the display's headroom is left as
it is. The code is in `skaera_decode::hdr`, and `shaders.wgsl` in
`skaera-render` mirrors it, so keep the two in step.

## How it works

### Finding out about the display

Skaera speaks Wayland's colour-management protocol (`wp_color_manager_v1`)
itself, as GTK does. The compositor describes the display each window is on,
and says when that changes. `display_colour.rs` in `skaera-wayland` decides
from it whether the window may be HDR, and `wayland/colour.rs` handles the
protocol.

HDR needs all of these:

- a display that uses PQ or HLG, or that goes at least 1.25 times brighter than
  white
- a compositor that accepts linear BT.2020 frames with set brightness levels
- a GPU and compositor that can share 16-bit frames
- a driver Skaera trusts with HDR (see [Workarounds](#workarounds))

A window that could be HDR waits up to 100 ms for this answer before its first
frame, so it isn't drawn twice.

### Drawing a frame

1. The window is drawn with the same shaders and blending as in SDR, into a
   16-bit image. Text, shadows and glass come out the same.
2. HDR pictures are tone mapped to the display and drawn among the rest, so
   menus and glass can cover them.
3. A last pass turns the image into linear BT.2020 light, with white at the
   display's SDR brightness.
4. The frame goes to the compositor with a description of its colours.

Skaera's frames don't go through a Vulkan swapchain, so the driver's own HDR
support isn't used. A second colour object on the same surface would be a
protocol error, so don't add a swapchain colour space.

`colour.rs` in `skaera-render` mirrors the last pass, and tests that every
interface colour comes out as it does in SDR.

## Known limits

- Photos with a gain map (Ultra HDR JPEG, and JPEG XL, AVIF or HEIC with one)
  show their SDR picture.
- An HDR picture described by an ICC profile is converted to sRGB, so its
  highlights are cut off.
- Only the first frame of an animated HDR PNG is decoded.
- Wide-colour SDR pictures, such as Display P3, show only sRGB's colours.
- Frames from other programs (`paint_dma_buf`) are drawn as 8-bit sRGB. A video
  decoder's own (`Shapes::paint_video`) are shown in HDR, PQ or HLG.

## Workarounds

- NVIDIA's own driver stays in SDR. Its HDR on Wayland has been unreliable, and
  Skaera's 16-bit frames haven't been tried on it. This can go once HDR has been
  checked there with `SKAERA_HDR=on`. The open NVK driver isn't affected.
- A PQ display that doesn't report its real peak is taken as 1000 cd/m². Mutter
  51 reports 10,000 when it doesn't know. This can go when it reports real
  peaks.

## Checking on an HDR display

Turn HDR on in the desktop's settings, then run:

```sh
cargo run -p skaera-examples --example hdr
```

1. The top line says HDR is on, with your SDR brightness as reference white. It
   follows when you turn HDR off or move the window to another display.
2. The interface looks the same as with `SKAERA_HDR=off`: the same greys, text
   weight, shadows and glass.
3. The gradient brightens past the white card from the 203 mark, levels off near
   the display's peak without bands, and is black at the left.
4. The card in the sunset matches the white card beside it, and the sun is
   clearly brighter, with a soft glow.
5. On an SDR display, `SKAERA_HDR=on` and `SKAERA_HDR=off` look the same.
