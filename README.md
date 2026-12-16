# Skaera

A UI toolkit for Linux Wayland, with the widget set Skiff and Aera share.
It started as a fork of Zed's GPUI 0.2.2 and is now its own project: it no
longer follows Zed, and is kept to what Skiff and Aera use.

The crates:

| Crate | Directory | What it is |
| --- | --- | --- |
| `skaera` | `crates/skaera/` | What apps depend on: the core at `skaera::...`, the widgets at `skaera::widgets::...`, and `skaera::Application`, which runs the app on the Wayland platform |
| `skaera-core` | `crates/skaera-core/` | The toolkit: app, windows, elements, layout, text, the scene a frame paints into, and the seam a platform and renderer plug into, `skaera::platform` (was `gpui`), with Zed's helpers as modules (`collections`, `sum_tree`, `Refineable`, and `util`'s `ArcCow` and logging) |
| `skaera-wayland` | `crates/skaera-wayland/` | The platform: Wayland windows, input, clipboard, drag and drop and colour management, the desktop portal, and a headless fallback, behind the core's platform traits |
| `skaera-render` | `crates/skaera-render/` | The renderer: draws a scene with Vulkan through Blade into frames handed to the compositor as dma-bufs, in SDR or HDR, with the backdrop blur and the texture atlas |
| `skaera-macros` | `crates/skaera-macros/` | The procedural macros (was `gpui_macros`), with `#[derive(Refineable)]` |
| `skaera-decode` | `crates/skaera-decode/` | Picture decoding with no UI dependencies, and the sandboxed worker processes it runs in (`skaera::sandbox`; `docs/sandboxing.md`) |
| `skaera-widgets` | `crates/skaera-widgets/` | The widget set (was `widgets`), with the text field |
| `skaera-examples` | `examples/` | One window per example, built on `skaera` as an app is |
| `blade-graphics`, `blade-util`, `blade-macros`, `kbvm`, `taffy` | `vendor/` | Third-party crates we carry, each with a `PATCHES.md` of our changes |

The layout:

```
Cargo.toml        the workspace, its shared lints
crates/
  skaera/         the facade apps depend on
  skaera-core/    the toolkit, and the platform seam (skaera::platform)
  skaera-wayland/ the Wayland platform
  skaera-render/  the Blade (Vulkan) renderer
  skaera-macros/  the procedural macros
  skaera-decode/  picture decoders and their sandboxed workers
  skaera-widgets/ the widget set
examples/         skaera-examples: cargo run -p skaera-examples --example <name>
vendor/           blade-graphics (Vulkan only), blade-util, blade-macros, kbvm, taffy
docs/             architecture.md: how the core is laid out and how a frame is made;
                  images.md, sandboxing.md, hdr.md, widgets.md;
                  hig.md: how to design an app on Skaera
```

[`docs/hig.md`](docs/hig.md) is the Human Interface Guidelines: the design
rules Aera and Skiff are built to, for any app built on Skaera.

[`docs/architecture.md`](docs/architecture.md) describes the core's folders
(`app/`, `window/`, `element/`, `layout/`, `text/`, `render/`, `input/`,
`platform/`, `executor/`), the seam between the core and the platform and
renderer crates, and how they fit together.

## Changes

Each commit after the first is one change; `git log --reverse` has the full
list, and each message says what changes and why. The first commit is the
pristine upstream crates, tagged `upstream/gpui-0.2.2`, so
`git format-patch upstream/gpui-0.2.2..main` exports the series.

**Linux Wayland only**: the macOS, Windows and X11 platforms, screen capture
(`scap`), the Metal renderer and blade-graphics' Metal, WebGL and GLES
backends are gone, with the `x11`, `macos-blade`, `screen-capture`,
`windows-manifest` and `runtime_shaders` features. The headless Linux client
stays, for `Application::headless` and for running without a Wayland display.
The core's examples left are `backdrop_blur`, `text_input` and
`window_shadow`, now in `examples/` with the widgets'.

**Kept to what Skiff and Aera use**: what gpui carried for other platforms
or for Zed alone is gone. From the platform traits and `App` and `Window`:
screen capture, app and dock menus (`Menu`, `MenuItem`, `OsMenu`), jump
lists and recent documents, hiding apps, macOS's native window tabs
(`SystemWindowTab`, `WindowOptions::tabbing_identifier`), the edited mark
and character palette, restarting (`App::restart`, `on_app_restart`), URL
scheme registration, the keyring (`write_credentials` and its kin, with
`oo7`), `path_for_auxiliary_executable`, a display's UUID and
`ElementId::Uuid` (with `uuid`). The inspector and its `inspector` feature
(with `#[derive_inspector_reflection]` and `skaera::inspector_reflection`),
and the `debug`/`debug_below` outlines, with `Element::source_location`
and the `InspectorElementId` `Element`'s methods took. Actions lose their
JSON schemas (`schemars` and every `JsonSchema` derive), deprecated aliases and documentation; key bindings
their `KeyBindingMetaIndex`. The list's scrollbar helpers, the test
contexts' `notifications`, `events` and `condition` helpers (with
`postage`), and other functions nothing called are gone too.

**Wayland**
- Native file drag and drop, both ways: `wl_data_device.start_drag` with the
  pointer-grab serial, copy/move `text/uri-list` plus XDG FileTransfer portal
  payloads, a shm drag icon, bounded incoming URI reads, live accept/decline, and
  an app-drawn drag over its own window.
- Clipboard: nonblocking writes, byte-exact text, bounded reads, file lists
  (`x-special/gnome-copied-files`) and HTML.
- `WindowKind::PopUp` as a pointer-anchored `xdg_popup` with an explicit grab
  (`WindowOptions::popup_anchor` for button menus).
- Input serial tracking for popup grabs that survives serial wraparound.
- Startup notification: the first window activates with `XDG_ACTIVATION_TOKEN`.
- App ID and title sent with `get_toplevel`; the initial commit waits for
  `map_window`.
- Drawing while the compositor withholds frame callbacks; an input region limited
  to the window plus a resize band; touchscreens as pointer input.
- wayland-rs's Rust backend instead of `libwayland-client`: windows draw into
  three images handed over as dma-bufs (tiled DRM modifiers where both sides
  take one, a sync file instead of a CPU wait) or copied into `wl_shm`. Portal
  parents through `xdg_foreign`.

**Accessibility**: GPUI's AccessKit support (zed#56065, with zed#57885 and
zed#57954) backported to 0.2.2 for Wayland.

**Pure Rust**: no HTTP client, no `stacksafe`, font matching by CSS rules instead
of font-kit, `kbvm` instead of `libxkbcommon`, Wayland-only default features,
`test-support` without `gpui_util`'s test helpers (they need `git2`, and so
libgit2's C, for a Zed-only `TempTree`).

**Everything in one place**: the crates gpui pulled from crates.io that
came with it, Zed's helpers and blade's, are here, so nothing comes from
Zed or blade on crates.io. Zed's are part of our crates: `gpui_macros` is
`skaera-macros`, with `derive_refineable`; `collections`, `refineable`,
`sum_tree` and `util` are in `skaera-core`'s `util/`. Blade's `blade-util` and
`blade-macros` are in `vendor/`. Each is cut to what gpui uses. `util` keeps `ArcCow`,
`ResultExt`, `TryFutureExt::log_tracked_err`, `defer`, `post_inc`, `measure`
and `debug_panic!`; Zed's paths, shell, archive, markdown, JSON-merging and
test helpers are gone. `sum_tree` loses `TreeMap`, `TreeSet`, the
rayon-parallel builders and the editing methods gpui never calls;
`Refineable` loses `Cascade`, `is_superset_of` and `subtract`;
`collections` drops the `IndexMap` aliases. Zed's `perf`, `util_macros`
(only `#[perf]`, for two tests) and `semantic_version` (re-exported, used by
nothing) are gone. Every manifest is written by hand.

**Rendering and text**: atlas sampling clamped to the tile, path gradients over
the whole path, antialiased far edges, unrounded layout and sprite bounds, SVG
icons rasterized at their device-pixel size, glyph advances on whole pixels,
truncation by the laid-out line with cached truncation points, box shadows
drawn only outside their element (as CSS does, so translucent or frosted
elements don't show their own shadow).

**Layout**: text has a min-content width, its widest word, as CSS's: a
text that can wrap shrinks to the room a row or a column with only a
maximum width leaves it, where it was measured unwrapped and pushed its
parent wider (`LineWrapper::min_content_width`). Taffy is our copy in
`vendor/taffy`, with a fix to its layout cache: a full-width child of a
block under a flex column kept its least width (`vendor/taffy/PATCHES.md`).

**Input**: mouse-wheel notches in scroll containers glide in over a few frames
instead of jumping (a tenth at once, the rest easing out, the total distance
kept, at most 480 px queued per axis); touchpads and other precise devices pass
through unchanged and cancel a glide (`element/wheel_motion.rs`). Content that shrinks under the scroll position (a tab
switched to a shorter one, rows removed) settles the offset at the new end over
240 ms, eased out, instead of jumping there; a resize of the container, and
scrolling into the end, still clamp at once. Whatever moves it, scrolled
content is drawn on whole device pixels while the exact offset is kept
(`wheel_motion::on_device_pixels`): at a fraction of a pixel, glyphs (drawn
on whole pixels on Linux) and the quads and images around them moved by
different amounts from frame to frame, and edges and images went soft.

**Rounded content masks**: an element that clips its overflow clips its
children to its own rounded corners (inside a border, to the border's inner
curve), as CSS `overflow: hidden` with `border-radius` does. `ContentMask` has
`corner_radii`, and `corner_bounds`, the rounded shape those radii belong
to. Nested masks intersect keeping each corner's rounding where that corner
is shared (the larger, if both); a side with no rounded corner of its own
reaches as far as the shape rounding the opposite side did, so an element cut
across by another's edge (a cover half under a list's end) keeps its corners'
radius however little of it shows, rather than having them squeezed to the
part that shows. The rectangle still clips in the vertex stage; every Blade
fragment shader (quads, shadows, underlines, sprites, paths, backdrops,
dma-buf frames) multiplies in the antialiased coverage of the rounded shape,
at no cost where the mask is square. `ContentMask::new(bounds)`
makes a square mask and `ContentMask::rounded(bounds, radii)` a rounded one;
struct literals need `corner_radii` and `corner_bounds` (or
`..Default::default()`).

**Scroll shadows**: `scroll_shadow(id, scroll_handle, ShadowEdge::Top |
Bottom, color)` draws a shadow falling from an edge of a scrolled area, as
GNOME's headers and footers cast one only while content has scrolled beneath
them: a gradient from `color` to clear, its strength rising smoothly over
the first 24 points scrolled past that edge and easing there over 240 ms
(`SHADOW_FADE`, cubic ease out), so a notch that jumps past still fades it
in and scrolling back fades it out (`element/scroll_shadow.rs`). It's a
`canvas`: the caller places and sizes it (absolutely, a few points tall,
along the edge of a `relative` container over the scrolled area) and
chooses its colour.

**API additions**: `capture_scroll_wheel`, public `SvgRenderer`,
`Window::start_file_drag` and the drag hooks, `VisualTestContext::a11y_nodes`;
`Window::refresh_rate`, the refresh rate of the display a window is on (a
Wayland output's current mode; `PlatformDisplay::refresh_rate`); and
`KeyDownEvent::keycode` and `KeyUpEvent::keycode`, the key's place on the
keyboard whatever its layout, the X keycode the compositor sent (`None`
for a key an input method or a test made).

**Text with Inter's variable font.** One file draws every weight at its own
weight (cosmic-text 0.19 sets its `wght` axis when shaping and drawing),
rather than the nearest of three static cuts or a thinner one thickened.
`skaera::widgets::FONT_FAMILY` names it ("Inter Variable"). Text is drawn
as GTK draws it: glyphs hinted to the pixel grid vertically (as GNOME's
"slight" hinting), placed on whole pixels, their coverage blended as it is,
without the gamma and contrast changes Zed made to imitate Windows
(`SKAERA_FONTS_GAMMA` and `SKAERA_FONTS_GRAYSCALE_ENHANCED_CONTRAST` still
set them).

**The pointer leaving a window** leaves everything in it: the window
forgets the pointer's last place until it moves in again, so nothing in it
is hovered (no hitbox, no hover style), and an element's `on_hover`
listener hears `false`, as it does when the pointer moves off it.

**Tests type as a keyboard does**: `simulate_keystrokes` and
`simulate_input` press each key and let it go (a `KeyUpEvent` through the
window's input), running until parked after each, so widgets that act on a
key's release (Enter and Space on a button) answer them.

**Backdrop blur** ("frosted glass", CSS `backdrop-filter: blur()`):
`.backdrop_blur(px(radius))` on any `Styled` element (or the Tailwind-scale
`backdrop_blur_xs` … `_3xl`, `_none`) blurs what's painted beneath it, tinted
by the element's own translucent `bg` and clipped to its rounded corners and
content mask; `Window::paint_backdrop_blur` does the same for custom elements.
It follows the Filter Effects 2 draft: the radius is the Gaussian's standard
deviation, the input is the element's clipped border box, and the blur reads
past its edges in mirror edge mode. The scene orders it like any other
primitive (`Backdrop`, `PrimitiveBatch::Backdrops`); the Blade renderer copies
each box out of the frame, downsamples it, blurs it with a separable Gaussian
and mixes it back in, between two halves of the main pass, so the cost follows
the elements' area (tens of microseconds for a screen of badges; nothing on
frames without backdrops). The blur works in half floats and its result is
dithered by half a level as it's written to the 8-bit frame, so a blur of a
smooth backdrop doesn't band.
`cargo run -p skaera-examples --example backdrop_blur` shows it.

**Glass and the desktop's blur**: `.glass(tint)` is frosted glass with
sensible defaults: a 48px backdrop blur, the tint covering half of it when
dark and 62% when light, inside a hairline white rim. In a see-through window
(`Transparent` or `Blurred`) every element with a backdrop blur also asks the
compositor to blur the desktop behind it, in its rounded shape, so glass over
the desktop shows it blurred (`ext-background-effect-v1`, GNOME 51; KDE's
blur too). A `Blurred` window's blurred area takes the corners of the first
visible quad covering it, its background; `Window::set_background_corner_radius`
overrides them.

**A text field** (`skaera::widgets::TextInput`, in `skaera-widgets`'
`text_input.rs`, on the core's public input API): one line, complete
enough to use as it is, behaving as GTK's entries do: moving and deleting by
character and word, Shift to select, Home and End, undo and redo, the
clipboard and (on Linux) the primary selection with middle-click paste,
double-click word and drag-by-word, triple-click all, edge scrolling while
dragging, input-method composition, a password mode, and a caret that blinks
as the desktop sets it (`App::cursor_blink`, GNOME's `cursor-blink`
settings). Its keys bind themselves the first time one is made (context
`TextInput`); colours come from the text style, or `TextInputStyle` as a
global; it reports `TextInputEvent`s, and can let Enter and Escape go on to
the keys around it (`pass_enter_and_escape`). It can start with part of its
text selected (`with_selection`), and `TextInput::passive` draws it without
taking input, as it fades out. It draws only its line, for the app to frame.

**The desktop's settings from the first frame**: on Linux the portal is
asked before the first window opens (waiting at most 250 ms), so
`window_appearance()` and `cursor_blink()` are right from the start rather
than defaults until its answer arrives.

**Startup and frames that cost less**: the system's fonts load and the
portal is read on threads of their own while the GPU starts, rather than
one after another (an example's first frame came about 85 ms after start
in a release build, now about 57; 555 ms in a debug build, now 433). Every window shares its context's render
pipelines, made once for each kind of frame and only when a frame is first
drawn: a window made see-through and then opaque before its first frame
compiled the shaders twice, and every popup menu compiled them again (14
ms in a release build, 95 in a debug one). Animations (`with_animation`,
so the spinner) and the widgets' sweep ask for frames only while they can
be seen, and an animated picture redraws when its next frame is due rather
than at every frame of the display. `SKAERA_MEASUREMENTS=1` prints startup
steps (`startup: first frame drawn at 61.4 ms`) as well as each frame's
time. `examples/scroll_bench.rs` times frames while scrolling a library of
600 covers and a list of 50,000 files, and `skaera-widgets`'
`tests/frame_budget.rs` keeps allocations a frame within budgets and checks
that a still window asks for no frames.

**Text shadows** (CSS `text-shadow`): `.text_shadow(color, offset, blur)` on
any `Styled` element (and `text_shadow_none`) draws a soft shadow under its
text's glyphs, following the letters rather than their box: each glyph's
coverage mask, padded by three standard deviations and blurred by a separable
Gaussian on the CPU, is kept in the sprite atlas (`AtlasKey::BlurredGlyph`) and
drawn in the shadow's color before the line itself (`paint_line_shadow`), so
no glyph's shadow falls over its neighbour. `Window::paint_glyph_shadow` does
one glyph for custom elements. `blur` is the Gaussian's standard deviation;
`TextStyle::shadow` cascades like the text's color. Every renderer draws it,
being monochrome sprites.

**Other processes' GPU frames** (Linux): `Window::paint_dma_buf(bounds,
DmaBufFrame)` draws a frame another process drew on the GPU and shared as a
single-plane BGRA dma-buf laid out by a DRM format modifier (Chromium off
screen, for example), stretched to the bounds, without copying it.
The scene carries it as a `PaintSurface`; the Blade renderer imports each
buffer once, by the frame's `key` (producers cycle a few), readies it for
sampling before the frame's passes, samples it in `fs_surface_rgba`
(premultiplied, as Chromium and the compositor keep it), clipped to the
content mask's rounded corners like everything else drawn, and frees an
import that goes 120 frames undrawn.

**blade-graphics**: dma-buf export of render targets (linear, dedicated memory,
row pitch), `submit_with_sync_file`, DRM format modifier images, and
`import_dma_buf_texture` for a dma-buf made elsewhere, with its explicit
plane layout and only the memory types the buffer allows
(`vendor/blade-graphics/src/vulkan/dma_buf.rs`). Its `PATCHES.md` lists every
change.

**kbvm**: its X11 and RMLVO registry modules, which only features Skaera
never enables built, are gone (`vendor/kbvm/PATCHES.md`).

**Images** (`docs/images.md`): `img()` loads paths, embedded assets and
`Image`s through a shared loader: decoded off the main thread at the size
they're drawn (scaled in linear light), newest first, cancelled when they
leave the screen before decoding, and cached by source and size with a
memory budget. JPEG XL (jxl-rs) and APNG join PNG, JPEG, WebP, GIF and SVG;
WebP, GIF, APNG and JPEG XL animate; ICC profiles are converted to sRGB
(moxcms) and JPEG's EXIF orientation applied. `decode_image` is public.
The decoders live in `skaera-decode`, and everything but pictures compiled
into the app decodes in sandboxed worker processes (`docs/sandboxing.md`):
apps call `skaera::sandbox::dispatch()` first in `main`.
`crates/skaera-decode/tests/fixtures/animated.jxl` is from jxl-rs's test data
(BSD-3-Clause, the JPEG XL Project Authors).

**HDR** (`docs/hdr.md`): on a display the desktop runs in HDR, windows are
drawn in 16-bit float, linear light, and described to the compositor
through `wp_color_manager_v1` (`wayland-protocols` 0.32); the interface
stays at SDR reference white, and HDR JPEG XLs and PNGs (PQ, HLG) are drawn
at their true brightness, tone mapped to the display's peak.
`Window::display_colour` says what a window is drawn in.

**Firmer seams**: the platform and renderer traits are a documented public
module, `skaera::platform` (`Platform`, `PlatformWindow`, `PlatformDisplay`,
`PlatformTextSystem`, `PlatformAtlas`, the `Scene` and its primitives), and
the Wayland platform and the Blade renderer are crates of their own,
`skaera-wayland` and `skaera-render`, so `skaera-core` depends on neither
Wayland nor Blade. The core's `Application::with_platform` takes the
platform; `skaera::Application::new` passes the Wayland one, so apps are
unchanged. The core's `wayland` feature is gone.

Environment variables and metadata names carry a `SKAERA_` or `skaera:`
prefix: `SKAERA_SHM_FRAMES`, `SKAERA_LINEAR_FRAMES`, `SKAERA_HEADLESS`,
`SKAERA_DUMP_FRAMES` (a folder: each window's newest frame written there as a PNG, twice a second, for checking what's on screen without a screenshot), `SKAERA_WINDOW_SIZE` (`<width>x<height>`: windows open at that size, for checking how views adapt, a phone's say), `SKAERA_DEVICE_ID`, `SKAERA_PATH_SAMPLE_COUNT`, `SKAERA_FONTS_GAMMA`,
`SKAERA_FONTS_GRAYSCALE_ENHANCED_CONTRAST`, `SKAERA_MEASUREMENTS`,
`SKAERA_NO_SANDBOX`, `SKAERA_HDR` (`docs/hdr.md`), and the
`skaera:files:*` and `skaera:clipboard:html` clipboard metadata.

## Crates and licenses

| Directory | Upstream | License |
| --- | --- | --- |
| `crates/skaera-core/` | crates.io `gpui` 0.2.2 (zed-industries/zed `69e2130`, `crates/gpui`) | Apache-2.0 (`crates/skaera-core/LICENSE-APACHE`, `LICENSE-APACHE`) |
| `crates/skaera-wayland/`, `crates/skaera-render/` | moved out of `skaera-core` (gpui's `platform/linux/` and `platform/blade/`) | Apache-2.0 (each crate's `LICENSE-APACHE`), as `skaera-core` |
| `vendor/blade-graphics/` | crates.io `blade-graphics` 0.7.0 (kvark/blade `896b1cc`) | MIT (`LICENSE-MIT`) |
| `vendor/kbvm/` | crates.io `kbvm` 0.2.0 (mahkoh/kbvm `c590a12`) | MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`) |
| `vendor/taffy/` | crates.io `taffy` 0.9.0 (DioxusLabs/taffy `599b1b7`) | MIT (`vendor/taffy/LICENSE.md`) |
| `crates/skaera-macros/`, and in `crates/skaera-core/src/util/` `collections.rs`, `refineable.rs`, `sum_tree/`, `helpers.rs` and `arc_cow.rs` | crates.io `gpui-macros`, `gpui_collections`, `gpui_derive_refineable`, `gpui_refineable`, `gpui_sum_tree`, `gpui_util` 0.2.2 (zed-industries/zed) | Apache-2.0 (`crates/skaera-macros/LICENSE-APACHE`, `crates/skaera-core/LICENSE-APACHE`) |
| `vendor/blade-util/`, `vendor/blade-macros/` | crates.io `blade-util` 0.3.0, `blade-macros` 0.3.0 (kvark/blade) | MIT (`LICENSE-MIT`) |
| `crates/skaera/` | None: new | MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`) |
| `crates/skaera-decode/` | None: new (the decoders moved out of `skaera-core`'s `images/`) | Apache-2.0 (`LICENSE-APACHE`), as `skaera-core` |
| `crates/skaera-widgets/` | None: moved in from Skiff and Aera; `src/text_input.rs` started from gpui 0.2.2's `examples/input.rs` | MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`), but `src/text_input.rs` Apache-2.0 as gpui's; its Inter fonts are OFL (`assets/fonts/LICENSE-OFL.txt`), and eight of its icons Lucide's, ISC (`assets/icons/LICENSE-Lucide.txt`) |
| `examples/` | `window_shadow.rs` is gpui 0.2.2's; the rest are new | Apache-2.0 (`LICENSE-APACHE`) |

Changes to each crate are offered under that crate's license.

## Widgets

`crates/skaera-widgets` holds the ready-made pieces Skiff and Aera share,
built on `skaera-core`: so far the foundations, `Style` (the design tokens as a global,
following the desktop's colour scheme and accent), motion, press and hover
fills, the focus ring, shared icons and the Inter typeface; then the window's
frame (`skaera::widgets::window`: the shadow's room, the outline, resize edges,
GNOME's window buttons and title bar double click) and `HeaderBar`. An app
calls `skaera::widgets::init` before its first window. Its tests: `cargo
test -p skaera-widgets`; to see the header bar, `cargo run -p
skaera-examples --example header_bar`, the preference groups, rows and
dialog (`skaera::widgets::preferences`), `cargo run -p skaera-examples
--example preferences`, and an app's About dialog
(`skaera::widgets::about`), `cargo run -p skaera-examples --example about`.
`controls`, `dialogs` and `text_input` show the rest.

The core gained `Hitbox::is_topmost` for it: a header's backdrop tells a press
on its own empty space from one on a control drawn over it, so a double
click on a button never maximizes the window.

## Using it

Depend on the `skaera` crate by path or git; nothing needs patching:

```toml
skaera = { path = "../skaera/crates/skaera" }
# or
skaera = { git = "https://github.com/Mars7x/skaera", rev = "<commit>" }
```

Its features: `test-support` (test contexts,
`#[skaera::test]` and the widgets' test helpers) and `frozen-clock`
(motion's clock stands still until a test moves it on; for tests only).

## Building and testing

```sh
cargo build -p skaera
cargo test --workspace
cargo check --workspace --examples
cargo run -p skaera-examples --example controls
```

`rust-toolchain.toml` pins Rust 1.100.0. The workspace members are the
crates in `crates/`, `examples/`, and `vendor/`'s blade crates; `kbvm` and
`taffy` are built as dependencies but aren't members (`kbvm`'s tests read
files the published crate doesn't ship). Never run `cargo fmt --all` or rustfmt over
the whole tree: the code from gpui and the vendored crates isn't
rustfmt-clean, so a blanket format would bury real changes.

CI (`.github/workflows/ci.yml`) runs on every push and pull request, on
Ubuntu with Rust 1.100.0: `cargo clippy --workspace --all-targets`, failing
on any warning in `crates/` or `examples/` (the vendored blade crates keep
upstream's), and `cargo test --workspace`. Nothing built links more than
libc, so a build needs only Rust; the tests want `pkg-config`, the XKB data
(`xkb-data`, `xkeyboard-config`) and a system font. No test needs a GPU.
