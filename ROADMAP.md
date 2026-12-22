# Roadmap

What Skaera doesn't do yet, found in the review before 0.1.0 and left for
later releases. Each is its own piece of work; none is started.

## Widgets

- **Multi-line text view** (GtkTextView): `TextInput` is one line only.
- **Tabs**: a tab bar, tab view and tab overview (AdwTabBar, AdwTabView,
  AdwTabOverview).
- **Indicator dots** for `Pager` (AdwCarouselIndicatorDots).
- **Bottom sheet** (AdwBottomSheet).
- **Window title** with a subtitle (AdwWindowTitle).
- **Moving events by keyboard and drag** in `MonthView` and `WeekView`.
- **Dropdown** on its own (GtkDropDown), and a model and menu built into
  `ComboRow` rather than one the app opens.
- **Resizable and reorderable columns** in `ColumnView`.
- **Variable-height rows** in self-scrolling `ListView`/`GridView` (they
  need one row height; in-page mode doesn't).
- **ScrolledWindow focusable by itself** when nothing in it is: needs the
  core to say whether an element's subtree holds a tab stop (it's opt-in,
  `ScrolledWindow::keyboard`, until then).

## Input

- Dragging with a finger what a mouse drags: `Scale`s, scroll bars, text
  selections and the window by its header (a finger's drag scrolls).
- Pinching and rotating, touchpad gestures of three fingers or more, and
  tablet/pen input.
- Dropping text, URIs and other types from other apps (only file paths
  now).
- Pointer lock and confinement; changing a window's minimum and maximum
  size after it's made.
- Reading the clipboard without blocking the UI thread (it waits up to
  300 ms for a paste's first data).

## Text

- Glyph positions in accessibility text runs (`character_positions`,
  `character_widths`), so a screen reader can show where each character is.
- The desktop's own UI font from the settings portal, feeding the core's
  default.

## Wayland and rendering

- Explicit sync (`linux-drm-syncobj-v1`), which NVIDIA's driver needs.
- dma-buf feedback (`zwp_linux_dmabuf_v1` v4), to draw on the GPU the
  compositor uses on laptops with two.
- `wp_presentation` timing, `idle-inhibit`, `keyboard-shortcuts-inhibit`,
  `xdg-toplevel-icon`, `xdg-session-management`, `xdg-dialog` (modal hint)
  and `xdg-system-bell`.
- Partial redraws: the renderer knows what changed (`take_damage`) and the
  compositor is told, but every frame is still drawn whole.
- Recovering from a lost GPU by making a new context (the app stops with a
  message now).
- Folding `LinuxClient` (Wayland and headless) into the platform.

## Project

- A `rustfmt` pass over the tree, then a formatting check in CI.
- More tests for `skaera-core` (133 for about 51,000 lines).
