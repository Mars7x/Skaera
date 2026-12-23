# Roadmap

What Skaera doesn't do yet. Nothing here is started, and the order isn't a
promise.

## Widgets

- Tabs: a tab bar, the pages under it and an overview of them.
- A window title widget with a subtitle.
- A dropdown that opens its own menu. `ComboRow` leaves the menu to the app.
- Indicator dots for `Pager`.
- Moving events by dragging or by keyboard in `MonthView` and `WeekView`.
- Columns that can be resized and reordered in `ColumnView`.
- Rows of different heights in a `ListView` or `GridView` that scrolls itself.
- A `ScrolledWindow` that takes the keyboard by itself when nothing in it can.
  Until then, use `ScrolledWindow::keyboard`.

## Input

- Dragging sliders, scroll bars, text selections and windows with a finger. A
  finger's drag only scrolls.
- Pinching, rotating and pen input.
- Dropping text and links from other apps. Only files can be dropped.
- Locking the pointer to a window.
- Changing a window's smallest and largest size after it opens.
- Pasting without making the window wait for the other app.

## Text

- Telling screen readers where each character is on screen.
- Using the desktop's own interface font.

## Wayland and rendering

- Explicit sync, which NVIDIA's driver needs.
- Choosing the GPU the compositor uses, on laptops with two.
- Frame timing from the compositor.
- Keeping the screen awake, and taking the desktop's shortcuts.
- Window icons, restoring windows after a restart, and the desktop's bell.
- Redrawing only what changed. Today each frame is drawn whole, though only
  the changed parts are sent.
- Carrying on after the GPU is lost. Today the app stops with a message.
- HDR for photos with gain maps, and for video ([HDR](docs/hdr.md#known-limits)).

## Project

- Format the whole tree with `rustfmt`, then check it in CI.
- More tests for `skaera-core`.
- Fold `LinuxClient`, shared by Wayland and headless, into the platform.
