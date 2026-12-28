# Changelog

What changed in each release, newest first. A release's number is the day it
was made: year, month, day.

## Unreleased

### Changed

- `parse_changelog` and `recent_changes` leave out what's under "Moving to this release" and
  "Known problems", so About shows only what's new.

## 2026.12.27

Everything that moves is calmer and moves alike, on one of three springs, and a dragged tab
holds on to its strip.

### Added

- `TabBarState::is_out` says whether a tab is dragged off its strip, over its own window.
- `Spring` is one of three springs, by what a movement is for: `settle`, `lively` and
  `bouncy`. `Glide::on` moves on one.

### Changed

- A tab strip holds on to a tab pulled up or down as firmly as past its ends: 60 points,
  where it was 26. The tab follows the pointer further while it's held.
- A dragged tab has the fill of the tab that's shown from the start, so it stands out from
  its strip. That fill, and the shadow it has off the strip, fade in and out.
- Tabs moved into another order are calmer. They go barely past their places, and the one
  that's dragged stretches less, with no wobble.
- Everything moves on one of those three springs, where each widget had its own. Dialogs,
  menus, switches, rows put in order and a view switcher's highlight go barely past their
  places. A view switcher's icons rock less. Buttons bounce as they did.
- The packages in Skaera's own lock file that had known faults with a fix are updated.

### Fixed

- An icon in a view switcher rocks only as the highlight runs into it, and as hard as that
  was going. One it's already on, leaves or goes over slowly stays still. Slid back and
  forth, the ones between the ends no longer rock more than the others, or more each time.
- A tab let go while its strip still holds it goes back. It was also dropped on what was
  under the pointer.

### Moving to this release

- `Glide::bouncy` is now `Glide::on`, with a `Spring` in place of its time and damping.
- `motion::bounce`, `BOUNCE_DECAY` and `BOUNCE_FREQUENCY` are gone: use `Spring::after`.
- An app has a lock file of its own, so run `cargo update` there for the updated packages.

### Known problems

- Another program on your computer could cut an app off from the desktop with a malformed
  message ([RUSTSEC-2026-0724](https://rustsec.org/advisories/RUSTSEC-2026-0724)). It
  comes from `zbus`, which Skaera and AccessKit use to talk to the desktop.

## 2026.12.26

### Added

- A view switcher's highlight can be held and slid along its tabs, thrown, and pushed into
  an end. It bounces a little, and knocks the icons it goes over, gently on its way past.
  The tab it's let go on is shown, and Escape puts it back. A settings sheet's tabs do the
  same.
- `Window::paint_inked` paints words and icons lit in part, turned or scaled, without the
  window being drawn again.
- `Button::quiet` is muted, for an arrow in a row that does something else itself.
- `skaera::portal` is the desktop's portals: the file picker, links and files to open,
  settings, the camera and notifications. An app that only needs these can go without
  `ashpd`.
- The `jpeg-xl` feature, on by default: an app that never shows a JPEG XL is about 900 KB
  smaller without it (`default-features = false`, and name the features to keep).
- The `svg-text` feature, on by default: an app whose SVGs have no words in them goes
  without a second text shaper, and its picture workers start without loading the fonts.
- `OrderedRows` are rows the user drags into order, or moves with Alt+Up and Alt+Down.
  Escape puts one that's held back.
  `row_grip` is the grip before a row's title.
- `ActionRow::outside` is for a row that opens the browser: a link's arrow at its end.
- `ModifiersChangedEvent::masks` has AltGr, Num Lock and the keyboard's layout as XKB has
  them, for an app that passes its keys on to another program.
- `Glide::bouncy` goes a little past its place and back.
- `CheckRow::subtitle_colour` and `RadioRow::subtitle_colour` are for a subtitle that warns.
- `SaveTurn` has an app that's opened again wait for the last copy to finish saving.
  `Application::with_save_turn` takes the turn as an app quits.
- `OnlyCopy` has an app that's opened while it's open come forward, rather than open twice.
  `Application::with_only_copy` listens for it, and `on_reopen` is called.
- `touch` on `ToggleGroup`, `CheckButton`, `EntryRow`, `PasswordEntryRow`, `Banner` and
  `Calendar` sizes them for a finger, as it does other controls.
- A dragged tab moves on a spring, stretches a little, and can be thrown along its strip,
  as the others bounce aside.
- A split view grows and shrinks its pages as it collapses, and a grid's items move to
  their new places as another column fits. Apps have nothing to change.
- A sidebar or page sliding out of a split view takes no presses or keys.
- A view switcher's icons and counts shrink away as an app lets go of them for want of
  room, and grow back.
- What moves to its new place is drawn whole on its way, where it could be cut off at its
  page's edge, and starts no larger than it was.
- `motion::crossfade` goes on fading as the window is resized, and as a split view goes
  from two pages to one.
- `Window::use_window_state` keeps a state wherever in the window it's asked for.
- `portal::notify` takes a line to go under the title.
- `motion::Joins` has the rows of a list an app draws itself make room for one that joins,
  and close up after one that leaves.
- `motion::Places` moves what an app lays out itself to its new places.
- `Fitting` is a row of controls that drops the least important as it narrows. Something
  `filling` it, like a title, has the room they leave.
- A path too long for its `PathBar` fades within the bar's rounded start.
- `App::drop_image` lets go of a picture on every window, when it's called as one is drawn
  too.
- What an opaque picture hides isn't drawn, nor the empty inside of an outline. A window
  showing one large picture, such as a game or a video, takes the GPU a third of the time.
- A full-screen window tells the desktop nothing shows through it, so a game or a video
  needn't be blended over what's behind.
- A window being resized no longer shows its last picture stretched to the new size every
  few frames, which had a sidebar jitter.
- The focus ring round a toggle of a round `ToggleGroup` is round too.
- Tabs that each have a focus ring stay side by side: `Ring::control` leaves alone where an
  element is placed.
- `Popover::glass` and `PopoverMenu::glass` blur what's behind them, for those over a
  picture or a video. `Style::on_glass` is the palette for what's in them.
- `TabBar::on_detach` lets a tab be pulled out of the window into one of its own, which
  follows the pointer where the desktop can do that. `Window::start_window_drag`,
  `WindowOptions::carried` and `Window::open_out` are what it's made of. The `tabs`
  example shows it.
- A toggle group's fill can be slid along and thrown, as a view switcher's can, and a
  switch's knob can be slid across. Apps have nothing to change.
- `Toasts::queue` shows a toast once one with a button, such as Undo, has gone.
- `MenuButton::picture` and `Button::picture` put a small picture before the label, such
  as an account's face.
- `Button::white` is the main action on a picture.
- `picture_shade` shades a picture for words on it. A rounded gradient over a rounded
  picture leaves a bright line along the corners.
- `Tag::indicator` puts a status dot before a tag's words, as `Button::indicator` does.
- `motion::crossfade` fades what a tab shows in over what was there.
- `progress::FINISH` is how long a bar takes to its end, for an app to wait for it before
  it shows what comes next.
- `press::whole_light` lights a whole card or picture, buttons on it included, and
  `Style::picture_light` is the light over a picture.
- `PictureCard::inside` is the style for the button on a card, which goes lighter with it.
- `PictureCard::large` is for the one that matters most on a page, with a larger name, and
  `PictureCard::heading` makes the name a heading. `PictureCard::inside_of` is the style
  for the button on a card with a `fill`, whose words are now read on any colour.
- `PictureCard::picture_behind` has a picture over the whole card that runs out of it at
  its end, with the words and the button before it.
- `GrowEnd::shared_at` says where what both pictures have is, for it to go from one side
  of a card to the middle of a page. `GrowEnd::passing` is for words that look otherwise
  over the other picture, and `PictureCard::grows_from` takes a card's light along.
- A page's header keeps its shadow on a picture that goes to another page and back. The
  shadow was gone on the way, and came at once as the picture landed.
- `GrowEnd::whole` says how large a picture is before it's cropped, so that the same
  picture in a card and on its page lies on itself on the way, with no jump.
- `radial_light` fills with a soft round light, with no steps in its shade.
- `Window::keep_focus` and `return_focus`, and `Ring::place` and `give_back`, put the focus
  back where it was on a page that's shown again.
- `PagerState::ends` says how many pages there are each way. A swipe stops at the first
  and the last, which give a little and spring back.
- `Button::glass` is a button that lies on a picture, which shows through it blurred.
- `motion::Swap` fades what a page's tabs show into what the next one does, in a page
  that scrolls.
- The icons `view-fullscreen` and `view-restore`, for filling the screen and going back.
- `staying` is for what a page draws that is the window's, and `with_staying` keeps it
  still as pages change.
- `loose` and `without` draw a page without something that's away from it, such as
  a picture on its way to another page.
- `Ring::toggle` puts the focus ring on a toggle of a `ToggleGroup`, within its track.
  `Ring::control` drew it across the track and the toggle beside it.
- `GrowEnd::shared` is what both pictures have in the middle, drawn once over them, as
  large a share of their height all the way.
- `GrowEnd::shade` is the shade over a picture, which fades all the way as a page grows
  out of it.
- `Window::image_preparer` puts large pictures an app makes on the GPU from a background
  thread, so the first frame with one isn't held up.
- `Window::take_from_scrolling` has what fingers pulled past its end spring back, for
  what takes a swipe from it.

### Changed

- The arrows move along a `PreferencesDialog`'s pages without showing each. Enter or Space
  shows one.
- A `ComboRow` opens its menu as it's let go, as every menu does.
- Dates in the calendar put the month first: "Tuesday, December 22".
- Files over 256 MiB aren't read as pictures, and an animation that would take more than
  512 MiB shows its first frame.
- `desktop::rgb` takes a colour's red, green and blue, where it took `ashpd`'s colour.
- Skaera talks to the portals itself, which is 32 packages fewer than through `ashpd`.
  `profiling`, `smol` and what they brought are gone too.
- `resvg` 0.49 shapes the words in SVGs with the same shaper as Skaera's own text, so
  there's one, not two: seven packages fewer, and an app is 0.4 MB smaller.
- `TabBar`'s tabs grow, shrink and move smoothly as they open, close and are dragged,
  where they jumped. The strip opens and closes by itself with the second tab, so build
  it always. `TabBar::below` is the room under it.
- The arrows move along a `ToggleGroup` without choosing any, as along tabs. Enter or
  Space chooses one.
- Down from a card goes to the button at its foot, and Up or Left from that to the card.
  From something as wide as its page, Up and Down take every row in turn. Arrows across
  no longer go to what's far up or down, or into a header or a bottom bar.
- Up and Down go on from a `Scale`, which only Left and Right change now.
- The focus ring takes 250 ms to fade as it hides, where 70 ms looked like a cut.
- `InlineViewSwitcher` has no strip behind its tabs, as `ViewSwitcher` has none. The
  count beside a tab's label is a plain number.
- The window's buttons stay still while a page grows out of a picture. They faded out
  and came back.
- A `PictureCard` lights under the pointer, its button included, over 160 ms, and fades
  over 260 ms. It still doesn't rise.
- A bar that glides goes to its end in 0.35 seconds once the work is done, where it took
  0.8 as for any other figure.

### Speed

- The shaders are compiled with Skaera, not each time an app starts. An app is 0.8 MB
  smaller, and shows its first frame about 10 ms sooner.
- An app's window opens sooner. Each start waited 25 ms for what can be done aside, or
  not at all: the keyboard's map and compose sequences are read on a thread of their
  own, a window is made at its display's scale at once rather than made again at it,
  one image is made for its first frame, not three, and the first atlas textures are made
  while it's laid out.
- With one GPU, only its own Vulkan driver is loaded, not every one that's installed: 24
  ms less at the start, and 25 MB less memory.
- The system's fonts are looked into on several threads, and each once: 7 ms where it was
  21. Text in a weight or style that's new to an app no longer opens every font file
  again, which held up a frame by 3 ms.
- Pictures and letters of a layer are drawn once for each atlas texture they're in. They
  went back and forth between textures, with a draw for each turn, once an app had shown
  many pictures.
- Room in an atlas is used again as soon as one tile leaves it, not once all beside it
  have.
- A window makes its second and third image only as it's drawn again, so resizing one
  makes a third of the images, and a menu or a dialog takes less memory.
- The desktop's settings are read in one call before the first window, where it took six.
- Pictures are scaled two to four times as fast, by our own scaler in place of
  `fast_image_resize`: a 12-megapixel photo to a thumbnail in 30 ms, not 139. It's also
  exact, where the old one was some way out along hard edges.
- What floats isn't drawn while it's faded out whole. A page growing out of a large
  picture takes the GPU about 8 ms a frame, where it took 13 and missed frames on a
  90 Hz display.

### Scrolling

- A finger held on the scrollbar while it shows drags it, to go through a long page
  quickly.

### Fixed

- An app goes from dark to light with the desktop at once. One that kept still stayed as it
  was until something else drew it again.
- The sliders for a colour of your own show the focus ring.
- Rows in the Keyboard shortcuts dialog no longer light up, as they do nothing. Its
  "No results found" is in sentence case.
- With the pointer exactly on the line between two items that touch, only one of them is
  hovered. `Bounds::is_under` tells which; `Bounds::contains` still has both edges in.
- A very wide or tall picture no longer crashes the app. It's scaled to what a GPU can
  show, and one that still can't be shown is left out.
- A picture's path that leads to a pipe or a device is refused. It could hold up the
  loading of pictures for good, or fill the memory.
- A small file with thousands of frames can no longer fill the memory.
- A bad video or web frame from another process is left out, where it crashed the app.
- Pasting from an app that doesn't answer gives up after 2 seconds in all, not for each
  type it offers, which could take 20.
- An app's own SVG icon can't draw another file into itself, as pictures already couldn't.
- The last frame of a movement is always shown. With the screen busy it could wait for the
  next change.
- Changing the desktop between light and dark, unplugging the mouse, or a picture dropped
  as it's drawn could crash an app.
- A spinner in something that moves or grows turns about its own middle.
- The desktop's blur behind a see-through window stops at its edge, not its shadow's.
- A finger can drag a `Scale`. It only set it with a tap.
- Enter no longer gives an `AlertDialog`'s default answer while that's faded.
- A `SpinButton`'s buttons, arrows and wheel go on from a number being typed.
- Accents and other compose sequences are the ones of the system's language where only
  `LANG` is set, as on most systems. They were always the plain ones.
- A key map that can't be read no longer ends the app at the next key.
- Another program's picture with less memory than it says, or that the driver won't take, is
  left out. It ended the app.
- A faint light on a dark page fades in with no steps. The noise that hides them was up to
  four times too weak, and twice too strong in a soft shadow on a light page.
- Down from Back goes into a page whose content is in a narrow column. It did nothing.
- With animations off, a focus ring part way through its fade goes at once.
- The button on a `PictureCard` lights under the pointer. With its card lit, it was the
  same grey as at rest.
- What an app saves in `on_app_quit` has 10 seconds to finish, not 100 ms, which a busy
  disk could take longer than.
- An app's windows go as soon as it quits. They stayed until it was done with what it
  was writing, which takes a while when the disk is busy.
- Closing or moving a tab before the one shown in a `TabBar` no longer sends its fill
  sliding, and closing the first one while it's shown does.
- The press that chooses a tab or a toggle no longer squeezes the fill on its way there.
- The pointer reaches the edges of the screen in full screen. A window that had floated
  lost it in the outer 10 points.
- The focus ring ends where its item does as a page scrolls it under a header or behind
  a bar at the foot. It went on 6 points over them.
- The focus ring moves from item to item in a grid or a list as it does between
  controls. It jumped, with nothing to see of it.
- A page scrolls with the pointer on a `PictureCard`'s button.
- A picture cut off by a header as a page grows out of it stays cut off there as it sets
  off, and comes in on the way. It jumped over the header, and lost its top for a frame.
- A picture that fills a box keeps to its height. In a plain box, not a flex one, it was
  as tall as its own shape made it, such as one shown while a sharper one loads.
- A card's picture leaves nothing behind as a page grows out of it. A square in the card's
  colour stood in its place, and showed where the card was lit.
- The light on a picture goes with it as a page grows out of it, and fades over 260 ms
  from as lit as it was. It was gone in a frame or two. Give `whole_light` its spot.
- Another process's frame (`Shapes::paint_dma_buf`) fades with what it's in. It was always
  drawn whole.
- Nothing new lights while a page is held past its end. What had come under the pointer
  lit once the fingers paused, and went dark again when the page was back.
- A page swiped away goes straight across. The start of the swipe pulled what's on it
  down a little, where it stayed until the fingers lifted.
- An arrow into a list or grid puts the focus ring on its item at once. For a frame it
  was on the item the keyboard was on there last, and it jumped.
- The focus ring stays on its item while its page scrolls, and so does the one fading
  from the item before. They were left behind.
- A scrollbar's thumb dragged back to just where it was picked up brings the page back
  with it.

### Removed

- `PictureSpot::mark` and `GrowEnd::on`. `PictureSpot::holds` takes the picture itself.
- `ContextMenuArea::long_press`. A finger held on a touchscreen opens its menu without
  it, and `Lift` has an item rise as it's held.
- About 2,300 lines that Skaera and its apps don't use. Among them: `Window::prompt` and
  what drew it (`AlertDialog` is the widget for that), the `colors` module,
  `focus_next_section` and `focus_prev_section`, `with_rem_size` and `set_rem_size`, `Svg`'s `with_scaling`, `with_translation` and
  `with_rotation`, and helpers of `Context`, `ScrollHandle`, `Bounds` and `Keystroke`.

## 2026.12.25

### Navigation

- A page can grow out of the picture that opened it, and go back into it, instead of
  sliding (`NavigationView::grows`).
- Going back while a page is still arriving turns it round where it is, where it
  jumped to its place first.

### Speed

- A page's first frame takes about a fifth less time. A label that may be cut short
  (`truncate`) is laid out once, where it was laid out to be measured and again to be
  drawn.

### Changed

- `Pager`'s pages settle on a spring. Let go, a page goes on at the speed it had, and
  one gone to with `PagerState::slide` or a wheel gathers speed from rest, or keeps what
  it has part way through another.

### Fixed

- A picture's round corners no longer go square in some frames as it's scaled within
  a box that clips it.
- A label in several fonts or weights is cut where its own letters end, where it was
  measured in the first font alone.

## 2026.12.24

The first release. With 0.1.0 below, this is everything changed since GPUI 0.2.2, the
UI framework Skaera began as a copy of.

### Calendars

- Calendar widgets: `Calendar` picks a date, `MonthView` shows a month's events
  and `WeekView` shows up to seven days by the hour.
- `MonthView::scrolling` and `WeekView::scrolling` move through time without
  end.
- A click on an empty time in a week starts an event there.
- Times read by 24 hours or by 12 (`CalendarClock`).

### Navigation

- `TabBar` is a strip of tabs that open, close, move and scroll, such as folders. A tab
  can be dragged to another strip.
- A swipe on a touchpad or touchscreen goes back and forward between pages,
  the page following the fingers (`NavigationView::swipe`,
  `NavigationSplitView::swipe`).
- `NavigationView::forward_follows` brings the next page in with the fingers.
- Pages slide the same way everywhere, on a spring with a soft shadow. The page
  behind stays where it is and dims evenly, without flickering in a slow swipe.
- `SidebarItem::under` puts something behind a row's icon and title.
- A search bar opens without shaking the page. The page glides down to make room and
  the field drops into its place, never past it (`SearchSlide`, in place of
  `SearchBar::progress`).
- A menu, dialog or page that takes a moment to build no longer skips ahead as it
  opens. Motion carries on from where it was last drawn, in every app.
- A sidebar row swiped to stays lit as its page lands, where it dimmed and faded in
  again.
- A quick swipe across a narrow window shows the page going, where it flashed from
  one place to the other.
- The sidebar's highlight glides from place to place with a swipe, with no steps in
  its shade (`dithered_fill`).
- A `ToggleGroup`'s track shows on a card, where it was the card's own colour.
- Menus, popovers, dialogs, sheets, toasts and tooltips open and close without
  drawing the window behind them again: about a fifth of the work for each frame
  (`Window::paint_floating`).
- Highlights, the focus ring, the caret, scrollbars, switches and progress bars change
  without drawing the rest of the window (`motion::paint_moving`).
- `Presence::sync` returns nothing. `Presence::moving` says whether to draw another
  frame, for something that isn't given its `Phase`.
- What fits its window or dialog stays still, and a short area gives less. It hitched
  under fingers as it bounced.
- A toast's close button takes no keyboard focus, unless the toast stays until it's
  closed.
- `ItemStatus::away` takes the name pill away at once as something opens over it.
- What has more to scroll to bounces at its ends under fingers, on a touchpad or a
  touchscreen.
- `Pager` turns endless pages with a swipe, making only those in sight.
- `OverlaySplitView`'s sidebar slides on a wide window too.
- `ViewSwitcherBar`'s tabs are taller, and a tab with a count keeps its label.

### Dialogs, menus and popovers

- A menu too tall for the screen scrolls to its edges, where its padding cut the rows
  short. Rows fade where there are more, and the scroll bar shows.
- A dialog shown as a bottom sheet closes with a swipe down.
- A dialog too tall for its window scrolls under its header.
- Everything that floats is solid: menus, popovers, dialogs, toasts, `ItemStatus` and
  `ActionBar`. Build an `ActionBar`'s buttons in `Style::raised`. `Style::on_glass`,
  `Style::over_blur`, `Style::blurred` and `style::allow_blur` are gone.
- Popovers and sheets move smoothly. A popover comes to rest rather than stopping
  a hair short, and a sheet takes a little longer to rise its whole height.
- `Toast::drain` empties a ring round the close button, in place of a line along the
  foot.
- They grow out of the pointer or the button they open from, and back into it.
- `Lift` makes an item answer a finger held on it: it presses in and lifts, then
  the window dims with its menu beside it. That works right after the pointer was
  used too, where the plain menu came.
- On a touchscreen, what has `on_drag` can be dragged after a short hold, before its
  menu comes or after. Files can be dragged to other apps the same way.
- Blur is free of banding under any tint. `Window::paint_backdrop_blur` takes
  how opaque the tint is.
- In the dark style, popovers and dialogs are dark grey on the black page.
- `AboutDialog` has a larger icon, sliding pages and a Report a problem button
  (`report_problems_at`).
- `Popover::beside` opens a card at the side of what it's about, and
  `Popover::initial_focus` opens it on a field.
- Escape in a popover's field closes the popover.
- The main menu ends with Keyboard shortcuts, About, then Settings.
- `WindowOptions::foreign_parent` makes a window a dialog of another app's, by the
  handle that app exported, as a portal is given.
- A toast's words stay inside it when they wrap or have a detail.

### Keyboard

- Page Up, Page Down, Home and End move by a page or to its ends, and take the
  focus along.
- The focus ring is a 2.5-point line with a clear gap round its item. It is
  on the next item at once, its gap opening from the side it came in by, and the
  line starts thicker the longer the jump.
- An arrow with nowhere to go moves the ring a little that way and back
  (`Window::take_focus_stopped`), on every control: over files or a page that scrolls,
  and at the end of a scale, a number, a day's events or an alert's only answer
  (`Window::stop_focus`).
- `Calendar`'s weeks are a little further apart, so the focus ring is clear of the days
  over and under it.
- A highlight that fades in no longer begins with one frame at full strength
  (`motion::mix`).
- What the keyboard lights fades in with the focus ring (`motion::FOCUS_IN`), not
  ahead of it.
- Left and Right go to what is level before something nearer.
- A tooltip shows for the pointer, never for the keyboard's focus.
- An arrow scrolls a page when only text is left that way, and never the page beside
  the one the focus is in.
- Arrows leave a list or grid from the item the keyboard is on, and enter it level
  with where they came from. They used to go by the middle of the whole view.
- Up from tabs along the foot goes into the page, where it jumped to the header or
  scrolled the page to its top.
- Up from a page reaches all of its header, even a Back button outside the page's
  column. Left and Right go along the header, and an arrow straight back returns to
  the control just left.
- On a card, the focus ring goes round the whole row, one with a switch too. An app
  that rings its own rows uses `Ring::card_row`.
- A search field has no focus ring and no Clear button. Its caret shows it has the
  keyboard, and Escape empties it. `SearchEntry::focus_ring` is gone.
- `Window::focus_was_visible` says whether the ring showed before the key being
  pressed, so that closing a search lights nothing that wasn't lit.
- About's header shadow runs from side to side.
- A `ProgressRow` lights with round corners, and keeps its height while it runs.
- The arrows move along a view switcher's tabs without opening them. Enter or Space
  opens one.
- Tab moves between sections in every window, with no code in the app.
- Escape no longer lights what the pointer opened: after closing Settings with it,
  the menu button had the ring and its tooltip.
- A dialog gives the focus back to what opened it, even through a menu
  (`Window::return_focus_after`).
- Home and End reach the first and last item of a long list or grid, even if
  they weren't in sight.
- An open menu keeps Alt+Left and Alt+Right from the page under it.
- When a focused control goes, the focus moves to what took its place, or the
  next arrow goes on from there.
- Enter and Space press a control only if they went down on it, so opening a
  dialog with Enter can't answer it too.
- Space opens an item in a list or grid with no selection, as Enter does.
- In a week, Left and Right keep to the time when they turn to another week, and
  Escape on an event goes back to its day.
- Escape closes an open menu or popover before an app's own binding for Escape.
- A `MenuButton` with only an icon is named by its menu's label.
- `StatusIndicator::announced` tells screen readers as its words change.
- An error under a field is announced as soon as it appears.
- A screen reader can open a day from its heading in a week.
- The focus ring hides after three seconds with no key pressed, in every app that
  passes `Window::focus_visible` to it. The focus stays where it was, and the next key
  shows it again. An app with a timer of its own for this can drop it.

### Buttons, fields and rows

- Text fields can hold several lines (`TextInput::lines`): Enter starts a
  line, Ctrl+Enter submits.
- Every button with only an icon has a tooltip, with its keys
  (`Button::shortcut`).
- A tooltip hides when its button is pressed or its menu is open.
- `CheckButton::flat` is a row with a plain tick at its end.
- `ActionRow::stacked` and `ColourRow::stacked` put a row's control under its
  title, for narrow windows.
- `ActionRow::ticked` marks the row chosen among several.
- `PictureCard` is a picture on a card with a name, a line and a button. It sinks
  in under a press.
- `collections::press_in` has a picture sink in under a press. It stays still under
  the pointer.
- `ItemStatus` gives a selected or focused item's full name in a pill at the
  foot of a page, growing out of its corner.
- Selected text is easier to read.

### Scroll bars

- The scroll bar is a hairline: 3 points wide, 5 under the pointer, lighter, and with
  no track behind it. It's as easy to catch as before.
- It slides in from the edge, springs wider, and squashes against its end as the page
  bounces (`ScrollHandle::stretch`).
- A list in a dialog scrolls smoothly: an area with nowhere to scroll no longer
  glides along with the one inside it.

### Presses and highlights

- One set of rules for every press and highlight, in the guidelines. A control
  with a shape at rest bounces, a row darkens, a picture presses in, and a switch
  moves only its knob.
- The chosen fill in a toggle group and in tabs slides to the next one, thinning
  as it goes, and each label brightens as the fill passes.
- Every highlight is as clear as the next, on any surface: a set step lighter than
  what's behind it for the pointer, for what's chosen and for a press
  (`Style::hover`, `Style::selected`, `Style::pressed`, `Style::on`).
- What's chosen lights under the pointer too.
- Highlights come in 40 ms and go in 120, where they took 100 and 160.
- A row on a card lights with round corners, a little clear of the card's edges.
- Every button in a header acts as it's let go, so a drag from any of them moves the
  window. Menu buttons opened on the press, and Close kept the drag.
- Every highlight fades in and out, in menus, switches, ticks, split buttons and
  drop targets too. Text fades with the fill behind it.
- A press shows however quick the tap, and Enter and Space show it too.
- A press on a tick's label or row presses its box, and a `ComboRow` lights all
  along.
- For an app's own parts: `preferences::row_fill`, `drop_glow`,
  `motion::reveal_still` and `App::is_dragging`.
- What the pointer passes over while a page scrolls no longer lights up. What's
  under it lights once the page stops.
- Pressing the chosen toggle of a `ToggleGroup` presses it in.

### For games

- `Window::lock_pointer` holds the pointer where it is, hidden, and says how far it
  moves: at the desktop's pointer speed, and raw. The app hears when the desktop lets
  it go, and `Window::unlock_pointer` says where it comes back.
- `Window::keep_screen_on` keeps the screen from blanking.
- `App::prompt_for_paths_of` offers files of one type (`FileType`).
- `MenuItem::picture` puts an account's face where the icon goes.
- `Window::paint_opaque_dma_buf` draws frames that have no alpha, whatever is in their
  fourth byte. `SurfaceView::opaque` does too.
- The `game` example shows the first four.

### Icons and text

- The shared icon set grows from 27 to 102 icons, all redrawn at one weight.
- Icons in buttons are 16 points, as they are everywhere else.
- `text_fade` fades out text too long for its line.
- `line_clamp` with `text_ellipsis` fills every line it's allowed, and cuts the last
  one where it ends. It could run past the edge, cut in the middle of a letter.

### Look and drawing

- Selected text has a square highlight, no wider or taller than its letters. It was
  rounded, and as tall as the field's line.
- `hold_slow_frames` is gone: slow frames hold motion back in every app now, and
  a text field's caret always blinks.
- `SidebarItem::swiped` has the sidebar's highlight fade from one row to another with
  the fingers during a swipe.
- A dark page sliding over another has a fine line down its own edge, over a window's
  art too, which fades in and out with the slide.
- The accent keeps the hue chosen on the desktop, softened a little and made light
  or dark enough to show. It was the nearest of ten colours, so yellow came out
  green.
- The dark style is true black.
- Boxes and their shadows sit on whole pixels, so their edges stay sharp.
- A page sliding slowly no longer flickers: its text, icons and boxes all move by
  the same whole pixels.
- A page sliding over another no longer leaves a bright line on a picture under
  its edge, nor a round corner where it cuts across.
- A page held a hair from its place in a swipe no longer shows a line of the page
  under it.
- The shadow beside a sliding page is smooth, with no bands.
  `Background::dithered_over` does the same for any gradient.
- A `ViewSwitcherBar`'s tabs have more room round them.
- A `PreferencesPage` draws its groups in its own style, so they're no longer too
  dark in a dialog.
- Scroll bars keep clear of the window's rounded corners.
- A list or grid with room under its last item draws the rows scrolling through
  that room.
- The caret fades as it blinks.
- `SharedImage` and `MappedImagePool` draw pictures an app makes itself, in SDR
  or HDR ([Images](docs/images.md#pictures-an-app-makes)).
- Video frames are drawn as a decoder leaves them, in eight bits or ten, HDR
  included, without being copied (`VideoFrame`, `Shapes::paint_video`).
- Pictures and video frames can be drawn at any angle (`Window::paint_turned_image`,
  `VideoFrame::angle`).
- `Window::paint_live` paints what changes when the app says, such as a video, and
  nothing else of the window with it.
- An animated picture coming back on screen no longer races through the frames
  it missed.
- `fade_after` sets how long a picture must take to load before it fades in.
- Words and icons change colour by themselves (`Window::paint_coloured`).
- A path can have several colours (`Path::fill`, `Path::push_quad` and
  `Shapes::paint_filled_path`). `Path::fills` replaces `Path::color`.
- `motion::Layer::scaled` draws something at any scale without moving what's round it.
- `loading_after` sets how long a picture must take to load before `with_loading`'s
  element shows. With none, it shows from the first frame.
- A picture that covers its box (`ObjectFit::Cover`) is cut to the box and its
  corners.
- A picture no longer fails to load when the process about to decode it dies before
  reading it. Another one decodes it.

### Speed

- Windows open sooner. Calling `Desktop::request` before making the
  `Application` helps most.
- Pages of deeply nested boxes lay out in a fraction of the time.
- `kept` redraws something that only moves, such as a swiped page, from a
  recording.
- A scrolled page slides by itself, without the window being drawn for each
  frame. What follows it, such as its scroll bar, is painted by
  `Window::follow_scroll`. It's drawn each frame as before while something asks
  where it's scrolled to with `ScrollHandle::offset`: use `offset_as` for what
  changes only now and then, and `offset_now` for a listener.
- A long list slides too (`uniform_list`). It builds half a view more of its rows the way
  it's going, and is drawn again only when those run out.
- Going to another page, choosing in a `ToggleGroup` and buttons lighting up
  don't draw the window for each frame either.
- Shapes of one kind are sent to the graphics card together.
- A page being left is painted from the last frame instead of being made again
  (`shown` and `last_shown`).
- A picture is put on the graphics card by the thread that decodes it
  (`PlatformAtlas::prepare`), so the first frame it's in no longer waits for
  the driver.

### Keyboard and pointer

- The Menu key or Ctrl+M opens a context menu.
- Window shortcuts such as Ctrl+W keep working after the focused control goes
  away.
- The arrow keys stay inside an open dialog or popover.
- A list scrolling to its focused item leaves room for the focus ring.
- Only links show the hand pointer.
- `on_pinch` hears two fingers spread or close on a touchpad or a touchscreen, to zoom
  what's under them (`PinchEvent`). On a touchscreen, two fingers over anything without it
  scroll as before.

### What to change in your app

- `accent_family` and `SYSTEM_ACCENTS` are gone. `muted_accent` gives the accent for
  any colour from the desktop, and `ACCENTS` is only for telling things apart.
- A box shadow's `blur_radius` is now CSS's blur radius. Double the values you
  tuned by eye to keep their look.
- Shift+F10 no longer opens a context menu.
- Draw what you put in a dialog or popover with `dialog::content_palette`, or
  its buttons are too dark to see.
- `progress_fill` and `sweep_fill` take the corner radius to follow.
- `style::ACCENTS` has ten colours, with their names in `ACCENT_NAMES`.
- `PAGE_FADE`, `PAGE_PARALLAX` and `PARALLAX` are gone.
- Rust 1.98 is enough to build the crates.
- The repository is now `Mars7x/Skaera`, with a capital S.
- Drop any timer of your own that hides the focus ring.
- Ask for `ScrollHandle::offset_as` or `offset_now` in place of `offset` where the exact
  position isn't needed as the page is drawn, or it's drawn for each frame of a scroll.
- Skaera brings 26 fewer packages with it. An app that used `skaera::ctor` adds the
  `ctor` crate itself, and `ImageFormat::ALL` replaces `ImageFormat::iter`.

## 0.1.0 (2026-12-16)

An early version, used by Cubby and Jellyfiche before the first release: a UI toolkit
for Linux with Wayland, and the widgets they share. The changes below are from GPUI
0.2.2.

### New name and layout

- GPUI is now Skaera, and apps depend on one crate, `skaera`, with the widgets
  at `skaera::widgets`.
- An app starts with `skaera::sandbox::dispatch()`, then
  `skaera::Application::new()`.
- Changed third-party code is in `vendor/`, each crate with a `PATCHES.md`.

### Widgets

- A full set of widgets: header bars, sidebars, split views, buttons, fields,
  menus, dialogs, lists, grids, toasts and more.
- Layouts adapt to a phone's width, where dialogs become bottom sheets.
- Lists, grids and tables have selection, drag and drop, and lazy loading.

### Wayland

- Windows are drawn on the GPU and handed over without copying, and only the
  changed parts are sent.
- A window that isn't changing uses no CPU.
- Menus are real Wayland popups.
- Files drag in and out, with copy or move.
- Touchscreens scroll, fling and tap.
- The style, accent colour, reduced motion and caret blink follow the desktop.
- Without a working GPU, the app exits with a clear message.

### Pictures

- Pictures from outside the app are decoded in locked-down helper processes
  ([Sandboxing](docs/sandboxing.md)).
- Pictures load off the main thread, at the size they're shown.
- JPEG XL and animated PNG join PNG, JPEG, WebP, GIF, SVG and Windows icons.
- HDR pictures show in HDR on an HDR display.

### Drawing and text

- Frosted-glass blur, soft text shadows and rounded corners that clip cleanly.
- `SurfaceView` shows another program's live frames.
- Inter is included, and the system's sans-serif is the default font.
- Lines wrap correctly in every language, and editing works in right-to-left
  text.
- Letters are evenly spaced at fractional scales.

### Scrolling and motion

- Mouse wheels glide and touchpads fling.
- All motion follows the desktop's reduced-motion setting.

### Accessibility and keyboard

- Screen readers can read every widget and follow the caret in text fields.
- The arrow keys move the focus to what's next on screen.
- Tab moves between the parts of a window.

### Fixes

- A dashed line with a zero-length dash no longer freezes the app.
- Removing a picture from the texture cache no longer crashes.
- A missing fallback font no longer crashes.
- A click that causes a redraw no longer reaches an old handler.

### Removed

- macOS, Windows, X11, FreeBSD, Android and web support.
- The HTTP client: pictures load from files and bundled assets only, and
  `App::http_client` is gone.
- Screen capture, the inspector, action schemas and app menus.
- The `x11`, `macos-blade`, `screen-capture`, `windows-manifest` and
  `runtime_shaders` features.

### What to change in an app that used GPUI

- Rename `gpui` to `skaera`.
- `Application::on_open_urls` and `on_reopen` return the app.
- `GlobalElementId` is a hash.
- Platform code implements `completed_frame(wants_another)` and receives an
  `A11yUpdate`.
