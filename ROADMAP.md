# Roadmap

What Skaera doesn't do yet. Nothing here is started, and the order isn't a
promise.

## Widgets

- An overview of the tabs in a `TabBar`, as pictures of their pages.
- A window title widget with a subtitle.
- A dropdown that opens its own menu. `ComboRow` leaves the menu to the app.
- Indicator dots for `Pager`.
- Moving events by dragging or by keyboard in `MonthView` and `WeekView`.
- Columns that can be resized and reordered in `ColumnView`.
- Rows of different heights in a `ListView` or `GridView` that scrolls itself.
- A `ScrolledWindow` that takes the keyboard by itself when nothing in it can.
  Until then, use `ScrolledWindow::keyboard`.

## Input

- Dragging windows with a finger.
- Rotating with two fingers, and pen input.
- Dropping text and links from other apps. Only files can be dropped.
- Changing a window's smallest and largest size after it opens.
- Move remaining synchronous clipboard and primary selection reads to background tasks.
  Text fields now paste asynchronously on Wayland.

## Text

- Telling screen readers where each character is on screen.
- Using the desktop's own interface font.

## iOS

- VoiceOver, through AccessKit.
- Opening an app's own kind of file from Files or Mail.
- iOS's own text size setting.

## Wayland and rendering

- Haptics on phones and touchpads that have them. Only `PlatformWindow::haptic` is missing.
- Explicit sync for NVIDIA. Until then its frames use shared memory.
- Choosing the GPU the compositor uses, on laptops with two.
- Frame timing from the compositor.
- Taking the desktop's own shortcuts, such as for a game or a remote desktop.
- Window icons, restoring windows after a restart, and the desktop's bell.
- Redrawing only what changed. Today each frame is drawn whole, though only
  the changed parts are sent.
- Carrying on after the GPU is lost. On Wayland the app saves and closes.
- HDR for photos with gain maps, and for video ([HDR](docs/hdr.md#known-limits)).

## Project

- Format the whole tree with `rustfmt`, then check it in CI.
- More tests for `skaera-core`.
- Fold `LinuxClient`, shared by Wayland and headless, into the platform.
