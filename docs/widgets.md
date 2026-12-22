# Widgets

`skaera-widgets` is Skaera's widget set. Apps reach it as
`skaera::widgets`. Skiff, Aera and Luma are built from it.

Each widget is named after its libadwaita or GTK counterpart and behaves
like it, drawn in Skaera's own look. Every widget can be used with a
screen reader and from the keyboard. [hig.md](hig.md) says how to use them
to design an app; this page says what each one is and does.

## Getting started

Set the widgets up once, before the first window opens:

```rust
skaera::sandbox::dispatch();
Application::new()
    .with_assets(skaera::widgets::icons::Assets)
    .run(|cx: &mut App| {
        skaera::widgets::init(cx, skaera::widgets::Desktop::read());
        // open windows here
    });
```

- `icons::Assets` serves the shared icons. An app with icons of its own
  serves them from its own asset source and hands any name it doesn't know
  to `icons::Assets`.
- `init` registers the Inter typeface, reads the desktop's settings
  (`Desktop::read`), installs the palette and keeps following the desktop
  ([The desktop's settings](#the-desktops-settings)).
- Call `Style::follow_window` from `cx.observe_window_appearance` so the
  palette follows the desktop's light or dark style in each window.

### Building a widget

Most widgets are builders. Start with `new`, chain options, and finish
with `build`, which takes the palette (and, for some widgets, the window
and context):

```rust
let style = cx.global::<Style>().clone();
Button::new("save")
    .primary()
    .label("Save")
    .on_click(|_, window, cx| { /* ... */ })
    .build(&style)
```

The palette is the `Style` global (`cx.global::<Style>()`). Code that
draws without a `cx` to hand reads the same palette with
`Style::current()`, or `Style::with_current(|style| ...)` to avoid a copy.
An app that builds its own palette installs it with `style.install(cx)`,
not `cx.set_global(style)`, so that `Style::current()` follows it.

Widgets keep no app state. They take plain data and callbacks. What they
need between frames (hover, press, fades, springs) they keep themselves.

## Map of the widgets

| Module | What's in it |
| --- | --- |
| `button`, `switch`, `toggle_group` | `Button`, `Switch`, `ToggleGroup` and `Toggle` |
| `header_bar`, `window` | `HeaderBar`; the window's frame, its buttons and the area that moves it |
| `navigation` | `ToolbarView`, `NavigationSplitView`, `OverlaySplitView`, `NavigationView`, the view switchers, `Sidebar`, `Pager`, `Clamp`, `PathBar`, `ActionBar`, and the breakpoints |
| `menu` | `Menu` and `MenuItem`, `PopoverMenu`, `MenuButton`, `SplitButton`, `Popover`, `ContextMenuArea`, and placement |
| `input` | `Entry`, `PasswordEntry`, `SearchEntry`, `SearchBar`, `CheckButton`, `CheckRow`, `RadioRow`, `LinkButton`, `SpinButton`, `SpinRow`, `Scale`, `ExpanderRow` |
| `text_input` | `TextInput`, the text field the entries hold, of one line or several |
| `preferences` | `PreferencesGroup`, `PreferencesPage`, `PreferencesDialog`, and the rows: `ActionRow`, `SwitchRow`, `ComboRow`, `EntryRow`, `PasswordEntryRow`, `ButtonRow`, `ColourRow`, `Footnote` |
| `dialog`, `scrim`, `about` | `Dialog`, `AlertDialog`, `ShortcutsDialog`, `Scrim`, `AboutDialog` |
| `feedback`, `toast` | `StatusPage`, `Banner`, `Tooltip`, `Avatar`, `Badge`, `Tag`, `StatusIndicator`, `ProgressRow`; `Toast`, `ToastOverlay` |
| `progress`, `level_bar` | `Spinner`, `ProgressBar`, `LevelBar` |
| `collections` | `ScrolledWindow`, `ScrollBar`, `ListView`, `GridView`, `ColumnView`, `LazyRows`, selection, drag and drop |
| `calendar` | `Calendar`, `MonthView`, `WeekView`, and the events they show: `CalendarEvent`, `CalendarColour`, `CalendarClock` |
| `shortcut_label`, `surface_view` | `ShortcutLabel`; `SurfaceView` |

The foundations every widget stands on:

| Module | What it does |
| --- | --- |
| `style` | The design tokens: colours (`Colours`), type sizes (`text`), corner radii (`radius`), spacing (`space`) and control sizes (`size`), and the `Style` palette |
| `desktop` | Reads the desktop's settings through the XDG Settings portal |
| `motion` | Durations, the easing curve, springs, fades, and the clock all motion reads |
| `press` | How a button's fill answers hover and a press |
| `focus` | The keyboard focus ring |
| `icons` | Crisp icons (`icon`), the shared icon set, and the typeface |
| `pixels` | Placing things on whole device pixels |

## Window and navigation

The widgets a window is laid out with and moved about in, in
`skaera::widgets::navigation`. The `navigation` example builds a window
from all of them and narrows to a phone's width.

### Breakpoints

Skaera lays out in one pass, so a widget can't measure its own width
before it's drawn. Instead the app reads how much room it has and tells
each widget how to lay out (`navigation::breakpoints`):

- `breakpoints::available_width(window)` is the window's width, less a
  floating window's shadow.
- `Layout::of(width)` is `Phone` up to 412 points, `Narrow` below 600 and
  `Wide` from 600.
- `Layout::collapsed()` is what a split view's `collapsed` takes.
- `switcher_at_foot(width)` (below 550) is what a `ViewSwitcherBar`'s
  `reveal` takes.

### ToolbarView

Bars along the top and the foot, round the content.

- Give it the content's scroll handle (`scroll`). The top bar then casts a
  soft 14-point shadow (`SHADOW_HEIGHT`) over content scrolled under it,
  and the bottom bars cast one while there's more below.
- Content that doesn't scroll by one handle gives each edge its own source:
  `top_shadow` and `bottom_shadow` take an `EdgeShadow::Scroll`, or an
  `EdgeShadow::Strength` the app works out itself. These draw even where
  the view has no bar on that edge.
- `content_top` moves the top shadow below a strip that stays put at the
  content's top, such as a list's column titles.
- `shadow_colour` and `shadow_inset` are for an app with its own edge look.
- `frosted(true)` is only for a view already over blur, such as Skiff's
  game page over its art: the content runs under the top bars, which blur
  it.
- Apps never place header or footer shadows themselves.
  (`window::header_shadow` and `footer_shadow` are the low-level pieces.)

### Split views

`NavigationSplitView` and `OverlaySplitView` put a sidebar beside the
content.

- The sidebar runs the window's full height, flush with its edge. Only its
  colour sets it apart; there's no line between it and the content.
  `divider` adds one where both sides share a colour, such as over art.
- It's never a floating card, and never a panel over the content on a
  dimmed layer.
- The two panes' header bars share the window buttons: GNOME's start
  buttons go in the sidebar's header, its end buttons in the content's.
- **Collapsed** (below the breakpoint) the view becomes two pages.
  A `NavigationSplitView` starts on the sidebar, full screen; choosing in
  it (`show_content(true)`) pushes the content over it, with Back in its
  header (`on_show_sidebar`). An `OverlaySplitView` starts on the content
  and pushes the sidebar (`show_sidebar`, `on_close_sidebar`).
- On a wide window an `OverlaySplitView`'s sidebar is a flap: hidden or
  shown, it slides, and the content takes up or gives the room. Put the
  button for it (`sidebar-show`) at the start of the content's header. `sidebar_position` puts it at the end.

### NavigationView and NavigationPage

A stack of pages, as in a settings app.

- The app keeps the stack. It hands the view the page on top and its
  `depth`.
- A deeper page slides in from the end over the one before, which drifts
  back and dims. Going back uncovers it. A page at the same depth fades in.
- The page being left is drawn only when the app hands it over
  (`leaving`). An app that times the move itself passes `transition`.
- With a `SwipeState` the app keeps (`swipe`), two fingers on a touchpad, or
  one on a touchscreen, go back and forward. The page follows them right,
  uncovering the one under it, which the app hands over (`under`) while
  `SwipeState::uncovered` is above nought. Left pulls it a little and goes
  forward. Where the app can draw the page forward leads to before going
  there, `forward_follows` has it come in with the fingers instead; hand it
  over (`over`) while `SwipeState::covered` is above nought. A collapsed `NavigationSplitView` takes one too (`swipe`). Don't
  give one to a view holding something that scrolls sideways.
- A page's header has its title in the middle and Back, an icon alone, at
  its start. A page with its own header (`header`) puts Back in it with
  `navigation::back_button`.
- An app whose keyboard focus sits outside the view uses
  `navigation::is_back_key` and `is_forward_key` to pass those keys on.

### View switchers

Tabs choosing which of a few views a page shows.

- `ViewSwitcher` goes in a header bar.
- `ViewSwitcherBar` goes along the foot of a narrow window (`reveal`).
  There each tab's icon sits over a smaller label, so many tabs fit.
- `InlineViewSwitcher` goes inside a page, in a rounded track.

Each tab is an icon and a label in a pill. The tab shown is filled in
place: the fill fades in where it is, and nothing slides between tabs. A
count shows as a neutral `Badge` after the label.

### Sidebar

Sections of rows under headings (`Sidebar`, `SidebarSection`,
`SidebarItem`).

- Each row has an icon, a title, and at its end a note (`suffix`), a
  count (`count`, a neutral `Badge`), or something of the app's (`end`).
- The chosen row is filled grey. The fill fades from row to row; it
  doesn't slide or spring.
- `footer_section` keeps sections at the foot while everything fits, with
  `footer` above them.
- The sidebar is only its rows. The app scrolls it.

### Pager

`Pager` shows one page of a run with no first or last (weeks, months,
pictures), turned by swiping sideways. Every swipe between
pages goes through it, so they all feel the same: it's taken once it's
plainly sideways, keeps to the fingers, turns one page at most and settles
the same way. A scroll up or down is left to what's inside.

The app keeps the current page and is told how many to go on by
(`on_turn`). Make only the pages in sight (`PagerState::in_sight`): one at
rest, two on the way. Move with `PagerState::slide` when a button or key
goes to another page, so it slides as a swipe would, and `rest` where
there's nothing to slide from. For rows without end, as `MonthView`'s
weeks, make the state with `PagerState::rows` and take the swipes with
`PagerState::listen`: they fling on and stop on a whole row, or
on a better one near by (`PagerState::land`).

A finger on a touchscreen swipes as a touchpad does. A swipe is never the
only way: give previous and next buttons too.

One swipe goes on by one page, however long, and resists more the nearer it
gets. A hard flick goes further, by up to five, and on a
touchpad fingers that stay down keep taking pages with them. `PagerState::slide_through`
slides past several small pages at once, as a timetable does to a day chosen
from its strip. Anything shown elsewhere can go along with the pages by
drawing from `PagerState::offset`, as `Calendar::going` does in a strip of
days over a timetable.

### Clamp, PathBar and ActionBar

- **`Clamp`**: a centred column at most `maximum_size` wide (600 points).
  Given its room (`within`), it narrows its margins from
  `tightening_threshold` (400), as libadwaita's does.
- **`PathBar`**: the folders on the way to the one shown, in one rounded
  track, as in GNOME Files. Pressing a folder opens it (`on_activate`).
  Pressing the folder shown or the empty track, or Ctrl+L, asks for the
  location field (`on_edit`); the app makes it and hands it back
  (`editing`). A folder a drag would drop into shows an accent ring
  (`drop_target`). A long path keeps its end in view and fades out where
  it's cut.
- **`ActionBar`**: GTK's action bar, drawn as a floating pill with a soft
  shadow, holding the actions for what's selected (Aera's Copy, Cut and
  Trash). The app places it near the window's foot and times its coming
  and going.

## Menus and popovers

What opens from a widget or at the pointer, in `skaera::widgets::menu`.
The `menus` example has each one.

### The menu model

`Menu` and `MenuItem` describe a menu, as GTK's `GMenu` does.

- An item can have an icon, a shortcut, a short `detail` beside its label,
  and a `subtitle`: a second line saying what it does ("Steam deletes its
  files"). Screen readers hear the subtitle as the description.
- A shortcut is written `"ctrl-n"` or `"Ctrl+N"` and drawn as key caps.
  The app's key bindings make it work; the menu only shows it.
- An item is plain, a `check` or a `radio`. It can be disabled,
  destructive (red) or the default (bold).
- `section(label, menu)` sets items apart between separators, under a
  heading if it has one.
- `submenu(item, menu)` opens `menu` in the menu's place.
- An item's `on_activate` runs once the menu has closed, in the window it
  was opened from.

### PopoverMenu

The menu in a popover, drawn inside the window.

- The app says whether it's open, where it opens from (`anchor(bounds)`
  for a widget, `at(point)` for the pointer), and what closing does
  (`on_close`).
- Draw it every frame, open or not, so it can fade out and hand the focus
  back.
- Rows are 34-point pills (44 on a touchscreen), lit grey in place under
  the pointer or the keyboard. A menu opened under a still pointer lights
  nothing until the pointer moves.
- A submenu slides in in the menu's place, with a Back row at its top.
- The menu keeps one width: its widest row at any level, 200 to 420
  points.

`PopoverMenu::open_popup` opens the same menu as a native Wayland popup
instead, which the compositor places and which can reach past the
window's edge. Use it for context menus.

- It must be opened from the handler of the press or key that asked for
  it. Where it can't open (in a test, or with no such input), it fails and
  the app draws the menu in the window instead.
- It's as tall as the level shown, and resizes when a submenu opens.
- It's always solid, and appears and goes at once, as GNOME's menus do.
- `MenuPopup::find` gives the open one, for an app or test to close
  (`dismiss`) or choose in (`choose`).

### Buttons that open menus

- **`MenuButton`**: an icon alone (`open-menu`) or a label with a chevron,
  opening a `Menu` or a `Popover`. It keeps whether it's open itself, or
  the app does (`open`, `on_toggle`). While open it stays filled.
- **`SplitButton`**: one pill with an action and an arrow that opens a
  menu, a hairline between them. `primary(true)` puts it in the accent.
- **`ContextMenuArea`**: wraps what a context menu is for. It asks the app
  to open one at the pointer on a right click, near its start on the Menu
  key or Shift+F10, or on a long press where the app turns that on
  (`long_press`, for touch).

### Popover

A card opened from a widget, holding what the app puts in it (Skiff's
account card). It's solid and rounder than a menu. It's placed by its
height as last drawn: a guess on the first frame, put right on the next.

It opens above or below its anchor, or with `beside` to one side of it, for
a card about something in the page. While a menu opened from the card is
open, `held(true)` lets presses on the menu through without closing the card.
`initial_focus` opens it on a field or a month rather than on the card itself.

### Placement

`menu::placement` decides where every popover goes:

- just below what it opens from, 4 points away (`GAP`), with no arrow;
- above when there's no room below, or on the side with more room,
  scrolling, when it fits neither;
- lined up as `Align` says (a header's end by default, the pointer for a
  context menu), flipped to the other edge where it would leave the
  window;
- at least 8 points from the window's edge (`MARGIN`).

At a phone's width a popover narrows to fit. It never becomes a bottom
sheet, as libadwaita's popovers don't.

### Behaviour

- Open, a popover takes the keyboard focus. Every unmodified key goes to it.
- Escape, or a press or the wheel anywhere outside, closes it. That press
  does nothing else. The focus goes back to what had it.
- With animations off it comes and goes at once.

**Solid unless over blur.** Menus and popovers are solid, a step above the
page. They're frosted only over a view that already blurs what's behind
it, such as Skiff's game page over its art. One place decides this: the
palette. A view with blur draws with `style.over_blur()` (`Style::blurred`),
and any menu or popover given that palette is frosted. There's no
per-menu switch. A native popup is always solid, as it can't blur.

## Feedback and identity

What says how things stand, and who someone is, in
`skaera::widgets::feedback`. The `feedback` example has each one.

- **`StatusPage`**: fills an empty view. A large muted icon, a title
  ("Folder Is Empty"), a line saying what to do next, and anything the app
  adds under it. `compact(true)` is smaller, for part of a page;
  `narrow(true)` tightens it at a phone's width.
- **`Banner`**: news about the page that stays until it's dealt with. A
  floating pill under the header bar, 16 points in from the page's edges
  (`banner::INSET`). It has an icon by kind (info in the accent, warning
  yellow, error red), a title, an optional button (`button`,
  `primary_button`) and Dismiss (`on_dismiss`). The app says whether it's
  `revealed`; it grows and fades in and out of its place.
  `narrow(true)` puts the buttons under the words.
- **`Toast`** in a `ToastOverlay`: a short message at the window's foot,
  which doesn't take the focus. A failure stays until it's closed.
- **`Tooltip`**: a small label just below its widget (6 points away), never
  over the pointer. It shows after the pointer rests 500 ms
  (`tooltip::DELAY`, GTK's delay), at once when another tooltip has just
  shown, and at once on keyboard focus. A press on the widget, or Escape,
  hides it until the pointer and focus leave. `Button::tooltip` gives an
  icon button one; `Tooltip::attach` works on any element with an id. Use
  tooltips only for icon-only buttons and words cut short.
- **`Avatar`**: a person's picture, fading in over their initials, which
  show while it loads or if it can't. The initials sit on one of the muted
  accent colours, picked from the name (or `colour_key`, such as an
  account id) so a person keeps one colour. `presence` adds a dot: online
  green, away yellow, do not disturb red, in game the accent; offline has
  no dot and is dimmed. The status is in the accessible name too.
- **`Badge`**: a count in a neutral pill (never the accent), "99+" past 99.
  `on_fill` is for a badge on a chosen fill. View switchers and the
  sidebar draw their counts with it.
- **`Tag`**: a word or two in a tinted pill, by `TagTone`: neutral, accent
  (`Tag::sale`, beside a price), success, warning or error.
  `Tag::file_type` tints by file extension. `over_picture(colour)` draws a
  file's type to read on its picture, the same in both themes.
- **`StatusIndicator`**: a coloured dot (8 points) before words. `presence`
  colours it as an avatar's; `colour` takes any tone. The words are always
  there; the colour only sorts them. `status_dot` is the dot alone, which
  `Button::indicator` and `MenuButton::indicator` put before their label.
- **`ProgressRow`**: a row for a boxed list showing work under way: an
  optional picture or icon, a title with its detail, a thin bar under the
  words, and buttons at its end (`suffix`, or `icon_action`: a round icon
  button with a tooltip). Running fills the bar with the accent, paused
  greys it, indeterminate sweeps a sliver along it, failed turns it red,
  and done drops the bar and ticks the detail in green.

Also showing progress:

- **`Spinner`** and **`ProgressBar`** (`progress`). A spinner stands still
  with animations off.
- **`Button::progress(Option<f32>)`**: the button's fill grows under its
  label as work goes, gliding to each new value. `None` sweeps a sliver
  across. The label is the app's ("Downloading 42%").
- **`LevelBar`**: a thin track of parts, each a `LevelSegment` with its
  share and a `LevelTone`, such as a drive's used space with a game's share
  beside it.

## Inputs

What's typed, chosen and set, in `skaera::widgets::input`. The `inputs`
example has each one and narrows to a phone's width.

### Text fields

`Entry`, `PasswordEntry`, `SearchEntry`, and the rows `EntryRow` and
`PasswordEntryRow`, each hold a `TextInput` the app keeps.

- A field is a filled pill, 36 points high (40 on a touchscreen), lit under
  the pointer, with its label above it in small semibold type.
- An error rings the pill in red with the message under it. A warning
  (Caps Lock is on) is a line in yellow.
- The entry names the field for screen readers and makes it a Tab stop.
- `disabled` fades it and takes it out of the Tab order. `passive` draws
  it at full strength but takes no input, for a field fading out.
- A password entry's eye shows the password (`TextInput::set_revealed`).
  It still can't be copied.

`TextInput` itself is one line of text, behaving as GTK's entries do:
moving and selecting by character and word, the clipboard and middle-click
paste, undo and redo, input methods, a password mode, and a caret that
blinks as the desktop sets it. It draws only its line; an entry frames it.
`TextInput::clear` empties it as an edit Ctrl+Z can undo.

`TextInput::lines(3..=8)` makes it several lines, as notes need: it wraps,
is three rows tall to begin with, grows with its text to eight and scrolls
after that. `Entry` and `EntryRow` take one as it is. Enter then starts a new
line, and Ctrl+Enter is what submits. Up and Down keep their column, Home and
End go by row, and with Ctrl to the ends of the text.

### Search

A `SearchBar` slides down under the header (56 points) holding a
`SearchEntry`: a search icon before the text and a Clear button after it
while it holds text. The app keeps whether it's open and wires three
helpers to its keys:

- `search::typed`: the text a key press starts a search with, when the
  keyboard isn't in a field. Typing over a view opens search.
- `search::find_closes`: Ctrl+F opens search, and closes it only from
  inside the field.
- `search::escape`: Escape empties the field, then says to close.

`SearchDelay` waits for a 150 ms pause in typing before a search runs, as
GTK's `search-delay` does. Emptying the field reports at once.

### Checks and radios

- **`CheckButton`**: a 20-point rounded square, or a circle as a radio
  (`CheckButton::radio`, with its place in its group from `group`).
  Unchecked, a plain fill with an edge. Checked, the accent with a white
  tick (a dash when mixed) or dot. A change fades in place.
- **`CheckRow`** and **`RadioRow`**: rows whose whole width toggles.
  `prefix`, `detail` (a line under the title) and `suffix` add to them;
  `inset` draws one as a pill outside a group's card.
- **`CheckButton::flat`**: a row whose check is a circle in a colour you
  give: filled with a tick while it's on, a ring while it's not. For what a
  sidebar shows or hides that has a colour of its own, such as calendars. Its
  label ends as far short as you say, for a button over the row's end.
- **`CheckButton::over_picture`**: a circle with a white ring and a soft
  shadow, readable on light and dark photos, for selection mode on a
  file's picture (`size`: 22 on a tile, 18 on a list row).

### Links

**`LinkButton`**: words in the accent, underlined under the pointer, with
an arrow when it leaves the app. It's the one widget that shows the hand
pointer. It opens through `App::open_url`, which goes to the desktop's
OpenURI portal; the toolkit never starts `xdg-open` or a browser itself.
`on_click` makes an in-app link instead.

### Numbers

An `Adjustment` (value, limits, step, page, decimal places) drives
`SpinButton`, `SpinRow` and `Scale`.

- A spin button is a pill with minus and plus either side of the number,
  faded at the limits. A number typed in it is set on Enter or when the
  keyboard leaves. A typed value that isn't a number turns red; leaving
  then puts the old value back.
- A `Scale` is a slider: a fat pill with no knob, the accent filling it as
  far as its value. A press sets it there and a drag carries on, with a
  bubble showing the value. `mark` puts ticks and words under it.

### Other inputs

- **`ExpanderRow`**: a row that opens to more rows, which slide open. With
  `switch`, the rows only apply while it's on.
- **`ColourRow`** (in `preferences`): a colour setting as a row of round
  swatches. The last swatch is "A colour of your own", which opens hue,
  saturation and lightness sliders under the row (`custom_open`,
  `on_custom`). `stacked` puts the swatches under the title, for a narrow
  card.
- **`SurfaceView`** (`surface_view`): a live frame from another process,
  such as a wallpaper engine or a video decoder, shared on the GPU and
  drawn without copying. `Fit::Fit` shows all of it, with bars where the
  shapes differ; `Fit::Fill` covers the view and crops.
- **Circular buttons** (`Button::circular`): a flat circle holding an
  icon, 34, 36 or 40 points across. Its label is its tooltip.

Choices fill in place: nothing slides between them. Fields, sliders and
rows take the width they're given, so they work at a phone's width.

## Lists and grids

What shows many things, in `skaera::widgets::collections`. The
`collections` example has 800 files as a grid, a list and a table, 300
covers in a page that scrolls as a whole, and drag and drop.

### ScrolledWindow and ScrollBar

- **`ScrolledWindow`**: content scrolling under an overlay `ScrollBar`,
  with a soft shadow along an edge content has scrolled past (`shadows`
  turns them off under a `ToolbarView`, which casts its own). It holds
  children, or a `ListView` or `GridView` that scrolls itself (`list`).
- Scrolling is the core's: a wheel notch glides in over a few frames, a
  touchpad moves at once, and lifting the fingers mid-swipe flings the
  content on (kinetic scrolling). A finger on a touchscreen does the same.
  A press or a touch stops a fling, and a touch that did taps nothing.
- `ScrollHandle::glide_by` and `glide_to` scroll smoothly from code;
  `collections::reveal` brings a stretch into view.
- Content with nothing the keyboard can move to (a page of text, a
  picture) can be given a focus handle (`keyboard(&focus)`). The area is
  then a Tab stop that the arrows, Page Up and Page Down, Space, Home and
  End scroll.
- **`ScrollBar`**: 4 points thin while its area scrolls, fading soon after.
  Under the pointer or dragged it widens to 8 points over a faint track,
  as GNOME's does. It takes no room, and doesn't show when everything
  fits. It can follow anything `Scrolled`, including something scrolled
  elsewhere that reports its position (Skiff's store web view).

### ListView, GridView and ColumnView

These are *windowed*: only the rows on screen are built, and pictures for
the rest aren't loaded.

- A view either scrolls itself (`Windowing::Own`, every row the same
  height, through a `UniformListScrollHandle` the app keeps), or sits in a
  page that scrolls as a whole (`Windowing::in_page`). In a page its rows
  are built in chunks near the screen by `LazyRows`, which also windows
  any long list in a page (Skiff's achievements, friends and chat).
- Each item is an `Item` the app draws, with a name for screen readers.
  It can be `selected` (filled grey, in place), `dimmed` (cut) or a
  `drop_target`.
- `Item::current` marks one item apart from the selection, such as the
  wallpaper in use, with a thin accent ring. Say what it means in words
  too, in the item's `description`.
- `fill(None)` is for items that draw their own look: a library cover
  lifts under the pointer (`collections::lift`) and carries no buttons.
- A `GridLayout` places a grid's items: `fixed`, `spread_gaps` (spare room
  shared between the gaps, as Skiff's library) or `spread_lanes` (shared
  between the columns, each item centred, as Aera's files). At a phone's
  width a grid can go down to one item across.
- `ColumnView` adds a header (`ColumnViewHeader`): column titles, the
  sorted one with an arrow. A press sorts by a column, and pressing the
  sorted one reverses it (`on_sort`; the app does the sorting). Columns are
  a set width or fill what's left. They don't resize; an app hides the
  ones a narrow window has no room for.
- A view in a page that reaches back into the app's own state while it's
  built (Aera's Recent) goes in an element of its own (`RenderOnce`), drawn
  after the app's view has finished.

### Selection

`collections::selection` turns presses, keys and rubber bands into a
`SelectionChange`, which the app applies to a `Selection` (keyed by the
app's own keys, so it survives sorting) or to its own set.

- `SelectionMode` is none (items only activate: Skiff's library), single,
  or multiple.
- In multiple mode, dragging on empty space draws a rubber band that
  selects what it touches, scrolling the view when held near an edge.
  Escape cancels it. `band_margin` lets a band start in the padding round
  the view.
- A plain press on an item already selected waits for the release, so a
  drag carries the whole selection.
- A double click activates, or a single one with `single_click_activate`.
  Enter activates.
- `TypeAhead` and `find_typed` go to an item by its first letters.
- `item_presses(false)` leaves presses to the app's items while the view
  keeps the keys and the band. `keys(false)` leaves the keys to the app.
  Either way the view holds the focus, so screen readers hear the item the
  keyboard is on.

### Drag and drop

`collections::dnd`, built on the core's `on_drag`, `drag_over`, `on_drop`
and `ExternalPaths`:

- `DragIcon` follows the pointer: the item as a card, up to two more
  peeking out behind it, a count on its corner, a green "+" while a drop
  would copy, and what the drop will do under it ("Move to Trips").
- `drop_highlight` rings what a drop would land in with the accent.
  `DropTarget` fades it in and out and bounces a target as it takes a drop.
- `DropZone` makes a whole view a target, with a dashed accent edge.
- `landing` and `gather` animate the dragged items flying into place.
- Spring-loaded folders (`collections::spring`): a drag resting on a
  folder opens it, as in GNOME Files. `spring_fill` draws the countdown;
  the app times it.

## Calendars

Dates and what happens on them, in `skaera::widgets::calendar`. The
`calendar` example is a whole calendar window of sample events: its
sidebar, month, week and agenda, and adding, changing and deleting.

- **`Calendar`**: a month of days to pick one from, and no other month's,
  with a dot under each that has something on it (`has_events`). `heading(false)` leaves out the
  month's name and arrows, where the page already has them.
  `year_arrows` steps the year too and `week_numbers` numbers the weeks,
  for one in a sidebar beside a `WeekView`, whose days
  `showing` puts a band behind.
  `one_week` leaves a strip of one week's days. In a `Pager` of them give
  `weekday_letters` once, above it, and leave them out of each week
  (`weekdays(false)`): only the numbers slide. `going` draws the fill and
  the band part of the way to other days, along with a swipe elsewhere.
- **`MonthView`**: whole weeks filling the page. Events across days are
  bars; a timed one is its title in its calendar's colour, and its time where a day is wide
  enough that the title doesn't pay for it. A full day says how many more
  it has. At a phone's width events are their titles alone: let a tap open
  the day (`open_days`). `scrolling` makes it one of a run of months with
  no end, gone through by a swipe or the wheel: each is a block with its
  name over its first day, and a flick stops at the start of one.
- **`WeekView`**: a column of hours for each day, an event as long as it
  lasts, events across whole days as bars over the columns, and a line
  across today in red at the time now. An event that starts during another
  is set in over it, clear of its title; ones starting together share the
  width.
  `days` shows fewer than seven. On a phone show two, under a
  `Calendar` of `one_week` to choose them from. With `scrolling` the days
  go on without end under a swipe, by the day where few are shown and
  otherwise by the week, while the hours stay where they are.
  `WeekView::scroll_to` starts the day at a sensible hour.

In all three red is today and nothing else, and a fill is the day chosen:
today chosen is a red fill. The accent is only the keyboard's ring.

`on_activate` says what was opened and where it's drawn (`CalendarOpened`),
so a `Popover` about it can open beside it. A week's `on_create` says which
empty half hour was clicked (`CalendarSlot`); draw the event being added
there with `adding`, in the colour of the calendar it's going in. Only the pointer can click an empty time; for the
keyboard, start one from Enter on a day (`on_activate`).

Times are written by twenty-four hours, or by twelve with
`clock(CalendarClock::Twelve)`; `CalendarClock::words` writes the app's own
beside them the same way.

The app keeps the events (`CalendarEvent`, in the time zone being shown,
repeats worked out) and a `CalendarCursor`: the day, and the event on it,
that the keyboard is on.

A title too long for its event fades out (`text_fade`) rather than ending in
"…", which in a narrow day costs a letter or two.

Each calendar has a `CalendarColour`: one of Skaera's accents (`Accent`),
which follows light and dark, or any other (`Custom`), drawn as it is, or
only as much lighter or darker as it takes to be seen against the page.
Give calendars the app makes an accent. A `ColourRow` with the accents
(`style::ACCENT_NAMES`) as swatches chooses one, and `CalendarColour::of`
reads the choice. Screen readers hear the calendar's name with each event;
say it in words too where an event is opened or listed, as colours can be
hard to tell apart.

## Dialogs

What asks, and what shows over the window, in `skaera::widgets::dialog`.
The `dialogs` example has a form, a destructive alert, a file conflict and
the shortcuts dialog, and narrows to a phone's width.

- **`Dialog`**: a card over the window, which is dimmed by a `Scrim`.
  Given a `title` it has a header bar of its own, as libadwaita's dialogs
  do: the title in the middle, and either a form's Cancel (`cancel`) at
  the start and its action (`action`) at the end, a close button
  (`close_button`), or what the app puts there (`header_start`,
  `header_end`). The action stays faded until `action_enabled`, with a
  spinner while `action_busy`. The header moves the window.
  `content_width` and `content_height` set its size (420 points wide by
  default), never more than the window has room for. Without a
  `content_height` it's as tall as its content, which scrolls under the
  header when that's taller than the window.
- **Bottom sheets**: at a phone's width (`Layout::Phone`) a dialog becomes
  a sheet across the window, rising from its foot with a handle on top.
  `sheet(bool)` overrides this.
- **`AlertDialog`**: asks a question. An optional icon, a heading and what
  it means, then the answers sharing the width along its foot (stacked on
  a phone). It can also compare two files side by side (`compare`, each a
  `ComparedFile`), offer a tick box (`choice`), or hold anything of the
  app's (`extra_child`). Each answer has a `ResponseAppearance`: default,
  suggested (the accent) or destructive (tinted red, never a solid red
  button). An alert with a destructive answer opens with the keyboard on
  the safe answer (`close_response`), so Enter can't do something that
  can't be undone.
- **`ShortcutsDialog`**: the app's keyboard shortcuts, from
  `ShortcutsSection`s of `ShortcutsItem`s the app fills from its own
  bindings. Keys show as `ShortcutLabel` key caps; a lower-case word
  ("Ctrl+click", "start typing") shows as words. A search field filters
  every section. Apps open it from their main menu and with Ctrl+?.
- **`PreferencesDialog`**: settings pages, listed down the side, or as
  tabs along the foot when it's a sheet. Each page is a `PreferencesPage`
  of `PreferencesGroup`s of rows.
- **`AboutDialog`**: the app's icon, name, version and tagline, over rows
  for What's new, System details (with Copy) and Credits.

Dialogs follow the same surface rule as menus: solid, and frosted only
when drawn with a palette from `Style::over_blur`. There's no per-dialog
switch. `dialog::content_palette` is the palette for what an app puts in
one.

**Window moves.** A drag that starts on a control in a header moves the
window, and nothing is clicked when the button is let go
(`Window::start_window_move` marks the press as used). Apps keep no drag
state of their own.

With reduced motion a dialog comes and goes at once.

## Motion

`skaera::widgets::motion` holds everything that moves.
[hig.md](hig.md#motion) lists the durations.

- **Eases** use one curve, `ease_out`, over shared durations (`QUICK`,
  `MOVE`, `PAGE`, `ENTER`, `EXIT` and others).
- **Springs** answer a press: `bounce` for a switch's knob (`SwitchSpring`),
  `snap` for a dialog, sheet or popover opening. `Glide` slides something
  large, such as a sidebar, and doesn't go past its place.
- `Fade`, `ColourFade` and `Track` carry a value, a colour or a presence
  from one state to another. `Presence` and `Phase` time something coming
  and going.
- `appear(id, key, child)` fades a child in, rising for a page or tab
  (`rise`), the first time it's drawn and whenever `key` changes.
  `changes_only` skips the first drawing, for a tab inside a page that
  comes in with the page.
- `arrive(id, ready, child)` fades in content that loads, over `LOAD`
  (240 ms), once `ready` turns true. Content ready from the start just
  shows.
- `reveal(id, shown, child)` eases a child in, rising from its foot, while
  `shown`, and out while not: a tile's name under the pointer. Draw it
  every frame. It moves in paint only, so the layout holds.
- `animate(cx)` says whether the desktop's animations are on. With them
  off, all motion happens at once.
- All motion reads time from `now` and asks for frames with `next_frame`,
  only while something moves. Anything an app animates itself should do
  the same.

## Keyboard and focus

### Tab, arrows and Escape

The core moves the focus; widgets add their own keys on top.

- **Tab and Shift+Tab** move between *focus sections*: parts of the window
  such as the sidebar, the header bar, the page and a bottom bar. A
  section is entered where the focus last was, or at its stop nearest the
  top left. Mark a section with `.focus_section()`; `ToolbarView` marks its
  bars and content for you.
- **The arrow keys** move to the nearest control in that direction on
  screen (`Window::focus_toward`). Up and Down keep to the column they
  started in and to the pane they're in, so they never jump from a page
  into the sidebar. Left and Right go anywhere. An arrow a widget doesn't
  use falls through to this, so the same moves will serve a controller's
  d-pad.
- Widgets with arrows of their own (toggle groups, view switchers, radio
  groups, the sidebar, preference tabs) move inside themselves, and past
  their first or last item the arrow goes on to whatever is beside them.
  Lists and grids move their cursor. Menus go round from the last item to
  the first.
- **Escape** goes back, closes what's open, or first empties a field or
  clears a list's selection.
- If the focused element goes away (a button that removed itself, a closed
  page's field), keys go to the nearest element still drawn round where it
  was, so window shortcuts keep working.

### The focus ring

Each window has one `focus::Ring`, drawn last, over everything. It's a
2-point accent line just outside its item, following the item's own
corners, and the item shows its hover state while the keyboard is on it. A
ring never slides: the new one fades in at its item while the old one
fades out.

Widgets take the ring from the app in one of three ways:

- round what `build` returns: `ring.control(element, id, radius, cx)`;
- through `build_with` (`ToggleGroup`, `ButtonRow`, `Sidebar`, the view
  switchers, `PathBar`) or a `wrap` (`PreferencesDialog::build_body_with`,
  `AboutDialog::build_body_with`);
- `focus_ring(&ring)`, for widgets that draw their own controls
  (`Dialog`, `AlertDialog`, `ShortcutsDialog`, `ToastOverlay`,
  `HeaderBar`, `PreferencesDialog`, `AboutDialog`, the split and
  navigation views).

A window whose controls are plain Tab stops can instead have the ring
follow whatever has the focus: `ring.follow_focus(true)`.

Draw the ring last with `ring.overlay(keyboard, animations)`. `keyboard`
says whether the keyboard is in use: the examples set it on a key press
and clear it on a pointer press. The core tracks the same thing as
`Window::focus_visible` (on with any key, off with a pointer press), and a
controller's input can turn it on with `Window::set_focus_visible`.
`focus::keyboard_on` tells a control whether the keyboard is on it, so it
can show its hover state. The `controls` example wires all of this up.

### The pointer

The pointer stays an arrow over buttons, rows, sliders and checks, as in
GNOME's apps. Only links (`LinkButton`) show the hand. Text fields show
the text beam, and the window's edge the resize arrows.

## The desktop's settings

`widgets::init` reads the desktop's settings before the first window, in
one call to the Settings portal that waits at most 250 ms (`Desktop::read`;
`Desktop::request` starts the read early on a thread of its own). After
that, `desktop::follow` keeps to them as they change.

- **Dark or light style**: per window, through `Style::follow_window`.
- **Accent colour** (`org.freedesktop.appearance accent-color`): mapped to
  the nearest of Skaera's nine muted accents ([hig.md](hig.md#the-accent)).
- **Reduced motion** (`org.gnome.desktop.interface enable-animations`
  off): every widget's motion happens at once, and spinners stand still.
- **Large Text** (`org.gnome.desktop.interface text-scaling-factor`): the
  widgets' text scales by it. Size text with `text::BODY.px()` and
  `.line_px()`, not the bare numbers, so it scales too.
- **High Contrast** (the portal's `contrast`, or GNOME's
  `org.gnome.desktop.a11y.interface high-contrast`): the palette becomes
  its high-contrast version (`Style::with_high_contrast`). Secondary text
  is nearly as strong as text (7:1 or more), lines are 3:1 or more, chosen
  fills are stronger, controls on a fill get an outline, and nothing is
  see-through.
- **Window buttons and double click**
  (`org.gnome.desktop.wm.preferences button-layout` and
  `action-double-click-titlebar`): which window buttons show, on which
  side, and what a double click on a header does.

`Application::inaccessible()` turns the accessibility tree off, for
testing without it.

## Screen readers and keys

What each widget gives screen readers, and the keys it takes. A *Tab stop*
is something the keyboard focus can rest on.

### Buttons and choices

| Widget | GNOME counterpart | Screen readers hear | Keys |
| --- | --- | --- | --- |
| `Button` | `GtkButton`, `GtkToggleButton` | A button named by its label (an icon button by its `label`). With `chosen`, a toggle button, pressed or not. With `popup`, that it opens a menu or dialog, and whether that's open. Busy while its spinner turns. With `progress`, how far its work has got (0 to 100). | A Tab stop unless disabled, `spoken_for` or `tab_stop(false)`. Enter and Space press it. |
| `Switch` | `GtkSwitch` | A switch named by its `label`, on or off. Without `on_toggle` it's drawn for a row that speaks for it. | A Tab stop with `on_toggle`. Enter and Space turn it over. |
| `ToggleGroup`, `Toggle` | `AdwToggleGroup` | A radio group named by its `label`, of radio buttons, each saying whether it's active and its place in the group. | Each toggle is a Tab stop. With `on_activate`, Left and Right move to the next toggle and make it active; past either end, and with Up and Down, the arrow goes on to what's beside the group. Home and End go to the first and last. Enter and Space activate the focused one. |
| `CheckButton` | `GtkCheckButton` | A check box (or radio button, with `radio`) named by its label: checked, unchecked or mixed; a radio with its place in its group. | A Tab stop (a disabled radio in a group stays one). Space and Enter toggle a check or choose a radio. On a radio, the arrows move along its group; past either end they go on to what's beside it. |
| `CheckRow`, `RadioRow` | `AdwActionRow` with a check before the title | A check box or radio button named by its title, its subtitle as its description. | The row is a Tab stop. Space and Enter toggle or choose it. On a radio row, the arrows move along its group, as on `CheckButton`. |
| `LinkButton` | `GtkLinkButton` | A link named by its words, its address as its value. | A Tab stop. Enter and Space open it. |
| `MenuButton` | `GtkMenuButton` | A button that opens a menu (or a dialog, for a popover), and whether it's open. | A Tab stop. Enter and Space open it, its first item (in a radio menu, the chosen one) taking the focus. Escape closes it and gives the focus back. |
| `SplitButton` | `AdwSplitButton` | Two buttons: the action, named by its label, and the arrow, named by `menu_label`, that opens a menu. | Each half is a Tab stop that Enter and Space press. |
| `window::round_button`, `window_button`, `close_button` | `GtkWindowControls` | A button named for what it does (Minimize, Maximize or Restore, Close). | A Tab stop. Enter and Space press it. |

### Text and numbers

| Widget | GNOME counterpart | Screen readers hear | Keys |
| --- | --- | --- | --- |
| `TextInput` | `GtkText` | A text field (a password field when `secret`) named by its `label`, or its placeholder. Its text, caret and selection, so a screen reader can follow the caret and read by character and word. Screen readers can set its text and move its caret. | GTK's entry keys: moving and selecting by character and word, Home and End, deleting by word, the clipboard, undo and redo. Enter and Escape are reported as events. With `lines`, Up and Down go by row, Enter starts a line and Ctrl+Enter is reported. |
| `Entry` | `GtkEntry` | A text field named by its `label` (or placeholder), its error as its description, invalid while it has one. | A Tab stop unless disabled, with `TextInput`'s keys. A press anywhere on the pill focuses it. |
| `PasswordEntry` | `GtkPasswordEntry` | A password field (dots, even while shown), "Caps Lock is on" as its description while it warns. The eye is a toggle button, "Show password". | As `Entry`. The eye isn't a Tab stop, as GTK's isn't. |
| `SearchEntry`, `SearchBar` | `GtkSearchEntry`, `GtkSearchBar` | A search field named by its placeholder, its status ("2 games") as its description, and a "Clear search" button while it holds text. | The field is a Tab stop. Ctrl+F, typing and Escape work as in [Search](#search). After emptying, Ctrl+Z brings the text back. |
| `SpinButton`, `SpinRow` | `GtkSpinButton`, `AdwSpinRow` | A spin button with its number, limits, step and page, and the number in words ("20 MB/s") as its value. Its minus and plus are buttons, "Decrease" and "Increase". | The pill is a Tab stop. Up and Down step, Page Up and Page Down jump a page, Home and End go to the limits. Typing digits enters a number; Enter, Tab or leaving sets it; Escape leaves it. The wheel steps it once it has the focus. |
| `Scale` | `GtkScale` | A slider with its number, limits, step and page, the number in words ("62%") as its value. | A Tab stop. Left and Down step down, Right and Up step up, Page Up and Page Down jump a page, Home and End go to the limits. |

### Rows and settings

| Widget | GNOME counterpart | Screen readers hear | Keys |
| --- | --- | --- | --- |
| `PreferencesGroup` | `AdwPreferencesGroup` | A list named by its heading, which is a level 2 heading too. | None of its own. |
| `PreferencesPage` | `AdwPreferencesPage` | Its groups. | Its groups'. |
| `ActionRow` | `AdwActionRow` | Named by its title, its subtitle as its description. With `on_click` a button, otherwise a list item. Selected when it is. | With `on_click`, a Tab stop that Enter and Space press. |
| `SwitchRow` | `AdwSwitchRow` | A switch named by its title, on or off. | A Tab stop with `on_toggle`. Enter and Space turn it over. |
| `ComboRow` | `AdwComboRow` | A combo box named by its title, its value what's chosen, and whether its menu is open. | A Tab stop with `on_open`. Enter and Space open the menu. |
| `EntryRow`, `PasswordEntryRow` | `AdwEntryRow`, `AdwPasswordEntryRow` | A group named by its title round its field, which is named so too, its error (or the Caps Lock warning) as its description. | The field is a Tab stop, with `TextInput`'s keys. |
| `ButtonRow` | An `AdwActionRow` with a button at its end | A list item named by its title. Its button says which row it's on. | The button's. |
| `ExpanderRow` | `AdwExpanderRow` | Its header is a button saying whether it's expanded; its switch is a switch. Its rows while open. | The header and the switch are Tab stops. Enter and Space open and close it, or turn the switch over. |
| `ColourRow` | None; GTK's `GtkColorDialogButton` opens a dialog instead | A radio group named by its title, of radio buttons named by each colour, the last "A colour of your own". The sliders, open, are sliders. | Each swatch is a Tab stop. Enter and Space choose it. |
| `ProgressRow` | An `AdwActionRow` with a `GtkProgressBar` | A list item (a button with `on_activate`) holding a progress indicator: how far (0 to 100), "Paused" or "Failed". | With `on_activate`, a Tab stop. Its icon actions are Tab stops with tooltips. |
| `Footnote` | None | Its link is the app's element. | The link's. |

### Window and navigation

| Widget | GNOME counterpart | Screen readers hear | Keys |
| --- | --- | --- | --- |
| `HeaderBar` | `AdwHeaderBar` | A title bar holding its content and the window buttons. | The window buttons are Tab stops. A drag anywhere on it moves the window, a double click does what GNOME is set to do, and a right click shows the window menu. |
| `ToolbarView` | `AdwToolbarView` | Its bars and content, top to bottom. | Its bars and content are each a focus section. |
| `NavigationView`, `NavigationPage` | `AdwNavigationView` | The page's title as a level 1 heading, and Back as a button. | Back is a Tab stop. Alt+Left, the mouse's back button and Escape go back (Escape with `pop_on_escape`, and not while a text field has the focus). Alt+Right and the forward button go forward where the app has `on_forward`. |
| `NavigationSplitView` | `AdwNavigationSplitView` | The sidebar's page, then the content's. Collapsed, the page shown, with a Back button. | Collapsed, as `NavigationView`: going back returns to the sidebar. |
| `OverlaySplitView` | `AdwOverlaySplitView` | As `NavigationSplitView`. | Collapsed, going back hides the sidebar. |
| `ViewSwitcher`, `ViewSwitcherBar`, `InlineViewSwitcher` | `AdwViewSwitcher` and its bar and inline forms | A tab list of tabs, each saying whether it's shown, its place, and its count as its description. | Each tab is a Tab stop. With `on_activate`, Left and Right move to the next tab and show it (skipping disabled ones); past either end they go on to what's beside the tabs. Home and End go to the first and last. Enter and Space show the focused tab. |
| `Sidebar` | `AdwSidebar` | A navigation landmark; a list per section, its heading a level 2 heading; each row a list item saying whether it's selected and its place. | Each row is a Tab stop that Enter and Space choose. Up and Down move between the rows of a section, Home and End to its first and last; past either end the arrow goes on. |
| `Pager` | `AdwCarousel` | Only the current page is heard. | None of its own: the page's buttons and keys. |
| `PathBar`, `PathSegment` | GNOME Files' path bar | A navigation landmark ("Location") of buttons, one per folder; the folder shown says it's current. | Each folder is a Tab stop. Ctrl+L (`path_bar::bind_keys`) asks for the location field. |
| `ActionBar` | `GtkActionBar` | A toolbar named by its `label`, holding its buttons. | Its buttons are Tab stops. |
| `Clamp` | `AdwClamp` | Only its content. | None. |

### Menus, popovers and dialogs

| Widget | GNOME counterpart | Screen readers hear | Keys |
| --- | --- | --- | --- |
| `PopoverMenu`, `Menu`, `MenuItem` | `GtkPopoverMenu`, `GMenu` | A menu of menu items: check and radio items as such, each with its place, its shortcut ("Ctrl+N"), its detail or subtitle as its description, and whether it opens a submenu. A submenu's Back row is named "Back". | Up and Down move, going round from end to end and skipping disabled items. Home and End, and typing an item's first letters, jump. Enter and Space choose. Right opens a submenu and Left goes back. Escape and Tab close it. |
| `Popover` | `GtkPopover` | A dialog named by its `label`, holding what the app puts in it. | It takes the focus as it opens. Tab goes round its controls and the arrows move between them. Escape closes it and gives the focus back. |
| `ContextMenuArea` | GTK's secondary-click and long-press gestures | Nothing of its own. | The Menu key or Shift+F10 asks for its menu, which opens with its first item focused. |
| `Tooltip` | `GtkTooltip` | A tooltip named by its words and shortcut ("Search, Ctrl+F"); its widget is described by it while it shows. | It shows when its widget takes the keyboard focus. Escape hides it, then goes on to do what Escape does there. |
| `ShortcutLabel` | `GtkShortcutLabel` | With an id, a label named by its keys ("Ctrl+Shift+N"). | None. |
| `Dialog` | `AdwDialog` | A modal dialog named by its `label` or `title`, with its `description`. | It takes the focus as it opens (`initial_focus` where the app says). Tab goes round its controls and the arrows move between them, never to the page behind. Escape, a press on the dimmed layer, Cancel and Close call `on_close`; in a field, Escape first lets go of a selection or empties a search. Enter calls `on_enter` (or the action, if that isn't set). |
| `AlertDialog` | `AdwAlertDialog` | An alert dialog named by its heading, its body as its description. Its tick box is a check box; its answers are buttons; two files compared are groups named by what each is. | As `Dialog`. Enter gives the `default_response`, but with a destructive answer the dialog opens on the safe one. Space ticks the box. |
| `ShortcutsDialog` | `AdwShortcutsDialog` | A modal dialog with a search field; each section a list with a level 2 heading; each row named by what it does, its keys as its description. | It opens on its search field; typing filters every section. Escape empties the search, then closes. |
| `PreferencesDialog`, `PageTab` | `AdwPreferencesDialog` | A modal dialog holding a tab list of its pages, each saying whether it's shown, and a Close button. | As `Dialog`. Each page in the list is a Tab stop. With `on_page`, Enter and Space show it, and the arrows (Up and Down the side list, Left and Right along the tabs), Home and End move to another page; past either end the arrow goes on. |
| `AboutDialog` | `AdwAboutDialog` | A modal dialog named "About {name}". Its rows, Back, Copy and Close are buttons. | As `Dialog`. Enter and Space open a row's page. Alt+Left or the mouse's back button goes back. |
| `Scrim` | Part of `AdwDialog` | Nothing: it only dims. | None. |

### Feedback

| Widget | GNOME counterpart | Screen readers hear | Keys |
| --- | --- | --- | --- |
| `Toast`, `ToastOverlay`, `Toasts` | `AdwToast`, `AdwToastOverlay` | Each toast as it comes, without it taking the focus: a status (an alert, said at once, for a failure) named by its title. | Its buttons and Dismiss are Tab stops. |
| `Banner` | `AdwBanner` | A status named by its title, told as it comes (at once for an error), without taking the focus. | Its button and Dismiss are Tab stops. |
| `StatusPage` | `AdwStatusPage` | A group named by its title, which is a level 1 heading. | None of its own. |
| `Spinner` | `AdwSpinner` | A busy indicator, "Loading" unless given a `label`. A `decorative` one isn't heard. | None. |
| `ProgressBar` | `GtkProgressBar` | With an id, a progress indicator named by its `label`, 0 to 100. | None. |
| `LevelBar`, `LevelSegment` | `GtkLevelBar` | A meter named by its `label`, how full in all as its value, each part in words as its description ("Used 62%, Celeste 8%"). | None. |
| `Avatar` | `AdwAvatar` | An image named by the person and their status ("juno, in game"). A `decorative` one isn't heard. | None. |
| `Badge`, `Tag` | libadwaita's `.pill` and `.tag` styles | With an id, a label named by its count or words (`label` to say it otherwise). | None. |
| `StatusIndicator` | None | A label named by its words ("Online"). The dot isn't heard. | None. |

### Lists, grids and pictures

| Widget | GNOME counterpart | Screen readers hear | Keys |
| --- | --- | --- | --- |
| `ScrolledWindow`, `ScrollBar` | `GtkScrolledWindow` | Only its content. | The keyboard scrolls it by moving through its content. With `keyboard(&focus)`, the area is a Tab stop that the arrows, Page Up and Page Down, Space, Home and End scroll. |
| `ListView` | `GtkListView` | A list (multiselectable in multiple mode) whose current item is the one the keyboard is on; each row a list item saying whether it's selected and its place. | A Tab stop with `focus`. Up and Down, Home and End, Page Up and Page Down move and select. Shift extends, Ctrl moves alone, Ctrl+Space toggles, Ctrl+A selects all, Escape selects none (or, with nothing selected, goes on), Enter activates. Typing a name's first letters goes to it. |
| `GridView` | `GtkGridView` | A grid with its row and column counts, each cell saying whether it's selected. | As `ListView`, with Left and Right moving by item and Up and Down by row. |
| `ColumnView`, `ColumnViewHeader` | `GtkColumnView` | A table with a header row of column headers (the sorted one saying which way). | The rows as `ListView`'s. Each sortable title is a Tab stop that Enter and Space sort by. |
| `DragIcon`, `DropZone`, `drop_highlight` | GTK's drag icon and drop highlight | Nothing: dragging is the pointer's. | None: the keyboard moves things with cut and paste. |
| `SurfaceView` | `GtkGraphicsOffload` holding a `GtkPicture` | A picture named by its label. | None. |
| `Calendar` | `GtkCalendar` | A grid named by its month, a row for each week, each day a cell saying its whole date, and whether it's today or has events. | A Tab stop with `focus`. The arrows move by day and week, Home and End to the week's ends, Page Up and Page Down by month (with Shift, by year). Enter and Space pick the day. |
| `MonthView` | None | A grid as `Calendar`'s, each day saying how many events it has, each event a button saying its title, times, calendar, place and whether it's tentative. | A Tab stop with `focus`. As `Calendar`, but Enter goes into a day's events: Up and Down go through them, Enter opens one and Escape comes back out. |
| `WeekView` | None | A group named by its dates, with a list for each day and one for all-day events; each event as `MonthView`'s, saying how many others it overlaps. | A Tab stop with `focus`. Up and Down go through a day from its heading, Left and Right to the event nearest the same time in the day beside it, Home and End to a day's first and last, Page Up and Page Down by week. Enter opens an event or a day. |

A list, grid or table without `on_select` lets the arrows and Space go on,
since nothing hears its selection.

The core gives widgets the relations these need: `aria_described_by` (a
tooltip describing its widget), `aria_active_descendant` (a list's current
item, while the list keeps the focus), `aria_multiselectable`, `aria_sort`
and `aria_hidden` ([architecture.md](architecture.md#accessibility)).

## Testing

- `VisualTestContext::a11y_tree()` gives a test window's whole tree as a
  screen reader sees it, and `a11y_focused()` the node with the focus.
- Each widget's tests check its nodes (role, name, value, states, place in
  its set) and its keyboard path.
- A focused control acts on Enter or Space as the key is let go. The
  widgets' own tests use `a11y_tests::press`, which sends both the press
  and the release.
- `window::record_actions` records window actions (move, minimize, close)
  that a test window can't perform.
