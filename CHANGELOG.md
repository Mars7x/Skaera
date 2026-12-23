# Changelog

## 2026.12.22

Releases are now numbered by the day they're made: year, month, day. The
repository is now `Mars7x/Skaera`, with a capital S.

### Drawing

- **Whole pixels:** boxes and the shadows under them snap to whole device
  pixels as they're painted, so a button whose width came from its text
  no longer has one soft edge. A box being zoomed still moves smoothly.
- **Shadows:** a box shadow's blur is CSS's blur radius. Before, shadows
  spread twice as far as written. The popover shadow (also under tooltips
  and a slider's value bubble) is softer to match.
- **Pictures an app makes:** `SharedImage` draws an image another Vulkan
  device in the same process writes, and `MappedImagePool` lets an app
  write pixels straight into GPU memory, both in SDR or HDR
  (`docs/images.md`).
- **Animations:** an animated picture left off screen for a while picks up
  at its own pace when it comes back, rather than racing through the
  frames it missed. Frames that ask for 10 ms or less show for 100 ms, as
  in browsers.

- **Startup:** windows show sooner (about 70 ms rather than 95 for the
  calendar example). The shaders are made ready on a thread of their own
  while the window is laid out, and an app calling `Desktop::request`
  before making its `Application` has the interface's font loaded and
  matched along with the system's (`expect_interface_font` for a font of
  its own).

### Keyboard and pointer

- **No F keys:** the keyboard's way to a context menu is the Menu key or
  Ctrl+M, not Shift+F10 (`ContextMenuArea`, `is_menu_key`).
- **Room for the focus ring:** a list or grid scrolling to its focused item
  leaves 8 points beyond it (`collections::REVEAL_ROOM`), and the ring is
  never drawn past a floating window's edge.
- **The caret fades** out and back in as it blinks, rather than switching.
  It draws only while it fades, and stops with the desktop's blinking.
- **Keys after the focus goes away:** when the focused element is no
  longer drawn, keys go to the nearest element still drawn, so window
  shortcuts (Ctrl+Q, Ctrl+W) keep working without a click.
- **Arrows in a dialog:** the arrow keys stay inside an open `Dialog` or
  `Popover`, as Tab does, rather than moving to the page behind it
  (`Window::keep_arrows_within`). An app that gives them a meaning there,
  such as stepping through pictures, still gets them first.
- **Focus scrolled into view:** with animations off, what Tab moves to is
  scrolled to at once, not at the next thing drawn.
- **Pointer:** only links show the hand pointer. Sliders, checks, rows and
  column headers keep the arrow, as buttons do.

### Widgets

- **`AboutDialog`** has a larger icon without a backdrop, its version in
  small print, and no title over its name. A page slides in whole, its title
  and close button with it, on a spring over a soft shadow (`Glide::page`),
  and follows a swipe back, or forward to the one just left.
  `report_problems_at(address)` puts Report a problem beside Copy. The words
  of every page are on a card, as its rows are.
- **Pages slide one way** everywhere: in `NavigationView`, the split views and
  `AboutDialog`, by a press or a swipe. They ride a spring that picks up speed
  before it settles (`motion::page_progress`, `PAGE` now 500 ms), and cast a
  soft shadow on the page under them, with a hairline only on pages too dark
  to show one.
- **`ActionRow::stacked`** puts what a row holds at its end under its title,
  the row's width, where a choice would leave the title no room.
- **Tooltips wait again** when the pointer comes back to the button it just
  left. Only running straight on to the next button shows its tooltip at
  once (`tooltip::BROWSE`, now 150 ms).
- **Selected text** is a tone of the accent on a quieter wash of it
  (`Style::selected_text`), with a little room past the text's ends rather
  than an edge cutting against its letters.
- **What's kept keeps its width:** a `kept(...).fits()` drawn again as
  another row came under the pointer was as wide as its longest line, cut off
  at its edge.
- **The main menu ends the same way in every app:** Keyboard shortcuts, About,
  then Settings last. `ShortcutsDialog` is titled "Keyboard shortcuts".
- **A button's tooltip stays away while its menu is open**, where coming
  back to the button showed it behind the menu (`Tooltip::held`, which a
  `Button` sets by its `popup`).
- **Every icon-only button has a tooltip:** its label, on a `Button` and a
  `MenuButton` alike, with the keys that do the same after it
  (`Button::shortcut`). A button whose words show never has one.
- **`HoverStatus`** says what's under the pointer, a file's name and size,
  in a pill at the foot of its page.
- **`GNOME_ACCENTS` is `SYSTEM_ACCENTS`** now. The GNOME Shell extension that
  coloured the desktop's accents is gone.
- **Several lines of text:** `TextInput::lines(3..=8)` wraps, grows with what's
  typed and then scrolls. `Entry` and `EntryRow` hold one as they do a single
  line. Enter starts a line; Ctrl+Enter submits.
- **Tall dialogs scroll:** a `Dialog` with more in it than the window has room
  for scrolls under its header, rather than running off the window.
- **Popovers and dialogs aren't black:** in the dark scheme menus, popovers
  and dialogs are a dark grey a step off the black page, with cards and
  buttons a step lighter on them (`Style::raised`). Draw what you put in one
  with `dialog::content_palette`; drawn for the page, its buttons are too
  dark to see there.
- **Sheets close with a swipe:** a dialog drawn as a bottom sheet follows
  fingers going down, on a touchpad or a touchscreen, and closes when let go
  of past half way or still moving. What's in it scrolls first. An app need
  do nothing beyond `on_close`. `Window::scrolled` tells a wheel listener
  whether something inside had room to scroll.
- **`ViewSwitcherBar`:** its tabs are taller, with room round the icon and
  label, and a `PreferencesDialog`'s along a sheet's foot match them. A tab with a count keeps its label; the count goes beside its icon.
- **Skaera Icons:** the shared set grows from 27 to 99, so apps no longer
  keep their own, and all of it is redrawn at one weight: 1.5-point lines
  with round ends, placed to fill whole pixels at 2×. `SidebarItem::logo` draws a
  service's logo larger than an icon.
- **Checks** ticked when they're first drawn are simply ticked, rather than
  fading in: in a sidebar sliding out they were empty until it stopped.
- **`WeekView`:** the line down each day's left is whole beside its events.
- **The calendar's events light as they're scrolled** under the pointer, and
  go out as they leave it, rather than once the scrolling has stopped.
- **Scroll bars** keep clear of the window's rounded corners, and stay 4
  points from the edge when they widen.
- **The main menu's icon** (`open-menu`) is three thicker, square bars.
- **Icons in buttons** are 16 points, as they are everywhere else, not 18.
- **Pictures:** `fade_after` says how long one has to take to load for
  `fade_in` to fade it in. With none, every picture that wasn't there at
  first fades in, for a page full of them.
- **Sheets come to rest** as they open, rather than jumping the last few
  dozen points at the end.
- **Tooltips** no longer stay up over a button that was clicked or tapped.
- **`text_fade`:** text too long for its line fades out at the edge
  (`TextOverflow::Fade`), letters and all, whatever is behind it.
- **Swipes between pages:** `NavigationView::swipe` and a collapsed
  `NavigationSplitView::swipe` go back and forward with a swipe, the page
  following the fingers (`navigation::SwipeState`). With
  `NavigationView::forward_follows`, the page forward leads to comes in with
  them too (`over`).
- **`Pager`:** pages without end turned by a touchpad swipe, only those in
  sight made. `MonthView::scrolling` goes through months without end
  the same way, and `WeekView::scrolling` through days beside hours that
  stay put. A swipe goes one page, resisting as it nears it, and a
  hard flick up to five; held on a touchpad it keeps going.
- **Calendars:** `Calendar` picks a date, `MonthView` fills a page with a
  month's events and `WeekView` shows up to seven days as columns of hours.
  Both say where what they open is drawn, so a card can open beside it, and
  a click on an empty time in a week starts an event there, which
  `WeekView::adding` draws in its calendar's colour while it's written.
  Times read by 24 hours or by 12 (`CalendarClock`). A calendar's colour is
  one of the accents or any other; `style::ACCENT_NAMES` names the accents.
  In all of them red is today and a fill the day chosen.
- **`CheckButton::flat`:** a row with a plain tick at its end, for what a
  sidebar shows or hides.
- **Popovers:** `Popover::beside` opens a card to the side of what it's
  about, `Popover::held` keeps it open while a menu opened from it is, and
  `Popover::initial_focus` opens it on a field. Escape in a field in one
  closes it, as in a dialog.
  The focus ring is drawn over popovers, not under them.
- **`OverlaySplitView`:** its sidebar slides away and back on a wide window,
  rather than going at once and fading in, on a spring that sets off gently
  (`motion::Glide`).
- **Speed:** a frame of a page deep in nested boxes lays out in a fraction
  of the time, the boxes no longer measured over and over. Examples run
  with `cargo run` are optimized.
- **`kept`** records what an element painted, and while the window moves
  (a page swiped, a list scrolled, a sidebar sliding) paints that again in
  its new place rather than making the element afresh. It's drawn itself
  once the motion stops or anything is pressed. The week, the month and
  most of the calendar example use it. It's sized by its style, or as tall
  as its child with `fits`.
- **Focus ring:** round a text field, a number field, and a banner's or a
  progress row's buttons it follows their corners, not a pill.
- **`ColourRow::stacked`** puts the swatches under the title, for a narrow
  card.
- **Text on two lines:** `line_clamp` with `text_ellipsis` fills every line
  it's allowed; it was cut to fit one.
- **Motion:** `motion::appear` and `motion::arrive` (a page fading and
  rising in, and content fading in once it loads) moved in from Skiff, and
  `motion::reveal` eases something in under the pointer, such as a tile's
  name.
- **Going back:** the page underneath settles in step with the page
  leaving, rather than creeping on for a few frames after.

### For developers

- **Rust version:** the crates declare Rust 1.98, the oldest that builds
  them; the repository still pins 1.100 for its own builds.

## 0.1.0 (2026-12-16)

The first release of Skaera, a UI toolkit for Linux Wayland and the widget
set that Skiff and Aera share.

Skaera started as a fork of Zed's GPUI 0.2.2 and is now its own project.
These notes list everything that differs from GPUI 0.2.2. Every change is
also its own commit: `git log upstream/gpui-0.2.2..v0.1.0`.

### Removed

Skaera runs on Linux Wayland only, so everything for other systems is gone:

- **Platforms:**
  - macOS, Windows and X11
  - Android and the web (wasm), which came through blade-graphics' GLES
    and EGL backend
  - FreeBSD code paths
- **Rendering:** the Metal renderer, blade-graphics' Metal and GLES
  backends, and screen capture (`scap`).
- **macOS-only pieces:** the Surface element, YCbCr video frames, title bar
  options such as traffic-light position, and `App::window_stack` and
  `App::app_path`.
- **Cargo features:** `x11`, `macos-blade`, `screen-capture`,
  `windows-manifest` and `runtime_shaders`.

Skaera also no longer depends on:

- **Networking:** the HTTP client, which took reqwest, rustls and ring with
  it. Images load from files and bundled assets only, and
  `App::http_client` is gone.
- **Native libraries:** font-kit, with FreeType and fontconfig (fonts are
  matched in Rust), and libxkbcommon (the keyboard uses kbvm). A built app
  links only libc, and Vulkan is loaded when it starts.
- **Zed-only tools:**
  - `stacksafe`
  - the inspector
  - action schemas
  - Zed's `perf`, `util_macros` and `semantic_version` crates
  - the `.ZedSans` and `.ZedMono` font names
  - GPUI's own examples

### New name and layout

- **Names:** GPUI is now **Skaera**. Apps depend on one crate, `skaera`,
  which includes the widgets as `skaera::widgets`.
- **Crates behind it:**
  - `skaera-core`: the toolkit, with Zed's helper crates folded in
  - `skaera-wayland`: the platform
  - `skaera-render`: the Vulkan renderer
  - `skaera-decode`: picture decoding
  - `skaera-macros`
  - `skaera-widgets`
- **Third-party code** Skaera changes lives in `vendor/`: blade, kbvm and
  taffy, each with a `PATCHES.md`.
- **Startup:** apps start with `skaera::sandbox::dispatch()` and then
  `skaera::Application::new()`.

### Wayland

- **Pure Rust:** the Wayland protocol code is now pure Rust.
- **Frames:**
  - They go to the compositor as GPU buffers (dma-bufs) in the GPU's own
    memory layout, without waiting for the GPU to finish. Shared memory is
    the fallback.
  - Only the parts of a window that changed are sent.
  - A window that isn't changing uses no CPU, and a hidden window doesn't
    draw.
- **Popups and menus** are real Wayland popups, placed where the app asks.
- **Drag and drop:** files drag in and out with copy or move, and apps can
  draw their own drag image.
- **Clipboard:** copying and pasting no longer stall or crash when the
  compositor is busy.
- **Touch:** touchscreens work as a pointer. A drag scrolls what it began
  on and flings on as the finger lifts, a touch stops what's still moving
  without tapping it, and what a finger rests on lights.
- **Monitors:** changes and unplugging are followed while the app runs.
- **Launching:** windows can be raised with an activation token, and the
  launcher's busy cursor ends when the app is ready.
- **Desktop settings:** the light or dark style, accent colour, reduced
  motion and caret blink come from the desktop. Links open through the
  desktop.
- **HDR:** on an HDR screen, HDR pictures show in HDR while the rest of the
  window stays normal.
- **No GPU:** without a working GPU, the app exits with a clear message
  instead of crashing or freezing.

### Drawing

- **Renderer:** Vulkan only, through Blade.
- **Effects:** frosted-glass blur behind windows and dialogs, which can be
  turned off; soft text shadows; and box shadows only outside their box.
- **Rounded corners:** they clip content cleanly, even when cut by
  scrolling.
- **Sharpness:**
  - Edges are smoother.
  - Icons are drawn at their exact pixel size.
  - Moving things land on whole pixels, so text doesn't shimmer.
- **Embedding:** `SurfaceView` shows another program's live window inside
  yours.
- **Zoom:** `Window::with_element_zoom` scales part of the window about its
  centre, used for dialog animations.
- **Memory:** windows share one texture cache, and GPU memory is freed when
  it's no longer needed.
- **Debugging:**
  - `SKAERA_DUMP_FRAMES` saves each frame as a PNG.
  - `SKAERA_WINDOW_SIZE` opens windows at a set size.
  - `SKAERA_MEASUREMENTS` prints how long frames take.

### Text

- **Fonts:**
  - Text is shaped by cosmic-text, with Inter included as the design font,
    and drawn the way GTK draws it.
  - The default interface font is the system's sans-serif.
  - Fallback fonts are honoured, and colour emoji work in any colour emoji
    font.
- **Wrapping:** lines wrap correctly in every language.
- **Right-to-left:** the caret and clicking work in right-to-left text.
- **Scaling:** letters are evenly spaced at fractional scales such as 150%.
- **Shortened text:** long text cut with "…" keeps its styling.

### Pictures

- **Loading:** pictures load off the main thread at the size they're shown,
  within a memory budget.
- **Safety:** pictures from outside the app are decoded in locked-down
  helper processes, so a malicious file can't take over the app
  (`docs/sandboxing.md`).
- **Formats:** PNG, JPEG, WebP, GIF, SVG, Windows icons and JPEG XL,
  including HDR JPEG XL and PNG.

### Scrolling, motion and layout

- **Scrolling:** mouse wheels glide, touchpads fling, scrolling settles
  smoothly, and shadows show at a scrolled edge.
- **Motion:** one clock drives all motion, follows the desktop's
  reduced-motion setting, and stops when nothing is moving or visible.
- **Layout:** it's kept between frames, so only what changed is laid out
  again.

### Accessibility and keyboard

- **Screen readers:** they work through AccessKit, with widgets named as in
  libadwaita. Text fields report their text, caret and selection.
- **Arrow keys:** they move focus to what's next on screen, staying in the
  pane you're in (ready for game-controller d-pads).
- **Tab:** it moves between parts of the window in a sensible order.

### Widgets

A libadwaita-style widget set, following the design rules in `docs/hig.md`:

- **Windows and navigation:**
  - header bar, toolbar view, navigation view, split views
  - sidebar, view switcher, path bar, action bar, clamp
  - layouts that adapt to phone widths
- **Buttons and inputs:**
  - buttons, menu and split buttons, switches, toggle groups, check
    buttons, link buttons
  - text entries, password entries, search bars, spin buttons, sliders,
    expander rows
- **Lists:** scrolled windows with kinetic scrolling, list, grid and column
  views with selection and drag and drop, and lazy lists for long content.
- **Menus and popovers:** popover menus, context menus and keyboard
  shortcut labels.
- **Dialogs:** dialogs, alerts, a shortcuts dialog, a preferences dialog
  with a colour picker row, and an About window. On phones they become
  bottom sheets.
- **Feedback:** toasts, banners, tooltips, status pages, progress rows,
  level bars, status indicators, avatars, badges and tags.

### Bugs fixed from GPUI 0.2.2

- A dashed line with a zero-length dash no longer freezes the app.
- Removing an image from the texture cache no longer crashes.
- A missing fallback font no longer crashes.
- Clicks no longer go to stale handlers when a click causes a redraw.

### For developers

- **Performance:** Skaera draws the same scene with about 40% less CPU than
  GPUI 0.2.2, and an idle window uses none.
- **Docs:** `docs/` explains the architecture, design guidelines, pictures,
  sandboxing, HDR and widgets. `ROADMAP.md` lists what's planned.
- **Checks:**
  - CI runs clippy and the tests on every push.
  - The minimum Rust version is 1.100.
  - Macro mistakes give clear compile errors.
- **API changes from GPUI:**
  - `gpui` is `skaera`.
  - `Application::on_open_urls` and `on_reopen` return the app.
  - `GlobalElementId` is a hash.
  - Platform code implements `completed_frame(wants_another)` and receives
    an `A11yUpdate`.
