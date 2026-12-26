# Changes from GPUI

Skaera began as a copy of GPUI 0.2.2, the Apache-licensed UI framework of the
Zed editor. This page sums up what was changed from it, by area.

The first commit is GPUI's code, untouched, tagged `upstream/gpui-0.2.2`. Every
change since is its own commit:

```sh
git log upstream/gpui-0.2.2..main
```

[Licensing](licensing.md) says which files keep GPUI's licence.

## Structure

- The project is named Skaera, and `gpui` is split into crates. The core
  depends on neither Wayland nor the GPU ([Architecture](architecture.md)).
- The traits between them are public, as `skaera::platform`.
- Zed's helper crates are folded in and cut to what's used: `gpui-macros` and
  `gpui_derive_refineable` into `skaera-macros`, and `gpui_collections`,
  `gpui_refineable`, `gpui_sum_tree` and `gpui_util` into `skaera-core`'s
  `util/`.
- Blade, cosmic-text, kbvm and taffy are in `vendor/`. Their changes are in each crate's
  `PATCHES.md`.
- Environment variables and clipboard metadata start with `SKAERA_` or
  `skaera:`.

## Removed

- The macOS, Windows and X11 platforms, with the Metal renderer and Blade's
  Metal and GLES backends.
- The features `x11`, `macos-blade`, `screen-capture`, `windows-manifest` and
  `runtime_shaders`.
- Screen capture, app and dock menus, jump lists, native window tabs, the
  keyring, URL scheme registration and restarting the app.
- The HTTP client.
- The inspector, debug outlines and JSON schemas for actions.
- C libraries: font-kit with FreeType and fontconfig, libxkbcommon and
  libwayland-client are replaced by Rust code.
- GPUI's examples, except `window_shadow`. The text field started from its
  `input` example.
- The re-exported `ctor`, and `ImageFormat::iter`, which is now `ImageFormat::ALL`.

## Wayland

- Frames are drawn into three images and handed to the compositor as GPU
  buffers, without a copy or a wait, or through shared memory as a fallback.
- Only changed parts are sent. An idle or hidden window draws nothing.
- Popups are real Wayland popups, placed where the app asks.
- Files drag in and out, with copy or move and a drag image.
- The clipboard doesn't block when writing, and carries file lists and HTML.
- Touchscreens act as a pointer, with scrolling, flinging and long presses. An item
  held for a moment can be dragged, to other apps too.
- Two fingers pinch to zoom, on a touchpad or a touchscreen (`on_pinch`).
- Windows open with the launcher's activation token.
- The desktop's style, accent, motion and caret settings are read before the
  first window opens, waiting 250 ms at most.
- When the pointer leaves a window, nothing in it stays hovered.
- Links and files open through portals.

## Drawing

- Elements clip their contents to their rounded corners (`ContentMask` has
  `corner_radii` and `corner_bounds`).
- Unzoomed boxes and their shadows snap to whole pixels.
- Each frame is drawn for one time, on the display's beat, so motion steps evenly
  (`clock::Beat`).
- A shadow's `blur_radius` is CSS's blur radius, and shadows are drawn only
  outside their box.
- `.backdrop_blur()` and `.glass()` blur what's behind an element. In a
  see-through window they ask the compositor to blur the desktop too.
- `.text_shadow()` draws a soft shadow that follows the letters.
- `scroll_shadow` draws a shadow at a scrolled edge.
- `Window::with_element_zoom` scales part of a window.
- `Window::paint_dma_buf` draws another program's GPU frames, and
  `paint_opaque_dma_buf` those with no alpha. `SharedImage` and `MappedImagePool` draw
  the app's own.
- `Shapes::paint_video` draws a video decoder's frames without copying them. They and
  pictures can be at an angle (`VideoFrame::angle`, `Window::paint_turned_image`).
- HDR pictures are shown in HDR ([HDR](hdr.md)).

## Text

- Fonts are matched in Rust, and text is shaped with cosmic-text.
- Text is blended as GTK blends it, without Zed's gamma and contrast changes.
- One variable font file draws every weight at its own weight.
- Text can shrink to its widest word in a layout, as in CSS.
- Line breaking and right-to-left editing are corrected.

## Pictures

- `img()` loads through a shared loader: in the background, at the size shown,
  into a cache with a memory budget ([Images](images.md)).
- Pictures from outside the app are decoded in sandboxed workers
  ([Sandboxing](sandboxing.md)).
- JPEG XL and animated PNG are supported.
- Colour profiles and EXIF orientation are applied.

## Layout and speed

- Layout is kept between frames, so only what changed is worked out again.
- Shaders and fonts load on their own threads while the app starts.
- Windows share one set of shaders and one texture cache.
- Animations ask for frames only while they can be seen.
- `kept` paints something that only moves from a recording.
- `Window::paint_floating` moves a picture of what opens over a page, and
  `Window::paint_moving` paints shapes that change by themselves. Neither draws the
  rest of the window again, and both work inside a recording. `Window::paint_live`
  does the same for what changes when the app says, such as a video.
- Scroll areas slide without the window being drawn again.

## Input and focus

- Mouse wheels glide and touchpads fling. What has more to scroll to bounces at its
  ends, except for a wheel, and stays out of a sheet's way
  (`Window::keep_start_still`).
- When content shrinks under the scroll position, it settles at the new end
  instead of jumping.
- Tab moves between sections of a window, and the arrow keys move the focus by
  where things are on screen.
- Page Up, Page Down, Home and End move through a page, and an arrow scrolls one
  with only text left that way.
- Keys still reach the window when the focused element has gone, and the focus
  moves to what took its place.
- A dialog gives the focus back to what opened it (`return_focus_after`).

## Accessibility

- AccessKit support is brought back from later GPUI versions (zed#56065,
  zed#57885 and zed#57954) and extended with more names, states and actions.

## API additions

- `capture_scroll_wheel`, `Window::refresh_rate`, `Window::start_file_drag`, and
  `keycode` on key events.
- `Window::display_colour` and `Application::with_platform`.
- `Window::lock_pointer`, `Window::unlock_pointer` and `Window::keep_screen_on`, for
  games (the `game` example).
- `SaveTurn`, for an app opened again while the last copy saves. An app that quits has
  10 seconds to save, not 100 ms, and its windows go first.
- `OnlyCopy`, for an app that's opened while it's open. `Application::on_reopen` is called
  then; nothing called it on Linux before.
- `App::prompt_for_paths_of` and `FileType`, for files of one type.
- `VisualTestContext::a11y_nodes` and `a11y_tree`.
- In tests, `simulate_keystrokes` and `simulate_input` release each key as well
  as pressing it.

The widgets in `skaera-widgets` are new, not from GPUI, except that the text
field started from its example.
