# Changelog

What changed in each release, newest first. While a release's number starts with 0, the
middle number goes up when an app may have to change, and the last one when it doesn't.

## 0.3.16

Picture viewers now support directional zoom and fit without changing the
controls. Embedded surfaces can use the same wheel glide as ordinary lists.
Action rows can display progress below the title. Compact label spacing and
popover colour swatches remove the need for app-specific padding overrides.

## 0.3.15

Large filled buttons now have 12-point corners. Compact actions keep 10.
Buttons and settings rows can bind their own shape to the keyboard focus
ring. The main launch action can still opt into a pill.

Share bounded scrolling, grid reveal, margin wheel input, menu measurement,
card artwork, form alerts, calendar preview metrics and measured transitions.
Shift+F10 opens context menus alongside the Menu key and Ctrl+M.

## 0.3.14

Standardize form headers with flat Cancel and a filled action, both 34 points
tall with 12-point corners. Custom headers can use the same button builders.
Dialog and toast action focus rings follow the button’s own corners.

## 0.3.13

Increase contrast for buttons on settings cards. Hover highlights the chooser
only under the pointer. The full row still accepts clicks and taps.

## 0.3.12

Keep floating tabs blurred and give menus, popovers, action pills and filmstrips
solid backgrounds by default. Explicit glass and frost APIs remain available.
Align the circular toast dismiss highlight with its countdown ring.

## 0.3.11

Give grouped settings and file chooser rows their own neutral card colour.
Keep the OLED page and sidebar unchanged. Derive the highlight radius from
the card and its inset, with quiet translucent separators between rows.

## 0.3.10

Draw Close as a 24-point circle in window and dialog headers. Keep the
existing pointer and touch targets and the other window controls unchanged.

## 0.3.9

Paint keyboard focus inside moving dialogs and sheets from the first frame.
Use translucent menu separators and hairlines over glass, artwork and tint.
Keep solid lines in high contrast.

## 0.3.8

Keep keyboard focus live while an opening dialog settles before showing its ring.
Restore compact calendar events, round days, date ranges, badges and tags.
Match path bars to search fields and inset the corners of segmented controls
and filmstrip thumbnails. Preserve artwork and tinted surfaces under highlights.

## 0.3.7

Toolbar highlights keep their desktop dimensions inside larger touch targets.
Filled buttons use 10-point compact or 16-point large corners. Window controls
and badges use 8 points. Floating navigation and switches retain their shapes.

## 0.3.6

Flat controls use 12-point highlights on desktop and mobile, including larger touch targets. Floating pills keep their shape.

## 0.3.5

Flat highlights use 20-point corners, falling back to 12 points when the shorter side is 40 points or less. Floating pills keep their shape.

## 0.3.4

- Match flat toolbar buttons, menu triggers, rows and inline highlights to the 12-point docked tab curve. Preserve filled buttons, floating pills and touch targets.

## 0.3.3

- Restore 12-point corners for docked and inline tab highlights. Keep floating tab bars rounded.

## 0.3.2

- Keep the full mobile toolbar tap target and menu anchor while sizing the visible highlight to the inner icon button.

## 0.3.1

- Keep cards still when a tap dismisses a menu above them.
- Widen and grab the scrollbar together when a finger rests beside the thumb. Keep immediate direct grabs and quick page swipes.
- Reuse recorded content during finger drags without rebuilding it for mouse hover.

## 0.3.0

- Use standard anchored popovers on phones and desktops. Keep the trigger visible and preserve touch-sized items. Remove `PopoverMenu::header_icon`, `PopoverMenu::expanding_context` and `header_trigger_opacity`. Use `anchor` or `at` directly.
- Add `ios::files::choose_folders` for selecting several folders in one picker.

## 0.2.47

### Changed

- Restore 12-point corners for search, text and password fields, including their focus rings. Buttons and other rectangular surfaces keep the 20-point window radius.

## 0.2.46

### Changed

- Rectangular controls, rows and floating strips share the window’s 20-point radius, limited by the shorter side. Circles and pills keep their shape.
- Flat mobile header highlights fill the menu anchor on touch and pointer input, keeping one outline as a menu opens and closes.

## 0.2.45

### Fixed

- Keep mobile menu labels in order when one is much longer than its neighbours. Settle the closing menu onto the button corners as the hover highlight returns.

## 0.2.44

### Fixed

- Mobile toolbar menus fade their blur and tint together as the button returns, avoiding an abrupt edge at the end of the close animation.

## 0.2.43

### Fixed

- Bottom sheets rise from the screen edge using their measured height. Short sheets appear sooner and stay aligned when a keyboard finishes opening mid-animation.
- Keep the scrollbar thumb at its intended starting width when a grab reverses its animation.

## 0.2.42

### Fixed

- Forms and popovers wait for a tap before opening the software keyboard. Explicit Search actions and desktop typing keep their focus.
- Window::page_size follows the root layout so content behind a sheet can stay still during keyboard transitions.

## 0.2.41

### Added

- iOS apps can remember user-selected folders, coordinate file operations with Files, preview documents and import selected photos and videos.

## 0.2.40

### Changed

- Touch scrollbars widen on pickup and use the same sliding, momentum and edge spring as direct swipes.
- Grid tiles wait for a resting finger like list rows do. Scrolling cancels the pending highlight.

## 0.2.39

### Changed

- Floating navigation sits six points lower on phones with a 34-point home inset.
- Scroll rebounds settle more gradually without overshooting.

### Fixed

- Tab transitions and scrolling sheets keep images, labels and backgrounds together through the home indicator inset.

## 0.2.38

### Fixed

- A quick tap on a page uncovered by a back swipe now works while the outgoing page finishes moving. The moving page can still be caught and dragged back.

## 0.2.37

### Fixed

- Dismissing menus and popovers by touch no longer presses controls underneath.
- Mobile menus fade into their toolbar button as the corners settle.
- Scrolling pages without a bottom bar paint text and cards together through the home indicator inset.

## 0.2.36

### Changed

- Wayland can present eligible game buffers directly and fall back to normal composition when needed.
- Picture viewers can use a soft toolbar overlay and smoother filmstrip movement.

### Fixed

- Interrupted gestures release scrollbars and cancel page and picture swipes without committing them.
- Consecutive paste requests preserve their order while protecting newer edits.

## 0.2.35

### Fixed

- Pictures stay centred at the same size when viewer controls appear and disappear. Opening and closing still animate from the thumbnail.

## 0.2.34

### Changed

- A single tap shows or hides picture controls sooner. A second tap can still zoom without leaving the controls switched.
- Moving the mouse reveals picture controls. Small movements after a click leave them hidden.

## 0.2.33

### Fixed

- Double-tapping a picture zooms without also hiding or showing its controls.
- Returning to fit after a pinch keeps the picture moving smoothly from its current position.
- Sliding a control in one window no longer claims a swipe in another window at the same position.

## 0.2.32

### Fixed

- The filmstrip takes the first touch immediately and lets a touchpad flick glide. Interrupted drags no longer select a distant thumbnail.
- Closing a picture cancels pending taps and drags.

## 0.2.31

### Changed

- The filmstrip follows a drag outside its bounds and glides after a flick using the same momentum as scrolling.
- Closing a picture starts moving immediately. Scrolling during a page transition returns the picture to its own scroll area.
- Clickable controls and links keep the arrow cursor.

## 0.2.30

### Changed

- Picture viewers can grow from the selected thumbnail with the same spring as a page and return to it on close. Hiding controls expands the picture and eases its corners to square.
- The filmstrip centers the selected thumbnail, including the first and last, and supports live previews while dragging.
- Keyboard focus no longer fades across a newly opened dialog.

## 0.2.29

### Added

- Media viewers can share a filmstrip with a sliding selection, thumbnail navigation and video durations.
- Pictures can hide controls on a tap. Video and sound players can share a seek bar that gets more precise as you pull up.

## 0.2.28

### Fixed

- Mouse highlights in narrow headers keep their desktop dimensions while buttons retain their larger touch targets.

## 0.2.27

### Fixed

- Returning to a tab with vector artwork reuses small drawing textures instead of allocating them again during the slide.

## 0.2.26

### Fixed

- Full-window viewers fill the window when the desktop takes over drawing its frame after launch.

## 0.2.25

### Fixed

- Flat toolbar buttons now keep the same rounded rectangle on hover, press and release at every window width. Expanding menus follow those corners into the standard menu shape.

## 0.2.24

### Fixed

- When switching tabs, each settings card now carries its rounded edges with it so controls stay visible as the rows slide in.

## 0.2.23

### Fixed

- Context menus can expand from a press and shrink away without briefly drawing a toolbar button over the item.
- Dragging across a row or tile and back no longer opens it when the pointer is released.

## 0.2.22

### Added

- Picture viewers can fill the window. Swipe between pictures at fit, double-click or pinch to zoom and drag to pan.

## 0.2.21

### Fixed

- Hovering over a flat mobile toolbar button shows the usual rounded rectangle. A press keeps its spring and round highlight.
- Picture buttons expand into their menus on mobile headers and return to the same place on dismissal.
- A scrollbar can line up with the first card under a header while keeping clear of the bottom corners.

## 0.2.20

### Fixed

- Rows and tiles keep their individual timing when switching back to a tab soon after leaving it.

## 0.2.19

### Changed

- Settings tabs sit in the title bar on desktop and stay at the bottom on phones. Pages slide horizontally in tab order in both layouts.

## 0.2.18

### Fixed

- When a picture expands from under a header, the shadow fades out and returns smoothly as the picture settles back.

## 0.2.17

### Fixed

- On iPhone, Search can start moving without waiting for the keyboard. Returning to the calendar avoids resizing the page at every step of keyboard dismissal.
- Pages under floating controls paint through the bottom safe area. The hour grid no longer shades the page behind the controls.

## 0.2.16

### Changed

- Switching tabs brings rows and tiles in from the side in a short sequence. Headings travel with their first row.

## 0.2.15

### Fixed

- Header menus keep clear of nearby controls at narrow widths. Labels enter in sequence as the menu grows, with shortcut keys following once they fit.
- Closing Search while header rows return no longer lays out the page at the wrong height for one frame.

## 0.2.14

### Changed

- Mobile menus fold back more gently. Labels fade in at full size once they fit.

### Added

- System details in About shows the Skaera version and includes it when copied.

### Fixed

- On iOS, search and other transitions opening a field wait briefly for the
  keyboard to start moving, so their opening frames stay together.

## 0.2.13

### Fixed

- Mobile toolbar menus grow from the pressed icon and return to it, with
  backdrop blur following the outline and the labels staying full size.
- Picture transitions can reveal only the part visible below a header.
- On iPhone, scrolling a calendar line past the bottom edge no longer
  flashes a strip of colour under the tabs.
- Header shadows look smoother over dark rows.
- Floating pills sit directly on the page, without shadows or a fade behind them.

## 0.2.12

### Changed

- Mobile header actions sit directly on the page. Pointing, pressing and
  holding light just the button under the finger or pointer.

## 0.2.11

### Changed

- Floating toolbar buttons and in-window menus share the tabs’ blur.
  Their highlights let the page colour show through.
- Switches stretch smoothly through the middle and settle without bouncing.
  Sliding highlights stay taller as they move between choices.

## 0.2.10

### Fixed

- Pointing at a floating tab or pressing the button beside it keeps the
  colour of the page visible through the highlight.

## 0.2.9

### Changed

- Floating tabs pick up a little colour from the page behind them. A pale
  highlight with a fine edge and soft shadow follows the chosen tab. The
  bar stays solid in high contrast or with reduced transparency on iOS.
- Frosted bars, glass buttons and the panels they open blur the page by the
  same amount as floating tabs.

## 0.2.8

### Fixed

- A field scrolls into view when the on-screen keyboard rises, when you move to
  another field and when you type again after scrolling away.
- On iOS, typing can show up sooner between frames and makes fewer copies of
  the text.
- The faintest dates on a wheel have room for the whole label at both ends.

## 0.2.7

### Fixed

- The scrollbar widens on contact and springs smoothly into place. It stays
  within its thin and wide sizes even if you let go midway.

## 0.2.6

### Fixed

- On a touchscreen, a visible scrollbar widens as you touch it, even while the
  page is moving. A quick drag follows the first movement and picking up the thumb
  gives one gentle pulse, even if you keep holding it.

## 0.2.5

### Fixed

- On Wayland, dropping files from another app asks for a copy. The other app
  can no longer mistake receipt of the file names for a completed move.

## 0.2.4

### Fixed

- A list scrolls as soon as you move it, even while its tab is sliding into place.
- A pager inside a `kept` view finishes turning. It could stop partway through a page
  until the pointer moved.
- A scrollbar reaches down to the floating controls, even where the page fades out.
- PNG pictures turn the right way up. Large RGB photos take less memory to shrink.
- Pictures in a cached view stay loaded while they're on screen.
- On Wayland a text field stays responsive while another app sends a paste.
  Moving to another field or typing in the meantime leaves the new text alone.
- Files cut in KDE and files dropped through the desktop portal reach the app.
- NVIDIA uses shared memory for finished frames. If the GPU is lost on Wayland,
  apps get a chance to save before they close.

## 0.2.3

### Added

- Haptics on iPhones: buttons, tabs, switches, tick boxes, sliders, wheels, pages and rows that
  are moved are felt as they're used, with nothing for an app to do. `Window::haptic` is for
  what only the app knows, such as how something turned out.
- `motion::steady` with a `motion::Room`: a page under a `SearchBar` or `OpeningRows` is laid out
  once for all of their way, and slides. `motion::moving_frame` is for what moves the page round
  it.

### Changed

- A tab's page slides in beside the one that goes, with its groups strung out behind the first.
  They faded over each other, 28 points apart.
- A press on a tab or toggle lights its words, and only the highlight that slides is a fill.
  Tapped fast, each tab had a fading one of its own as well.
- A search, a row, a banner or an expander that opens no longer has the rest of the window made
  again for each frame: what's `kept` in it is painted as it was. So is what's kept in a page
  that fades in.
- iOS: less for the GPU to do in each frame, and the first frame of a movement that follows
  another isn't late. An app also starts without making its shaders twice.

### Fixed

- The highlight of tabs, a toggle group or a switch stays pressed for as long as a finger holds
  it. It sprang back after half a second, as if the finger had lifted.
- A dialog that opens again as it closes takes the keyboard back. Pressing Enter as it
  opens can’t choose an action that can’t be undone.
- A field stays on one line when an app puts a line break in it. Changing the words
  while selecting them no longer leaves a selection beyond the end.
- A list whose rows have no height no longer makes them all at once.
- Very large pictures are checked before they’re drawn. Pictures from another app
  can be shown on older Linux kernels too.
- Dragging something other than a file over a window leaves the clipboard alone.
- Turning off smoothing for paths works on more graphics cards.
- The number of the day a swipe ends on no longer goes blank for a moment.
- What's under a row that opens keeps to whole pixels. Its text shook on the way.
- What a tab's page keeps isn't started again as it slides in and once it's there. An app's own
  animation in it could play again at the next press.
- iOS: what opens along with the keyboard, such as a search or a sheet, moves without a stop.
  Its first step showed, and then nothing until the keyboard was ready.

## 0.2.2

### Added

- `Button::floating`, a round button over a phone's page by itself, beside a `ButtonPill`, and
  `MenuButton::floating` for one that opens a menu
- `Crossfade::along`: what a tab shows comes in from the side its tab is on. Give it the tab's
  place among the others. `motion::in_turn` has the parts of a page come one after another.

### Changed

- A floating pill stretches as it's pushed past an edge, and springs back: `ViewSwitcherBar`,
  `ButtonPill`, `ActionBar::pill` and `Button::floating`
- `ViewSwitcherBar::action` is its pill: a press darkens and shrinks all of it, edge and shadow
  too. It moved a highlight inside a pill that stayed still.
- The pages of a `PreferencesDialog` come in from their tab's side, a group at a time
- Titles and headings are all semibold. Those of dialogs, menus, calendars, sidebars and
  empty pages were bold.
- A `ProgressRow` lines up with the rows round it in an ordinary group. One with `on_activate`
  belongs in an inset one. Its icon buttons have no fill until they're pointed at.
- A `SplitButton` is as tall and as heavy as the other main buttons, and an
  `InlineViewSwitcher` as tall as other tabs in a page
- A field of several lines has the corners of the other fields, and a `Popover` those of a menu
- A `Banner` less than 450 points wide puts its buttons under its words without
  `narrow`. They were squeezed into a column.
- An `AboutDialog` shows the shared scrollbar by itself, and Alt+Right goes on to the page left
- `ColumnViewHeader::focus_ring` puts the ring round a title. A `ColumnView` does it by itself.

### Fixed

- A tap on a `GridView`'s item sinks it as a click does, and so does a finger that has rested
  on it for 60 ms, as on any picture. A tap showed nothing.
- Typing in a field no longer brings back the focus ring once it has hidden. A field of your
  own can call `Window::typed` for the same.
- A `Dialog` that takes another's place grows or shrinks from that one's size on a wide window
  too, as a sheet does. It jumped.
- A mouse wheel or a touchpad scrolls the page with the pointer on a floating bar. Nothing
  moved there.
- System details in an `AboutDialog` begin with capitals, as in "GNOME on Wayland" and "Dark"
- A submenu slides in. It showed faint and to one side for a frame, and then jumped.
- A context menu that opens as a popup lights its rows as clearly as other menus
- The chosen tab in a `TabBar` stands out more than one under the pointer, and a tab's cross
  fades in and out with its light
- The buttons of a `SpinButton`, the eye in a password field and the count on a chosen sidebar
  row stand out from what they're on
- In a `Calendar`, the circle on a day that's chosen pops in, as in the larger views
- The sliders of a `ColourRow` open and close. They appeared at once.
- A `ComboRow`'s button stays lit while its menu is open
- Tooltips on the New tab button (with its keys), a `SplitButton`'s arrow, the narrow list of
  pages in Settings and the swatch for a colour of your own
- Marks on green and red badges are readable with any accent, and a failed toast's symbol is
  easier to see in the dark style
- High contrast: an outline round a `SpinButton` and a `SplitButton`, and no faded words in
  calendars or frosted headers
- The names of tabs along the foot have room with Large Text

## 0.2.1

### Fixed

- Going back to the tab just left always slides the highlight there. Pressed as the icon still
  rocked, it jumped.
- A scrollbar stops above a floating bar. It ran on under it and faded away.

## 0.2.0

Skaera draws apps on iOS as well as on Linux, for your own devices, and much of
touch is mended on both. On a phone the tabs float over the page in a pill.

### Moving to this release

- Put a `ViewSwitcherBar` in `floating_bar` rather than `bottom_bar`.
- Put a `FloatingRoom` last in an area you scroll yourself, on a page with a
  `floating_bar` or in a `PreferencesDialog`, whose tabs float too. A
  `ScrolledWindow` or `PreferencesPage` leaves that room by itself.

### Known problems

- VoiceOver can't read an app on iOS yet.

### Added

- Apps run on iOS, with its own keyboard and file picker. [Skaera on iOS](docs/ios.md) says
  how to build one.
- On iOS files are opened and saved with the Files app's picker
- `TimeWheel`, for turning to a time where typing is done on the screen. A mouse can pull
  its wheels round too.
- `Calendar::wheels`, which makes the month's name a button that turns the days into wheels
  for the month and year, for a day far off such as a birthday
- Text can be selected by touch. Hold a word or tap it twice, then pull either end from
  anywhere near it: there are no handles, and the letters at the edge grow while you pull.
  The text cursor is pulled the same way. Cut, Copy and Paste come up when the finger
  lifts. Holding the text cursor offers Select all.
- Escape closes the toast that's showing. An open menu or dialog closes first. A swipe
  down closes it too.
- `Window::pointer_is_finger`, for what a mouse lights and a tap shouldn't
- `Window::touched`, whether a finger was used last rather than a mouse, for having there all
  the time what a mouse brings out by being over it
- `Window::take_finger`, for something small that a finger drags as soon as it lands
- `paint_spread` on a line of text, which draws its letters at different sizes
- `NavigationPage::floating_bar` and `ToolbarView::floating_bar`, for a bar that floats over
  the page's foot in a narrow window. Toasts come up over it. A `ScrolledWindow` or
  `PreferencesPage` under it leaves room for it, and `FloatingRoom` does in anything else.
- `ViewSwitcherBar::action`, something to do beside the tabs in a pill of its own, such as
  going to today
- An event that moves in a `MonthView` or a `WeekView` glides to its new time, and a new one
  grows in
- `motion::OpeningRows`, for rows that come and go in a form: each opens and closes, and the
  dialog round them grows and shrinks with it
- `Reveal::pops`, for a small mark that grows as it comes, such as the circle on the day
  chosen in a `MonthView`
- On iOS all of it is drawn larger, about an eighth on most phones, for words and buttons to
  be the size they are in its other apps
- `MonthView::weekdays`, to leave them to letters that stay still over more than one view
- `Crossfade::near`, for a view that looks closer at the same thing: it grows into its
  place as it fades in, and one further off settles back
- `MonthView::in_sight`, whether a month is on the page already
- `Style::menu`, the palette of a menu
- A `today` icon
- `ActionBar::pill`, and `room_below` on `WeekView` and `MonthView`
- `Window::kept_below`, the room a phone keeps for itself under the window
- `Window::hold_page`: behind a dialog the page keeps its height as a phone's keyboard comes
  up, where it was squashed into what was left. Dialogs do so by themselves.
- `MonthView::first_with`, the row to show from for a day's week to be clear of what floats
  over the page
- `Window::types_on_screen`, for a phone, whose keyboard is on the screen. Menus show no
  shortcuts there, and the shortcuts dialog doesn't bring the keyboard up.
- `Window::with_faded_edges`, inside which text fades out towards the edges it's given
- A swipe turns the month in a `Calendar` a day is picked from
- `ButtonPill`, icon buttons in one pill at the top of a phone's page, to match the bar along
  its foot. Build them with `Button::in_pill` or `MenuButton::in_pill`.
- `MenuButton::pill`, for one beside other round buttons
- `Window::slide_over_keyboard`, for what's at the window's foot to go with a phone's
  keyboard without the window being drawn. A sheet does.
- `Window::hold_keyboard`, which keeps a phone's keyboard up while something over the page is
  used, such as a menu. Menus and popovers do.

### Changed

- A `Scale` thickens a little while it's held, its fill springs to where it's pressed, and
  the value pops up over its end. Pulled past either end it stretches, and springs back.
- On a phone a month is seen whole, with room for three events a day
- A sheet that takes another's place grows or shrinks to its own height from there
- `ViewSwitcherBar::action` lights the whole of its pill, and springs with it
- On a phone a dialog's first field takes the focus once the sheet is up, for the keyboard
  not to hold it up on the way
- Text that runs past a field's edge fades out there. It was cut off, through the middle of
  a letter or a row. The text cursor keeps clear of the fade as you type.
- `ViewSwitcherBar` is a floating pill
- The tabs of a settings sheet float over its page, as a page's own do. `PreferencesPage`
  leaves room for them.
- The pages of a `PreferencesDialog` fade from one to the next, titles too.
- A sheet has no close button, as it's swiped down. Its handle stays over a page that
  slides in, and closes it for a screen reader.
- In the dark style menus and tooltips are a lighter grey and have no shadow. Over a dialog
  they were its own grey, with a dark smudge round them.
- A tap no longer flashes the row or list item it's on. One lights once a finger has rested
  on it for 150 ms.
- A `ComboRow` lights its button, not the whole row.
- A swipe through the months stops wherever it ends. It was drawn to the start of one.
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

- A sheet slides up with a phone's keyboard smoothly. The window was laid out again for every
  frame of it.
- A finger slides a `Scale`. It scrolled the page instead.
- A finger's sideways swipe no longer scrolls a page up or down, and a strip that scrolls
  sideways no longer takes the swipe meant for the page it's in. On a touchpad, a sideways
  swipe leaves the page still too.
- A tap elsewhere closes a menu that a finger opened with `PopoverMenu::open_popup`
- Pages, days and months go with a finger from the first. They stayed behind for six points
  and then jumped.
- Several things that leave together fade out as they were, such as a page's title and its
  view as a search opens. All but one were gone at once.
- A quick tap shows on icon buttons, whose highlight was over before it had come
- In a window too low for events, a month's busy days have a dot. Slivers of events showed
- Text that wraps is centred or aligned right by its words: the space it broke at was counted
- A button that opens a menu gives way where there's no room, its words cut short. A long
  choice could run out of its row, or squeeze a setting's title
- A long value in an `ActionRow` wraps at the row's end, and leaves the title its room. It was
  cut short, and could squeeze the title to a letter a line
- What follows an `ml_auto` is at the end of its row at every scale, and `gap` holds in that
  row. A setting's value could be 16 points short of the end
- A day in a month is pressed by its edges too
- A `Dialog` with no title still shows its Cancel and its action
- Pressing an event in a month no longer lights the day behind it.
- A finger that catches a list as it springs back holds it where it is, and one that has
  rested for a second goes on scrolling. The first of a scroll no longer jumps.
- A tap on a text field no longer lights all of it for a moment.
- The rows of the shortcuts dialog fade out across all of it, not short of its sides.
- Taps count as a double tap by how soon the finger comes down again, and up to 40 points
  apart. A slow second tap wasn't one.
- Three quick taps in a text field select the whole line. The third tap was taken as a new
  first one.
- Buttons, tabs, ticks and calendar days press in as a finger lands on them. On a quick tap
  nothing moved until it lifted. In something that scrolls, or a page or sheet that
  a swipe takes away, they wait until the finger has stayed still for 60 ms. So do
  pictures, which waited 100 ms. Rows wait 150 ms, so that a tap doesn't flash all of one.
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
