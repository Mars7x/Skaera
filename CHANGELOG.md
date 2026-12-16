# Changelog

## 0.1.0 (2026-12-16)

The first release. Skaera is a UI toolkit for Linux Wayland and the widget
set Skiff and Aera share. It began as a fork of Zed's GPUI 0.2.2 (tagged
`upstream/gpui-0.2.2`, the first commit) and is now its own project. This
entry is everything that differs from GPUI 0.2.2;
`git log upstream/gpui-0.2.2..v0.1.0` has each change as its own commit.

### Platform: Linux Wayland only

- **Removed:**
  - macOS, Windows and X11 platforms
  - the Metal renderer, and blade-graphics' Metal, WebGL and GLES backends
  - screen capture (`scap`)
  - the HTTP client, `stacksafe` and the inspector
  - Zed's leftovers for other platforms

  The headless client stays, for `Application::headless` and for running
  without a display.
- **Pure Rust:**
  - The Wayland protocol backend.
  - The keyboard, through kbvm instead of libxkbcommon.
  - Fonts, matched without font-kit.

  A built app links only libc; Vulkan is loaded at run time.
- **Frames:**
  - Frames reach the compositor as dma-bufs in the GPU's own tiled layout,
    handed over with a sync file rather than waiting on the GPU.
  - `wl_shm` is the fallback where dma-bufs can't be used.
  - The compositor is told only the rectangles that changed.
  - An idle window asks the compositor for nothing: no frame callbacks and
    no commits until something changes.
  - A suspended (hidden) window draws nothing.
  - A window keeps drawing when the compositor withholds frame callbacks.
- **Windows and popups:**
  - Popups are native `xdg_popup`s, placed by `WindowOptions::popup_anchor`.
  - Toplevels get their app id and title at creation.
  - The input region is the window plus a resize band.
  - `Window` comes forward with an `xdg_activation` token another program
    hands over, and the launcher's startup notification completes.
- **Monitors:** scale, resolution and refresh changes after startup reach
  windows, and unplugged monitors go away.
- **Drag and drop and clipboard:**
  - Native file drag and drop, offering Copy and Move.
  - Offers are accepted or declined live, and an app can draw its own drag
    image.
  - The clipboard writes without blocking, reads byte-exact text within
    limits, and never panics on a full socket.
- **Input:** touchscreens work as a pointer.
- **Desktop settings, through the portal:**
  - the colour scheme, from the first frame
  - reduced motion
  - the caret blink
  - the interface font

  Links open only through the portal.
- **HDR:** Wayland colour management and 16-bit output. A window is drawn
  in HDR only while it shows an HDR picture; the interface itself stays
  plain sRGB. Apps can read the display's brightness (`docs/hdr.md`).
- **No GPU:** without Vulkan, or after losing the GPU, the app stops with a
  plain message rather than panicking or hanging.

### Drawing

- **Vulkan through Blade only**, with the renderer in its own crate.
- **New effects:**
  - Backdrop blur (frosted glass), without banding, with a switch to turn
    it off (`style::allow_blur`).
  - Soft text shadows.
  - Box shadows drawn only outside their element.
- **Masks and shapes:**
  - Rounded content masks whose corners keep their curve when cut.
  - Path gradients that span the whole path.
  - Paths blended over what's under them.
- **Embedding:** `SurfaceView` draws another process's live dma-buf frames,
  clipped to rounded masks.
- **Sharper edges:**
  - The far edges of quads and images are antialiased.
  - Sprites sample only their own atlas tile.
  - Borders mix into their fill premultiplied.
  - SVG icons are rasterized at their exact device-pixel size.
  - Moving things move by whole pixels.
- **Zoom:** `Window::with_element_zoom` scales a layer about its centre.
- **Memory:**
  - Windows share one sprite atlas.
  - Removing a picture frees its tile.
  - Path textures are made only when a path is drawn.
  - Resizing reallocates frames in 128-pixel steps.
  - Upload buffers give memory back.
- **Debugging aids:**
  - `SKAERA_DUMP_FRAMES` writes each window's newest frame to a PNG.
  - `SKAERA_WINDOW_SIZE` opens windows at a given size.
  - `SKAERA_MEASUREMENTS` prints CPU and GPU times per frame.

### Text

- **Shaping:**
  - cosmic-text 0.19 shapes text, with Inter as the bundled design font.
  - Text is drawn as GTK draws it.
  - libadwaita's title levels are in the type scale.
- **Font selection:**
  - `.SystemUIFont` is the desktop's interface font.
  - `Font::fallbacks` is honoured.
  - Colour emoji work in any colour font.
- **Layout:**
  - Text is laid out for the window's scale, so letters sit evenly at
    fractional scales.
  - Lines wrap by Unicode's rules (UAX #14) in every script.
  - Caret placement and hit testing work in right-to-left text.
- **Truncation:** truncated lines keep their runs and are cached per width.
- **Speed:** shaped words are reused across lines and frames.

### Pictures

- **A shared loader:** `img()` decodes at the size shown, off the main
  thread, with a cache that keeps to a memory budget (`docs/images.md`).
- **Sandboxed decoding (`skaera-decode`):**
  - Pictures from outside the app decode in sandboxed worker processes:
    seccomp, Landlock, `no_new_privs`, resource limits, a cleared
    environment and one source per worker (`docs/sandboxing.md`).
  - A release build that doesn't call `sandbox::dispatch()` refuses them.
- **Formats:**
  - PNG, JPEG, WebP, GIF, SVG, Windows icons, and JPEG XL (through jxl-rs).
  - HDR JPEG XL and PNG.
  - The `image` crate is built with only the formats used.

### Layout, scrolling and motion

- **Layout:** it's kept from one frame to the next; a changed text keeps
  its nodes and its ancestors'.
- **Scrolling:**
  - Mouse-wheel notches glide.
  - Touchpads fling.
  - Scrolling settles over 240 ms, on whole device pixels.
  - Scroll shadows fall from a scrolled area's edges.
  - `div` gains `capture_scroll_wheel`.
- **Motion:** one motion clock drives scrolling, animations and widgets,
  following the desktop's reduced-motion setting. Off-screen animations
  idle.

### Accessibility, focus and keys

- **AccessKit (backported from GPUI):**
  - Widgets use libadwaita's names.
  - The screen reader gets only the nodes that changed.
  - Cached views keep their nodes.
  - Fields give their text, caret and selection (`aria_text`, `A11yText`).
- **Arrow keys:** they move the focus by where things are on screen
  (`Window::focus_toward`), keeping to the pane they're in, ready for a
  controller's d-pad.
- **Tab:** moves between focus sections in the order they're painted.

### Widgets (`skaera-widgets`, as `skaera::widgets`)

libadwaita-style, following the Human Interface Guidelines in `docs/hig.md`:

- **Navigation:**
  - ToolbarView, NavigationView, split views and view switchers
  - Sidebar, Clamp, PathBar and ActionBar
  - HeaderBar
  - adapting to phone widths
- **Menus:** PopoverMenu (with native context popups), MenuButton,
  SplitButton, Popover and ShortcutLabel.
- **Inputs:**
  - Button (with `pill`), TextInput, Entry, PasswordEntry, SearchBar (with
    `SearchDelay`)
  - CheckButton and rows, Switch, ToggleGroup (with `round`), LinkButton
  - SpinButton, Scale, ExpanderRow
- **Collections:**
  - ScrolledWindow with kinetic scrolling and an opt-in keyboard
  - windowed ListView, GridView and ColumnView, with selection
  - drag-and-drop visuals and lazy rows
- **Dialogs:**
  - Dialog, AlertDialog, ShortcutsDialog and the Preferences dialog (with
    ColourRow)
  - bottom sheets on phones
  - an About window
- **Feedback:**
  - Toast, Banner, Tooltip, StatusPage, ProgressRow, StatusIndicator,
    LevelBar
  - Avatar, Badge and Tag

### Faster and lighter

The same program on this release, on Skaera just before its pre-release
review, and on GPUI 0.2.2: release builds in a headless sway (1920×1080) on
an AMD GPU (radv), several runs each.

| | GPUI 0.2.2 | Skaera before review | 0.1.0 |
| --- | --- | --- | --- |
| CPU per frame, 1,500 changing text cells | 43.2 ms | 31.7 ms | 25.8 ms |
| Frames a second, same | 23 | 31 | 38 |
| CPU per frame, 200 cells (display-paced) | 5.3 ms | 3.95 ms | 2.67 ms |
| CPU while idle | 3.8 ms/s | 3.3 ms/s | 0 |
| First frame | 63 ms | 37 ms | 34 ms |
| Memory, 1,500 cells | 116 MB | 131 MB | 121 MB |

Besides what's above:
- **Element ids** are an 8-byte hash rather than a path of up to 32 ids.
- **The scene keeps each primitive once.**
- **Pipelines and fonts:** GPU pipelines are made lazily, and fonts and
  portal settings load alongside the GPU's start.
- **Lazy lists** build only what's near the screen.
- **Release builds** use thin LTO and one codegen unit.

### Fixed from GPUI 0.2.2

- A dash array of zero or negative lengths no longer loops forever.
- The texture atlas no longer panics on a removed texture's pending
  uploads, nor destroys a texture a frame in flight reads.
- A missing fallback font no longer panics, and `line_clamp(0)` no longer
  underflows.
- Mouse listeners are no longer overwritten when a listener draws a frame.

### Project

- **Crates:**
  - `skaera` is the crate apps depend on.
  - `skaera-core` (with Zed's helper crates folded in), `skaera-wayland`,
    `skaera-render`, `skaera-decode`, `skaera-macros` and `skaera-widgets`
    sit behind it.
  - Third-party code with our patches is in `vendor/`, each crate with a
    `PATCHES.md`.
- **Macros:** they give spanned compile errors, with compile-fail tests.
- **Builds:** CI on GitHub Actions (clippy with `-D warnings`, tests), and
  `rust-version = "1.100"`.
- **Docs:** `docs/` has the architecture, the HIG, and pictures,
  sandboxing, HDR and widget references. `ROADMAP.md` lists what isn't done
  yet.

### API changes from GPUI 0.2.2

- **Renamed:**
  - `gpui` is `skaera`.
  - `gpui::platform` is `skaera::platform`.
  - `gpui_macros` is `skaera-macros`.
- **Entry point:** apps call `skaera::sandbox::dispatch()` first in `main`,
  then `skaera::Application::new()`.
- **Changed signatures:**
  - `Application::on_open_urls` and `on_reopen` take and return the app.
  - `PlatformWindow::completed_frame` takes `wants_another`.
  - `PlatformWindow::a11y_tree_update` takes an `A11yUpdate`.
- **`GlobalElementId`** is a hash and no longer derefs to its path.
- **Removed:**
  - `App::window_stack` and `App::app_path`
  - `TitlebarOptions`' macOS fields
  - the Zed font aliases (`.ZedSans`, `.ZedMono`)
  - action schemas and the inspector
