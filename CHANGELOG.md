# Changelog

## 0.1.0 (2026-12-16)

The first release. Skaera is a UI toolkit for Linux Wayland and the widget
set Skiff and Aera share. It began as a fork of Zed's GPUI 0.2.2
(`upstream/gpui-0.2.2`) and is now its own project: Wayland only, drawn with
Vulkan through Blade into dma-buf frames, in SDR or HDR, with libadwaita-style
widgets, accessibility through AccessKit and pictures decoded in sandboxed
worker processes. `git log upstream/gpui-0.2.2..v0.1.0` has every change, one
a commit.

What follows is what changed in the review before this release.

### Fixed

- **Pictures from outside the app load again.** Decode workers were allowed
  4 open descriptors; Linux counts a user's descriptors in flight on sockets
  against that, so on a desktop every reply failed. They may hold 4096.
- **A release build without `sandbox::dispatch()` no longer decodes outside
  the sandbox:** pictures from outside the app fail with
  `DecodeError::Sandbox` (`SKAERA_NO_SANDBOX=1` allows it). Debug builds warn.
- **Decode workers:**
  - They start with the environment cleared.
  - One whose reply is invalid is killed.
  - The app refuses frames larger than it asked for.
  - The in-process path is held to the same memory limit.
- **A lost GPU no longer hangs the app at full CPU;** it stops with a
  message, as it does when there's no Vulkan at all (which panicked before).
- **The texture atlas:** removing a picture frees its tile, no longer
  destroys a texture a frame in flight reads, and no longer panics on
  pending uploads.
- **A dash array of zero or negative lengths** no longer loops forever.
- **Monitors:** scale, resolution and refresh changes after startup reach
  windows, and unplugged monitors go away.
- **Smaller fixes:**
  - The fractional-scale object and the seat's devices no longer leak.
  - Pasting no longer panics when the compositor's socket is full.
- **Text:**
  - It is laid out for the window's scale, so letters sit evenly at 1.5×.
  - Lines wrap by Unicode's rules in every script.
  - Minimum widths are no longer a pixel too wide per character.
  - Caret placement and hit testing work in right-to-left text.
  - Aligned text paints its underline and background where it is.
  - A missing font no longer panics.
- **Accessibility:**
  - A list's autoscroll no longer duplicates nodes.
  - A cached view keeps its nodes.
  - A screen reader starting mid-frame no longer crashes AccessKit.
- **Keyboard:**
  - Escape in a list goes on when nothing is selected, and Escape in a
    dialog's field closes the dialog.
  - SpinButton keeps typed text on leaving.
  - Input-method text can't put a newline in a one-line field.
  - Clearing a search can be undone.
- **Macros** give spanned compile errors rather than panicking.

### Faster and lighter

The same program measured on this release, on Skaera before the review, and
on GPUI 0.2.2. Release builds ran in a headless sway (1920×1080) on an AMD
GPU (radv), several runs each:

| | GPUI 0.2.2 | Skaera before | 0.1.0 |
| --- | --- | --- | --- |
| CPU per frame, 1,500 changing text cells | 43.2 ms | 31.7 ms | 25.8 ms |
| Frames a second, same | 23 | 31 | 38 |
| CPU per frame, 200 cells (display-paced) | 5.3 ms | 3.95 ms | 2.67 ms |
| CPU while idle | 3.8 ms/s | 3.3 ms/s | 0 |
| First frame | 63 ms | 37 ms | 34 ms |
| Memory, 1,500 cells | 116 MB | 131 MB | 121 MB |

- **An idle window asks the compositor for nothing:** no frame callbacks
  and no commits until something changes, where it used to wake at the
  display's refresh rate.
- **A suspended (hidden) window draws nothing.**
- **The compositor is told only what changed in a frame** (damage
  rectangles), and the screen reader only the accessibility nodes that
  changed.
- **Element ids** are an 8-byte hash, not a 1.3 KB path copied six times per
  element each frame.
- **A changed text keeps its layout nodes and its ancestors'.**
- **Text shaping** reuses shaped words and its buffers, and glyphs render
  once without being cached twice.
- **The scene keeps each primitive once.**
- **Windows share one sprite atlas.**
- **GPU memory:**
  - Path textures are made only when a path is drawn, at its size.
  - Resizing makes new frames only in 128-pixel steps.
  - Upload buffers give memory back.
  - Blur textures go when blurring stops.
- **Widgets:**
  - The scrollbar and caret stop redrawing while waiting.
  - Long lazy lists build only what's near the screen.
  - The desktop's settings are read in one call.
- **Builds:** release builds use thin LTO and one codegen unit.

### Added

- `A11yText` / `aria_text`: a field's text, caret and selection for screen
  readers; `TextInput` uses it.
- `ScrolledWindow::keyboard`, `SearchDelay` (searching once typing pauses),
  `TextInput::clear` (undoable) and `has_selection` on lists, grids and
  tables.
- `Font::fallbacks` is honoured. `.SystemUIFont` is the desktop's interface
  font. Colour emoji work in any colour font.
- CI on GitHub Actions (clippy with `-D warnings`, tests).
- `rust-version = "1.100"`.
- Fewer duplicate dependencies.
- `docs/architecture.md` on caching views.
- `ROADMAP.md`: what isn't done yet.

### Changed

- `PlatformWindow::completed_frame` takes `wants_another`, and
  `a11y_tree_update` takes an `A11yUpdate`.
- `GlobalElementId` no longer derefs to its path.
- `Application::on_open_urls` and `on_reopen` take and return the app.
- `LazyRows::made` takes a maker and builds rows lazily.
- Lists, grids and tables need `.has_selection(..)` for Escape to clear a
  selection.
- `Desktop::read` waits at most 250 ms.
- The caret blinks rather than fading.
- Removed:
  - `skaera::background_executor`
  - `App::window_stack` and `App::app_path`
  - `TitlebarOptions`' macOS fields
  - the Zed font aliases
