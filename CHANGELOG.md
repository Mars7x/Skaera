# Changelog

What changed in each release, newest first. While a release's number starts with 0, the
middle number goes up when an app may have to change, and the last one when it doesn't.

## Unreleased

### Added

- Text can be selected by touch. Hold a word or tap it twice, then pull either end from
  anywhere near it: there are no handles, and the letters at the edge grow while you pull.
  The text cursor is pulled the same way. Cut, Copy and Paste come up when the finger
  lifts. Holding the text cursor offers Select all.
- Escape closes the toast that's showing. An open menu or dialog closes first. A swipe
  down closes it too.
- `Window::take_finger`, for something small that a finger drags as soon as it lands
- `paint_spread` on a line of text, which draws its letters at different sizes
- `NavigationPage::floating_bar` and `ToolbarView::floating_bar`, for a bar that floats over
  the page's foot in a narrow window. Toasts come up over it.
- `ActionBar::pill`, `ViewSwitcher::pill`, and `room_below` on `WeekView` and `MonthView`
- `Window::kept_below`, the room a phone keeps for itself under the window
- `Window::types_on_screen`, for a phone, whose keyboard is on the screen. Menus show no
  shortcuts there, and the shortcuts dialog doesn't bring the keyboard up.
- `Window::with_faded_edges`, inside which text fades out towards the edges it's given

### Changed

- Text that runs past a field's edge fades out there. It was cut off, through the middle of
  a letter or a row. The text cursor keeps clear of the fade as you type.
- `ViewSwitcherBar` is a floating pill. Put it in `floating_bar` rather than `bottom_bar`,
  and leave `floating_room` at the end of the page.
- Dialogs are sheets in windows up to 450 points wide. It was 412, and some phones are
  wider.
- A finger put down on the scrollbar while it shows drags it at once, and the scrollbar
  shows for longer after a finger scrolls. It had to be held for 300 ms.
- A finger swiping days that are side by side takes as many as it goes past, and a flick
  goes on by up to five more by its speed. It was held to about one.
- A double click on emoji selects all those side by side
- Toasts have 16 point corners (`radius::STRIP`), so a short one no longer looks like a pill
  beside a taller one

### Fixed

- A tap on a text field no longer lights all of it for a moment.
- The rows of the shortcuts dialog fade out across all of it, not short of its sides.
- Taps count as a double tap by how soon the finger comes down again, and up to 40 points
  apart. A slow second tap wasn't one.
- Three quick taps in a text field select the whole line. The third tap was taken as a new
  first one.
- Buttons, tabs, ticks and calendar days press in as a finger lands on them. On a quick tap
  nothing moved until it lifted. In something that scrolls, or a page or sheet that
  a swipe takes away, they wait until the finger has stayed still for 60 ms. So do rows
  and pictures, which waited 100 ms.
- A finger held on a control keeps it pressed in, as holding the mouse does. Lifting after a
  long hold clicks, where there's no menu for the hold to open.

## 0.1.0

The first release: what an app needs to draw its window and everything in it, on Linux with
Wayland. It works, and apps are built with it, but names and defaults may still change.

- Widgets for a whole app: header bars, sidebars, tabs, buttons, text fields, menus,
  dialogs, lists, grids, calendars, settings pages and more
- Layouts that change from desktop to phone size on their own
- Touch, touchpad and mouse, with swipes between pages, tabs that can be dragged to another
  window, and movement on three shared springs
- Light and dark styles that follow the desktop, with its accent colour and reduced motion
- Full keyboard use, and names and roles for screen readers
- Text in every language, including right-to-left scripts and colour emoji
- Pictures in PNG, JPEG, WebP, GIF, SVG, ICO and JPEG XL, decoded in locked-down helper
  processes, and HDR pictures on HDR displays
- The desktop's portals: files, links, settings, the camera and notifications
- An icon set of its own, Skaera Icons

### Known problems

- Another program on your computer could cut an app off from the desktop with a malformed
  message ([RUSTSEC-2026-0724](https://rustsec.org/advisories/RUSTSEC-2026-0724)). It
  comes from `zbus`, which Skaera and AccessKit use to talk to the desktop.
