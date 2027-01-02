# Widgets

Every widget in Skaera: what it is for, its main options, its keys and what a
screen reader hears. For how to design with them, see the [design
guidelines](hig.md).

- [Getting started](#getting-started)
- [Window and navigation](#window-and-navigation)
- [Buttons and choices](#buttons-and-choices)
- [Text and numbers](#text-and-numbers)
- [Settings](#settings)
- [Menus and popovers](#menus-and-popovers)
- [Dialogs](#dialogs)
- [Lists and grids](#lists-and-grids)
- [Calendars](#calendars)
- [Feedback](#feedback)
- [Pictures](#pictures)
- [For games](#for-games)
- [The focus ring](#the-focus-ring)
- [Motion](#motion)
- [The desktop's settings](#the-desktops-settings)
- [Testing](#testing)

## Getting started

Apps reach the widgets as `skaera::widgets`. Set them up once, before the first
window opens:

```rust
fn main() {
    skaera::sandbox::dispatch();
    Application::new()
        .with_assets(skaera::widgets::icons::Assets)
        .run(|cx: &mut App| {
            skaera::widgets::init(cx, skaera::widgets::Desktop::read());
            // Open windows here.
        });
}
```

- `dispatch` must come first. Pictures are decoded in separate, locked-down
  copies of the program, which start here ([sandboxing](sandboxing.md)).
- `icons::Assets` provides the shared icons. An app with its own icons serves
  those itself and passes any other name on to `icons::Assets`.
- `init` loads the typeface and [the desktop's
  settings](#the-desktops-settings).
- Call `Style::follow_window` from `cx.observe_window_appearance` in each
  window, so that it follows the desktop's light or dark style.

### Building a widget

Start with `new`, chain options, and finish with `build`:

```rust
let style = cx.global::<Style>().clone();
Button::new("save")
    .primary()
    .label("Save")
    .on_click(|_, window, cx| { /* ... */ })
    .build(&style)
```

- `Style` is the palette: the colours for light or dark and for the accent. Some
  widgets' `build` also takes the window and context.
- Some widgets, such as `Dialog` and `NavigationView`, have no `build`. Add them
  as a child as they are. They use the window's palette, or the one given to
  `palette`.
- The first argument of `new` is usually an id. It must be unique in the window.
- Widgets keep no app state. Give them plain values, and change your own state
  in their callbacks.
- `touch(true)`, where a widget has it, makes it larger for a finger.
- `focus_ring(&ring)` draws [the focus ring](#the-focus-ring) round it.

### Keys and screen readers

Unless an entry says otherwise, a control can be reached from the keyboard, and
Enter and Space press it. Each entry lists only the keys it adds.

- Tab and Shift+Tab move between sections of the window, such as the sidebar and
  the page, with nothing to connect.
- `ToolbarView` marks its bars and content as sections. Mark others with
  `.focus_section()`.
- The arrow keys move to the nearest control that way, with nothing to connect.
  A widget with arrow keys of its own uses them first, and past its last item
  the focus moves on. Where only text is left that way, the page scrolls.
- A list or grid with one focus for all its items is left from the item the
  keyboard is on, and entered at the one level with where it came from. For items
  of your own, call `Window::note_focused_item` as you draw that item, and
  `Window::take_focus_arrival` to find where to go.
- Page Up, Page Down, Home and End move through the page and take the focus
  along.
- A dialog, popover or menu gives the focus back to what opened it. Don't focus
  anything yourself as one closes, unless it should go somewhere else. For
  something of your own, call `Window::return_focus_after` as you draw it.

Each entry also says what a screen reader hears. A widget's `label` is its name.

## Window and navigation

The `navigation` and `header_bar` examples show these.

### Fitting

A row of controls that drops the least important as it runs out of room. One that
goes shrinks as its room closes, and grows as it comes back.

```rust
Fitting::new("tools", 8.)
    .at_end()
    .item("search", 2, search_button)
    .item("sort", 1, sort_button)
```

- It takes the room its row has to spare, so give it one that grows.
- The number is how important it is: the lowest goes first.
- `.filling(100., title)` puts something between the controls that has the room they
  leave. They go for it to keep at least that much, and it widens as they do.

### HeaderBar

The bar across the top of a window or pane. Dragging it moves the window.

```rust
HeaderBar::new("header")
    .start(search_button)
    .title(page_title("title", "Library", &style))
    .end(menu_button)
```

- `back` puts a Back button first, and `trailing` keeps something beside the
  window buttons.
- `start_buttons` and `end_buttons` say which window buttons it shows. Beside a
  sidebar, each header shows one side.
- `on_close` replaces what Close does. `window::window_button` draws Close as
  a 24-point circle with a 16-point glyph. Minimize, Maximize and Restore
  keep 8-point corners. Each target measures 36 points, or 48 for touch.
- `navigation::page_title` and `back_button` make the standard title and Back.

Keys: none for the window buttons, which the pointer or the desktop's own keys
press.

Screen readers: a title bar, with its window buttons named.

### Window frame

`widgets::window` has the pieces of a window's frame, for an app that lays out
its own: `frame`, `surface`, `drag_area`, `window_button` and `close_button`.
The `header_bar` example shows `surface` and `frame`.

### ToolbarView

Bars along the top and foot, round the content. Use it for every page and pane.

```rust
ToolbarView::new("page")
    .top_bar(header)
    .content(content)
    .scroll(&self.scroll)
    .build(&style)
```

- `scroll` takes the content's scroll handle. A bar then casts a shadow while
  content is scrolled under it.
- `top_shadow` and `bottom_shadow` take an `EdgeShadow`, for content that
  scrolls in another way.
- `content_top` moves the top shadow below a fixed strip, such as a table's
  titles.
- `frosted` blurs the content under the top bars. Skaera's own apps don't use it.

Screen readers: its bars and content, from top to bottom.

### Split views

`NavigationSplitView` and `OverlaySplitView` put a sidebar beside a page. In a
narrow window they show one at a time.

```rust
NavigationSplitView::new("split")
    .sidebar(sidebar_page)
    .content(page)
    .collapsed(layout.collapsed())
    .show_content(self.show_content)
    .on_show_sidebar(show_sidebar)
```

- `NavigationSplitView` always shows its sidebar in a wide window. In a narrow
  one it starts there, and `show_content` opens the page.
- `OverlaySplitView` has a sidebar that hides (`show_sidebar`,
  `on_close_sidebar`). In a narrow window it starts on the page.
  `sidebar_position` puts the sidebar at the end.
- `divider` draws a line between the two, for where they share a colour.
- `swipe` lets a swipe go back in a narrow window.
- As `collapsed` changes, the page that stays grows and the other gives up its
  room. The app does nothing for it.

Keys: in a narrow window, going back works as in a `NavigationView`.

Screen readers: the sidebar's page, then the content's.

### Breakpoints

A widget can't measure its own width before it is drawn, so the app reads the
window's width and tells it how to lay out. These are in
`navigation::breakpoints`.

```rust
let width = breakpoints::available_width(window);
let layout = Layout::of(width);
```

| Call | Use it for |
| --- | --- |
| `Layout::of(width)` | `Phone` up to 450 points, `Narrow` below 600, then `Wide` |
| `layout.collapsed()` | A split view's `collapsed` |
| `switcher_at_foot(width)` | Whether to have a `ViewSwitcherBar`, below 550 points |

### NavigationView

A stack of pages, each a `NavigationPage`, that slide over one another.

```rust
NavigationView::new("pages")
    .page(NavigationPage::new("game", "Celeste").content(content))
    .depth(1)
    .on_pop(go_back)
```

- The app keeps the stack. It gives the view the top page and its `depth`.
- `leaving` is the page being left. Without it, the new page moves alone.
- `grows` has the page grow out of a picture on the one before, rather than slide. Put
  each picture, and all that is on it, in `PictureSpot::holds`, and give the view a
  `GrowEnd` for each while the pages move. Neither page draws its picture meanwhile.
  `GrowEnd::shared` what both have in the middle, or where `GrowEnd::shared_at` says,
  `GrowEnd::shade` the shade over it,
  and `GrowEnd::over` what is drawn over that, such as a name, or `GrowEnd::passing` if
  it looks otherwise on the other.
- `on_forward` goes forward, where the app can.
- `swipe` takes a `SwipeState` that the app keeps, and lets two fingers on a
  touchpad, or one on a touchscreen, go back and forward. Draw the page beneath
  with `under` while `SwipeState::uncovered` is above 0. Don't use it over
  something that scrolls sideways.
- To have the next page follow the fingers too, set `forward_follows` and draw
  that page with `over` while `SwipeState::covered` is above 0.
- A page with its own header (`header`) puts `navigation::back_button` in it.
  `no_header` leaves the header out, and `bottom_bar` adds a bar along the foot.
- `floating_bar` lays a narrow window's tabs over the page's foot, as a pill. The page runs
  on under it and fades away. A `ScrolledWindow` or `PreferencesPage` leaves
  room for it at its end. Put a `FloatingRoom` last in anything else that scrolls.
  `WeekView` and `MonthView` take it as `room_below`. Toasts come up over the bar.

Keys: Alt+Left, Escape and the mouse's back button go back. Alt+Right and the
forward button go forward. `pop_on_escape(false)` leaves Escape alone.

Screen readers: the page's title as a heading, and a Back button.

### View switchers

Tabs for the few views a page has. Each is a `ViewSwitcherItem` with an icon, a
label and an optional count (`badge`), a plain number beside the label.

| Widget | Where it goes |
| --- | --- |
| `ViewSwitcher` | In a header bar |
| `ViewSwitcherBar` | In a narrow window's `floating_bar` |
| `InlineViewSwitcher` | Inside a page |

The fill of the tab shown can be slid along the others and thrown, with a pointer or a
finger. `on_activate` hears only of the tab it's let go on. `ViewSwitcherBar::action` puts
something to do from any of the views, such as going to today, in a pill of its own beside
the tabs. In a header bar, dragging a
tab up or down moves the window.

Keys: Left and Right move along the tabs, Home and End to the first and last.
Enter or Space shows the one the keyboard is on. Escape puts back a fill being slid.

Screen readers: a list of tabs, each with its place, its count and whether it is
shown.

### TabBar

A strip of tabs that come and go, each a folder or document kept open.

```rust
TabBar::new("folder-tabs", &self.tab_bar, width)
    .tab(Tab::new("tab-1", "Documents").icon("folder"))
    .tab(Tab::new("tab-2", "Pictures").icon("folder"))
    .active(0)
    .on_activate(show_tab)
    .on_close(close_tab)
    .on_move(move_tab)
    .on_detach(|_, cx| window_options(cx), open_in_window)
    .on_new(new_tab)
    .on_list(list_tabs)
    .build(&style)
```

- The view keeps a `TabBarState`, and gives the strip its width.
- A tab's name stays its own as it moves.
- The tabs share the width down to `TabBar::least`. Past that their icons go, the strip
  scrolls, and a button counts them. `on_list` opens a menu of them all from it.
- `list_open` keeps that button lit while its menu is open.
- `on_adopt` takes a tab dragged from another strip. Anything else can take one with
  `on_drop::<DraggedTab>`.
- A dragged tab is on a spring, and can be thrown along the strip. Pulled off it, the
  others close up.
- `on_detach` lets a tab go outside the window, which makes it a window of its own. It
  takes that window's options, and what fills it: call `window.replace_root` with the
  tab's page, and close the tab in the first window. Skaera opens the window, has it
  follow the pointer where the desktop can (`xdg_toplevel_drag_v1`), and takes it away
  if the tab is brought back. Elsewhere it opens once the tab is let go.
- Build it always. It shows with more than one tab, and opens and closes by itself.
- `below` is the room under it, which comes and goes with it.

Keys: Left and Right move along the tabs, Home and End to the first and last. Enter or
Space shows the one the keyboard is on, and Delete closes it.

Screen readers: a list of tabs, each with its place and whether it is shown, and a
button that closes it.

### Sidebar

Places to go, in sections under headings.

```rust
Sidebar::new("places")
    .label("Places")
    .section(SidebarSection::titled("Library").item(
        SidebarItem::new("all", "All games")
            .icon("library")
            .selected(true)
            .on_activate(show_all),
    ))
    .build(&style)
```

- A row can have a note (`suffix`), a count (`count`) or something else at its
  end (`end`). `logo` draws a service's logo larger than an icon.
- `under` goes behind the icon and title: the fill that says a drag would be
  taken, for example.
- `dimmed` is for a place that isn't open, such as a drive that isn't mounted.
- `footer_section` keeps a section at the foot, and `footer` puts something
  above it.
- The app scrolls the sidebar.

Keys: Up and Down move between rows, Home and End to the first and last.

Screen readers: a list for each section, with each row's place and whether it is
selected.

### Pager

One page of a run, such as weeks or pictures, turned by a sideways swipe.

- Keep a `PagerState`, and make only the pages in `PagerState::in_sight`.
- `on_turn` says how many pages to go on by.
- The run has no end unless `PagerState::ends` says how many pages there are each way.
  Say so each time the pages are drawn. A swipe then stops at the first and the last,
  which give a little and spring back.
- Call `PagerState::slide` when a button or key changes the page, so that it
  moves as a swipe does. `slide_through` passes every page on the way, and
  `rest` doesn't slide.
- `PagerState::rows`, with `listen`, is for rows without an end, such as the
  weeks of a month. They scroll freely, and stay where they are left.
- `PagerState::offset` lets something elsewhere move along with the pages.

Keys: none of its own. Give the page previous and next buttons.

Screen readers: only the current page.

### PathBar

The folders on the way to the one shown, in one track. Each is a `PathSegment`.
The bar and its focus ring share the 12-point field radius with search.

- `on_activate` opens a folder. `on_edit` asks for a field to type a location
  in, which the app gives to `editing`.
- `drop_target` marks the folder a dragged item would go into.

Keys: Ctrl+L asks for the location field, once bound with `path_bar::bind_keys`.

Screen readers: a button for each folder. The one shown says it is current.

### ActionBar

A floating bar of buttons for the selected items, such as Copy, Cut and Trash.
The app places it near the window's foot, and shows and hides it. In a narrow window it
takes the tabs' place: use `pill`, in the page's `floating_bar`, with its buttons built in
`floating_palette`. Elsewhere build them in `style.raised()`, as it's solid, like a menu.

Screen readers: a toolbar with its buttons.

### ButtonPill

A floating group of icon buttons shares the bottom bar's pill shape and uses a solid fill.
Regular toolbar icons keep their 12-point highlights at every width. Build its buttons with `in_pill`, in
`floating_palette`. They spring under a press as the tabs do.

One by itself, such as the calendars at the other end of that header, is a
`Button::floating`, or a `MenuButton::floating` for a menu, built in the page's style. It
is the pill, so a press lights and shrinks all of it.

Screen readers: its buttons.

### Clamp

A centred column with a widest size, 600 points unless `maximum_size` says
otherwise. Give it the room it has with `within`, and its margins narrow
smoothly.

Screen readers: only its content.

## Buttons and choices

The `controls` and `inputs` examples show these.

### Button

Use `compact_label` to fit adjacent choices in a dense row. It reduces side
padding while retaining the standard height, corners and focus ring.

```rust
Button::new("search")
    .icon("system-search")
    .circular()
    .label("Search")
    .shortcut("ctrl-f")
    .on_click(open_search)
    .build(&style)
```

- Roles are `primary`, `destructive`, `flat`, `glass`, `white` and, by default, neutral.
  `glass` and `white` are only for buttons that lie on a picture, `white` for the main one. Sizes are
  `Large`, `Medium`, `Small` and `Icon`.
- For forms use `Dialog::cancel` and `Dialog::action`. When building a custom
  header, use `Button::form_cancel()` and `Button::form_action()` with your
  own labels. Both use a 34-point face, 12-point corners and 16-point side
  padding. Set `touch(true)` for a 44-point target. Cancel is flat and the
  primary action uses the accent. Pass `Button::radius()` to the focus ring.
  Alert answers at the foot of the dialog keep their large filled style.
- `circular` makes a square button for an icon alone. Its label is its tooltip,
  with its `shortcut` after it. `tooltip` gives the tooltip other words.
- Reserve `pill` for the main Play or Launch action. Secondary Play buttons keep default corners. Install, Update, Retry and Stop use
  default corners. A Play tab keeps its tab highlight.
- Use `style.translucent_highlights()` for flat buttons over a picture and
  `style.on_glass()` when building the rows of a glass popover.
- `chosen` keeps a flat button filled while it is on.
- `popup` says that it opens a menu or dialog, and whether that is open.
- `busy` shows a spinner. `progress` fills the button as work goes, and
  `progress(None)` shows work whose length isn't known.
- `chevron` adds an arrow, and `indicator` a coloured dot before the label.

Screen readers: a button. It says when it is pressed (with `chosen`), busy or
open, and how far its work has got.

### Switch

On or off. In settings, use a [`SwitchRow`](#switchrow).

```rust
Switch::new("sound", self.sound).label("Sound").on_toggle(set_sound).build(&style)
```

Its knob can be slid across as well as clicked, here and in a `SwitchRow`.

Screen readers: a switch, on or off.

### ToggleGroup

One of a few choices, side by side.

```rust
ToggleGroup::new("open-with")
    .label("Open items with")
    .toggle(Toggle::new("one", "Single click"))
    .toggle(Toggle::new("two", "Double click"))
    .active(self.choice)
    .on_activate(choose)
    .build(&style)
```

Its track is a shade of whatever it's on, so it shows on a card as well as on the
page. `round` gives it round ends, and `touch` makes it taller for a finger. The chosen
fill slides to the next one, and can be slid along the others and thrown, as a
[view switcher](#view-switchers)'s can. `on_activate` hears only of the one it's let go on.

Give each toggle the focus ring with `build_with` and `Ring::toggle`, which keeps it in
the track.

Keys: Left and Right move along it, and Home and End to the first and last. Enter or
Space chooses the one the focus is on.

Screen readers: a group of radio buttons, each with its place.

### CheckButton

A check box, or a radio button, with its label.

- `CheckButton::radio` makes a radio button. Give it its place with `group`.
- `CheckState::Mixed` shows that only some of a list is ticked.
- `detail` adds a line under the label.
- `flat` is a row with a round check in a colour you give, for something known
  by that colour, such as a calendar.
- `touch` makes the line it's on taller, so a finger can press it.
- `over_picture` is a round check that can be read over a photo. `size` sets how
  large it is.

Keys: on a radio button, the arrows move through its group.

Screen readers: a check box or radio button and its state.

### LinkButton

A link that opens a web page through the desktop.

- `on_click` handles the link in the app instead.
- `external(false)` removes the arrow that says it leaves the app.

Screen readers: a link, with its address.

### MenuButton

A button that opens a [menu](#menu-and-popovermenu) or a [`Popover`](#popover).

```rust
MenuButton::new("main-menu")
    .icon("open-menu")
    .label("Menu")
    .menu(menu)
    .build(&style, window, cx)
```

- With an `icon` it is an icon alone. With only a `label` it has an arrow.
- `picture` puts a small square picture before the label, such as an account's face.
- It keeps track of whether it is open. To do that in the app, use `open` and
  `on_toggle`.

Keys: Escape closes what it opened and returns to the button.

Screen readers: a button that opens a menu or dialog, and whether it is open.

### SplitButton

A main action with an arrow beside it that opens more choices. `primary(true)`
puts it in the accent, and `menu_label` names the arrow.

Screen readers: two buttons, the action and the arrow.

## Text and numbers

The `inputs` and `text_input` examples show these.

### TextInput

The text field itself, which the app keeps and the entries below frame.

```rust
let name = cx.new(|cx| TextInput::new("", "Name", cx));
```

- It reports `TextInputEvent::Changed`, `Submitted` (Enter) and `Cancelled`
  (Escape).
- `lines(3..=8)` makes it several lines: three rows to start with, growing to
  eight, then scrolling.
- `secret` makes it a password field, which can't be copied.
- `clear` empties it, and Ctrl+Z brings the text back.
- `pass_enter_and_escape` also lets a dialog round it hear Enter and Escape.

Keys: the usual ones for moving, selecting, copying, undo and redo. With several
lines, Enter starts a line and Ctrl+Enter submits.

Touch: hold a word or tap it twice to select it, or tap three times for the whole line,
then pull either end from anywhere near it. The caret is pulled the same way. The letters
at the edge grow while they're held, and Cut, Copy and Paste come up when the finger
lifts. Holding the caret offers Select all and Paste, and holding an empty field only
Paste. A password can only be pasted over.

Screen readers: a text field with its text, caret and selection.

### Entry and PasswordEntry

A `TextInput` in a frame, with its label above.

```rust
Entry::new("folder", self.folder.clone())
    .label("Install folder")
    .error(self.folder_error.clone())
    .build(&style, cx)
```

- `error` rings the field in red, with the message under it.
- `icon` goes before the text, and `suffix` after it.
- `disabled` fades it. `passive` takes no input but looks the same, for a field
  that is closing.
- `PasswordEntry` adds a button to show the password, and warns when Caps Lock
  is on.

Screen readers: a text or password field, with its error as its description.

### SearchBar and SearchEntry

A bar under the header, holding a search field. The page glides down to make room
for it, and the field drops into place without a bounce.

- `SearchEntry::status` adds a note at the end, such as "2 games".
- `SearchBar::end` puts something beside the field, such as a filter button.
- `SearchSlide` is the bar's motion. An app keeps its own only to hold the page
  still for a moment (`SearchSlide::hold`).
- `SearchDelay` waits for a short pause in typing before it runs a search.

The app connects the keys with three helpers in `input::search`:

| Helper | What it is for |
| --- | --- |
| `typed` | Typing over the page starts a search |
| `find_closes` | Ctrl+F opens the search, and closes it from inside the field |
| `escape` | Escape empties the field, then says to close the bar |

Keys: Escape empties the field, then closes the bar.

Screen readers: a search field and its status.

### SpinButton

A number with minus and plus on either side. An `Adjustment` holds its value,
limits, steps and decimal places.

```rust
SpinButton::new("limit", Adjustment::new(20., 0., 100.).step(5.))
    .label("Speed limit")
    .format(|value| format!("{value} MB/s").into())
    .on_change(set_limit)
    .build(&style, window, cx)
```

Keys: Up and Down change it by a step, Page Up and Page Down by a page, Home and
End go to the limits. Type a number and press Enter to set it, or Escape to
leave it. The wheel changes it only while it has the focus.

Screen readers: a spin button with its value, limits and step.

### Scale

A slider, on an `Adjustment` as well. `format` writes the value, and `mark` puts
a tick and a word under the track. It stretches when it's pulled past an end: leave
about 26 points beside it, or it draws over what's there for that moment.

Keys: Left and Right change it by a step, Page Up and Page Down by a page, Home
and End go to the limits. Up and Down go on to what's over and under it.

Screen readers: a slider with its value, limits and step.

## Settings

Rows and the pages that hold them. The `preferences` example shows most of them.

```rust
PreferencesGroup::new()
    .heading("Downloads")
    .row(SwitchRow::new("pause", "Pause while playing", self.pause)
        .subtitle("Downloads go on when the game closes")
        .on_toggle(set_pause)
        .build(&style))
    .build(&style)
```

Most rows take a `subtitle`. A screen reader hears a row by its title, with the
subtitle as its description.

### PreferencesGroup

A heading over a card of rows. `description` adds a line under the heading, and
`header_suffix` something at its end. Use `inset` with `ActionRow::inset` for
a group without lines.

The group uses `Style::card`. Custom rows use `preferences::row_fill` and
`Style::card_rule()` for separators. Row highlights sit 6 points inside the
card and use the card radius minus that inset, currently 14 points.

Screen readers: a list, named by its heading.

### PreferencesPage and Footnote

`PreferencesPage` is a centred, scrolling column of groups, at most 920 points
wide. Give it the page's width. `child` adds something other than a group.

`Footnote` is a line of small print, with an optional link, for the foot of a
page or group.

### ActionRow

Use `detail` for passive content such as progress below the title and subtitle.
Keep one activation target. Include meaningful progress in the accessible text.

A row with a title and something at its end.

- `prefix` goes before the title. `value` is muted text at the end, and `suffix`
  adds a button or icon there.
- `on_click` makes the whole row a button.
- `selected` marks the row that is open beside a list.
- `ticked` marks the one picked of a few, such as a sort order.
- `stacked` puts what is at the end on a line of its own under the title, for a
  narrow window.

Screen readers: a button with `on_click`, a radio button with `ticked`, otherwise a
list item.

### OrderedRows

Rows the user puts in order, such as what is used first. Each has a name of its own that
stays the same wherever it goes. Give the whole to a group as one `row`.

```rust
OrderedRows::new("packs")
    .row(name, title, ActionRow::new(title).prefix(row_grip(&style)).build(&style))
    .on_move(cx.listener(|app, &(from, to): &(usize, usize), _, cx| app.move_pack(from, to, cx)))
    .build(&style, window, cx)
```

- Escape puts a row that's held back where it was, without calling `on_move`.
- `on_move` is called once, when the row is let go. Change the app's own order in it at
  once, not when it has been saved.
- `row_grip` is what shows that a row can be dragged. The whole row drags, not only that.
- Without `on_move` they stay in order, and still make room for a row that is added or
  removed.

Keys: Alt+Up and Alt+Down move the focused row.

Screen readers: list items that say their place among the others and those two keys.

### SwitchRow

A row with a switch. A click anywhere on it flips the switch.

Screen readers: a switch, on or off.

### CheckRow and RadioRow

Rows with a check box or radio button. A click anywhere chooses the row.
`detail` adds something under the title. `subtitle_colour` is for a subtitle that warns.
`inset` is for a row outside a group.

Keys: on a radio row, the arrows move through its group.

Screen readers: a check box or radio button and its state.

### ComboRow

A row that shows the current choice and opens a menu of others. `on_open` gives
the place to open the app's own `PopoverMenu` from. Only the chooser responds
to pointer hover. Pressing the title or empty space in the row still presses
the chooser and opens its menu on release. The row remains the keyboard target.

Screen readers: a combo box, its value, and whether its menu is open.

### EntryRow and PasswordEntryRow

A text field across a row, with the same `error`, `disabled` and `touch` as an
[`Entry`](#entry-and-passwordentry).

Screen readers: a text or password field, named by the row's title.

### SpinRow

A row with a [`SpinButton`](#spinbutton). It has the same options, keys and
screen-reader words.

### ButtonRow

A row with one button. `role`, `size`, `busy` and `disabled` set the button.
Neutral buttons share the card-specific rest and hover colours of a
`ComboRow` chooser. Only the button itself accepts clicks in a `ButtonRow`.

Screen readers: a list item, and its button.

### ExpanderRow

A row that opens to show more rows. With `switch`, those rows apply only while
the switch is on.

Screen readers: a button that says whether it is open, and a switch if it has
one.

### ColourRow

Use `in_popover(true)` when the popover supplies outer padding. Swatches wrap
below the title. Leave space for the selection ring without negative margins.

A colour setting, with a round swatch for each colour. The last swatch is for a
colour of the user's own. `on_custom` and `custom_open` show its sliders, and
`stacked` puts the swatches under the title.

Screen readers: a group of radio buttons, each named by its colour.

### PreferencesDialog

On desktop, a `PreferencesDialog` centres its `PageTab`s in the title bar between
the title and the close button. On a phone, the tabs float in a pill at the foot
of the sheet. A `PreferencesPage` leaves room for it at its end.

- `shown` is the page shown, `content` is what is in it, and `on_page` changes
  it.
- `scroll` takes the page's scroll handle, for the shadow under the header.

Keys: the arrow keys move between pages, Home and End to the first and last,
and Enter or Space shows one. Escape closes it.

Screen readers: a dialog with a list of tabs.

## Menus and popovers

The `menus` example shows these. All of them open next to their button, stay
inside the window, and close with Escape or a press or scroll outside. That
press does nothing else. The focus then goes back to where it was.

### Menu and PopoverMenu

`Menu` and `MenuItem` describe a menu, and `PopoverMenu` draws it. A
[`MenuButton`](#menubutton) does this for you.

```rust
Menu::new()
    .item(MenuItem::new("new", "New window").shortcut("ctrl-n"))
    .section(Some("Sort by"), Menu::new()
        .item(MenuItem::radio("name", "Name", true))
        .item(MenuItem::radio("size", "Size", false)))
```

- An item is plain, a `check` or a `radio`. It can be `disabled`, `destructive`
  (red) or the `default` (bold).
- `detail` adds a few words beside the label, and `subtitle` a second line.
- `picture` puts a small square picture where the icon goes, such as an account's
  face. The tick or dot of a choice that's on takes its place, as it does an icon's.
- `shortcut` only shows the keys. The app's key bindings make them work.
- `submenu` opens another menu in the same place, with a Back row at its top.
- `on_activate` runs once the menu has closed.
- Draw a `PopoverMenu` in every frame, open or not, so that it can fade out.
  `anchor` opens it from a widget, `at` from a point.
- `open_popup` opens it as a window of its own, which can reach past the app's
  edge. Use it for context menus, and call it from the press or key that asked.
  If it returns an error, draw the menu in the window instead. `MenuPopup::find`
  gives the one that is open.

Keys: Up and Down move, Home and End jump, and typing goes to an item by its
first letters. Right opens a submenu and Left goes back. Tab closes the menu.

Screen readers: a menu of items, each with its place, state, shortcut and
subtitle.

### ContextMenuArea

Wraps something that has a context menu. `on_request` says where to open it.
A finger held on it opens it too. For an item, such as a file, wrap that in a `Lift`,
so that it rises as it is held.

Use the Menu key, Shift+F10 or Ctrl+M.

Screen readers: nothing of its own.

### Lift

`Lift` wraps an item that has a context menu, so that it answers a finger held on
it. The item presses in, then lifts off the page. Held on, the window dims behind it
until its menu closes. A tap, a scroll or a mouse does none of this.

An item with `on_drag` can be dragged once it has lifted, or after its menu has
come, which closes the menu.

```rust
Lift::new("photo", tile).radius(12.).open(menu_is_open)
```

- Open the menu from `Lift::anchor(cx)` when there is one, so that it is beside
  the item and not under the finger. Otherwise open it at the pointer.
- Any open menu will do for `open`, as only the held item is lifted.

### Popover

A card opened from a widget, for content of the app's own.

- `beside` opens it to one side of its anchor instead of below.
- `initial_focus` sets the first control. With an on-screen keyboard, a text
  field waits for a tap. For an explicit Search action, focus the field directly.
- `held(true)` keeps it open while a menu opened from it is open.
- Popovers and menus are solid by default. `glass(true)` opts in to blur. Draw what's in
  it with `Style::on_glass`. `PopoverMenu` has the same.
- It is 300 points wide unless `width` says otherwise.

Keys: Tab and the arrows stay inside the card.

Screen readers: a dialog, named by its `label`.

### ShortcutLabel

A keyboard shortcut drawn as keys, written "ctrl-n" or "Ctrl+N". `compact` is
the size menus use.

Keys: none.

Screen readers: its keys, if it is given an `id`.

### Tooltip

A few words under an icon-only button. [`Button`](#button) and `MenuButton` make
their own. For anything else, use `Tooltip::new("Search").attach(element)` on an
element with an id.

It shows after the pointer rests for half a second, never for the keyboard's focus.
A press hides it.

Keys: Escape hides it.

Screen readers: the description of its button.

## Dialogs

The `dialogs` and `about` examples show these. In a window up to 450 points wide
they become sheets, which rise from the foot and close with a swipe down. A sheet has no
close button. Use `window::close_button` in a custom dialog header for the same
circular Close control as `HeaderBar`.

Keys: Tab moves through a dialog's controls and stays inside it. Escape, Cancel,
Close and a press outside all call `on_close`. The close button is for the
pointer, so Tab doesn't stop on it.

### Dialog

```rust
Dialog::new("rename")
    .title("Rename file")
    .cancel("Cancel")
    .action("rename", "Rename", ResponseAppearance::Suggested)
    .action_enabled(name_is_free)
    .on_action(rename)
    .on_close(close)
    .child(Entry::new("name", self.name.clone()).build(&style, cx))
```

- A form has `cancel` and `action`. Other dialogs have `close_button(true)`.
  `header_start` and `header_end` add more to the header.
- `action_busy` shows a spinner while the action runs.
- `content_width` and `content_height` set its size. It is 420 points wide by
  default, and as tall as its content.
- `flush` lets content run to the dialog's edges.
- `initial_focus` sets the first control. With an on-screen keyboard, a text
  field waits for a tap. For an explicit Search action, focus the field directly.
- `phase` fades it out. Keep what it showed in a `motion::Presence`.
- `dialog::content_palette` is the palette for what you put in it.

Keys: Enter calls `on_enter`, or the action if that isn't set.

Screen readers: a dialog, named by its title.

### AlertDialog

A question, with its answers along the foot.

```rust
AlertDialog::new("confirm", "Uninstall Celeste?")
    .body("Its saves stay.")
    .response("cancel", "Cancel", ResponseAppearance::Default)
    .response("uninstall", "Uninstall", ResponseAppearance::Destructive)
    .on_response(answer)
    .on_close(close)
```

- `choice` adds a tick box, and `extra_child` anything else.
- `response_enabled` turns an answer off until it can be given.
- `compare` shows two files side by side, each a `ComparedFile`.
- If an answer is `Destructive`, the keyboard starts on the safe one
  (`close_response`).

Keys: Enter gives the `default_response`, and the arrows move between answers.

Screen readers: an alert, with its heading and body.

### ShortcutsDialog

The app's keyboard shortcuts, as `ShortcutsSection`s of `ShortcutsItem`s, with a
search field. `ShortcutsItem::or` adds a second way to do the same thing.

Keys: typing filters the list. Escape empties the search, then closes the
dialog.

Screen readers: a dialog with a list for each section.

### AboutDialog

The app's icon, name and version, with pages for What's new, System details and
Credits.

```rust
AboutDialog::new("about")
    .icon("app.svg")
    .name("Jellyfiche")
    .version(env!("CARGO_PKG_VERSION"))
    .tagline("A file manager")
    .release_notes(about::recent_changes(include_str!("../CHANGELOG.md"), 8, 1))
    .system_details(about::system_details("Jellyfiche 1.0", window, cx))
    .credits(credits)
    .on_close(close)
```

- `recent_changes` reads the changelog. Here it takes the first line under each
  of the newest 8 headings.
- `developer` and `legal` add who made the app and its licence to Credits.
- `report_problems_at` adds a Report a problem button.

Keys: Alt+Left, the mouse's back button and a swipe right go back.

Screen readers: a dialog named "About" and the app's name.

### Scrim

The dimmed layer behind a dialog. Dialogs draw their own, so it is only for a
surface you lay out yourself.

Screen readers: nothing.

## Lists and grids

The `collections` example shows these.

### ListView, GridView and ColumnView

A list, a grid and a table for any number of items. Only the rows on screen are
built.

```rust
ListView::new("files", &self.scroll, count, 44., item)
    .label("Files")
    .mode(SelectionMode::Multiple)
    .cursor(cursor)
    .has_selection(!self.selection.is_empty())
    .focus(&self.focus)
    .names(names)
    .on_select(on_select)
    .on_activate(open)
    .build(&style, window, cx)
```

The function `item` returns an `Item` for each index: what to draw, and its name
for screen readers.

- An item can be `selected`, `dimmed` or a `drop_target`. `current` marks the
  one in use, apart from the selection. Say what that means in its
  `description`.
- `mode` is `None`, `Single` or `Multiple`. With `Multiple`, dragging over empty
  space draws a box that selects what it touches.
- `on_select` gives a `SelectionChange`. Apply it to a `Selection`, or to a set
  of the app's own.
- A double click opens an item. `single_click_activate` makes it a single one.
- `fill(None)` is for items with a look of their own, such as a cover that
  sinks in under a press (`collections::press_in`).
- `item_presses(false)` leaves clicks to the app's items, and `keys(false)`
  leaves the keys to the app.
- To put a view in a page that scrolls as a whole, pass `Windowing::in_page` in
  place of its scroll handle.

A grid's `GridLayout` places its items:

| Layout | What it does |
| --- | --- |
| `fixed` | A set number of columns |
| `spread_gaps` | As many columns as fit, with spare room between the items |
| `spread_lanes` | As many columns as fit, with each item centred in its column |

As the number of columns changes, the items move to their new places. For cards
laid out another way, `motion::Places` does the same:

```rust
let places = Places::new("cards", columns, window, cx);
row.children(cards.map(|card| places.holds(card.id, card)))
```

For a list the app draws itself, `motion::Joins` keeps the rows that are on their
way in or out, and `motion::gap` draws one with its room opening or closing. Give
it the rows as they are now each frame, with `sync`.

A table has `Column`s, each a set `width` or filling what is left. Its rows are
made with `Item::row`. `on_sort` runs when a title is pressed, and the app does
the sorting. `sortable(false)` is for a column that can't be sorted by.
`ColumnViewHeader` is the row of titles alone. Columns can't be
resized.

Keys:

| Key | What it does |
| --- | --- |
| Arrows, Home, End, Page Up, Page Down | Move and select |
| Shift with those | Extend the selection |
| Ctrl with those | Move without selecting |
| Ctrl+Space | Select or deselect one item |
| Ctrl+A | Select everything |
| Escape | Clear the selection |
| Enter | Open |
| Letters | Go to an item by its name |

Screen readers: a list, grid or table, with each item's place and whether it is
selected. A sorted column says which way.

### PictureCard

A picture on a card, with its name and a line under it, such as a game or a world.
A press opens it.

For a screenshot gallery where each thumbnail opens the image itself, use
`GridView` items directly. Use a card when the artwork represents an item
with its own details. A grid of cards can still use `GridView` for layout.

```rust
PictureCard::new("open-pond", "Pond")
    .picture(img(picture).size_full(), 120.)
    .line("Played today")
    .end(play)
    .focus_ring(&self.ring)
    .on_click(open)
    .build(&style, cx)
```

- `picture` goes across the card, as tall as you say. `picture_beside` goes before the
  words, for a narrow window. The card rounds its corners.
- `picture_behind` goes over the whole card, behind the words, for something large that
  runs out of the card at its end. The button is under the words, which keep off as much
  of the end as you say. Where a page grows out of it, `grows_from` takes its light along.
- `end` holds one button, for what is most often done without opening it. Build it in
  `PictureCard::inside(&style)`, so that it goes lighter with the card.
  For repeated Play or Launch actions use `ButtonSize::Medium` and keep the
  button's own corners. Only the featured Play or Launch action uses `pill`.
  Check that activating the button never also opens the card.
- `fill` is a colour of its own, such as one from its picture. Its words are white or
  black, whichever is read best. Build its button in `PictureCard::inside_of(fill, &style)`,
  which is darker under white words and lighter under black ones. The card lights the
  same way, so what is over it should have no background of its own.
- `large` is for the one that matters most on a page, such as what was played last.
  `heading` makes its name a heading.
- Without `on_click` it is only looked at.
- It lights under the pointer, where it stays still, and sinks in under a press. In a
  `GridView`, use the grid's `fill(None)`.
- It is as wide as what it is in. Its picture has `PictureCard::PADDING` round it, unless
  it is behind the words.
- For words on a picture, put `picture_shade` over it. Round the picture and the shade
  each, and clip neither to those corners.

**Screen readers** hear a button with its name and `description`. The button on it is
heard apart.

### ScrolledWindow and ScrollBar

For embedded content that handles its own scroll offsets, use `skaera::ScrollGlide`
for wheel notches. Pass logical pixels to `input` and deliver the immediate part.
Advance with `step` while `is_moving`. Apply `finish` once when motion is disabled.
Cancel the glide on precise input or a change of surface.

An area that scrolls, with a thin bar that takes no room.

```rust
ScrolledWindow::new("area", &self.scroll, &self.bar)
    .child(content)
    .build(&style)
```

- `list` holds a `ListView` or `GridView` that scrolls itself.
- `shadows(false, false)` turns its edge shadows off, for use in a
  `ToolbarView`.
- `keyboard(&focus)` lets the keyboard scroll content that has no controls, such
  as a page of text.
- `ScrollHandle::glide_by` and `glide_to` scroll smoothly from code.
  `collections::reveal` brings something into view.
- `ScrollHandle::stretch` is how far past its end the content is bouncing.
- `ScrollBar::set_track_start(inset)` lines the top of the track up with the
  first item below a header. The bottom still clears corners and floating controls.
- A finger on the visible thumb can drag it immediately within 32 points of
  the edge. Holding near the thumb extends that reach to 44 points. Once
  caught, the thumb widens and follows the finger even away from the edge.
  Native scroll areas use the same edge pull, spring and release velocity
  as a swipe. A mouse drag stops where the button is released.
- What scrolls elsewhere (`Scrolled`) can give `halt`, so a finger on its bar stops it.

Keys: with `keyboard`, the arrows, Page Up, Page Down, Space, Home and End
scroll.

Screen readers: only its content.

### LazyRows

Builds only the visible rows of a long list inside a page that scrolls as a
whole. The rows may differ in height. A `LazyLayout` gives a guess at their
height, and whether the list opens at its start or its end.

Keys and screen readers: those of its rows.

### Drag and drop

Elements take part with `on_drag`, `drag_over` and `on_drop`. Files from other
apps arrive as `ExternalPaths`. These draw what a drag looks like:

| Piece | What it draws |
| --- | --- |
| `DragIcon` | The items under the pointer, how many there are, and what a drop will do |
| `drop_highlight` | An accent ring round what a drop would go into |
| `drop_glow` | The same ring, fading in while something it takes is over it |
| `DropTarget` | The timing of that ring, and a bounce when the drop lands |
| `DropZone` | A dashed edge round a whole view |
| `spring_fill` | The countdown before a folder opens under a resting drag |

Keys: none. Give the keyboard another way, such as cut and paste.

Screen readers: nothing.

## Calendars

The `calendar` example is a whole calendar window.

The app keeps the events and the day the keyboard is on, and gives them to the
widget each time it is drawn. In `MonthView` and `WeekView`, a `CalendarCursor`
holds that day and the event chosen on it.

- A `CalendarEvent` has a title, a time (`EventTime`), a `calendar` name and
  colour, and perhaps a `place`. `tentative` gives it a dashed outline.
- Give times in the time zone being shown, with repeating events already worked
  out.
- A `CalendarColour` is one of Skaera's accents or any other colour. A
  [`ColourRow`](#colourrow) can choose one, and `CalendarColour::of` reads the
  choice.
- `week_starts` is the day weeks start on, Monday unless said.
- `CalendarClock` writes times in 24 or 12 hours, and `clock` gives it to a view. Its `words` writes them the
  same way elsewhere in the app.
- `on_activate` gives a `CalendarOpened`, which says what was opened and where
  it is drawn, so that a `Popover` can open beside it.
- `CalendarOpened::clicked` tells the pointer from a key or a screen reader, for
  an app that does something else on a click.

### Calendar

A month of days to choose one from.

- `has_events` puts a dot under a day.
- `heading(false)` leaves out the month's name and arrows. `year_arrows` adds
  arrows for the year, and `week_numbers` a number for each week.
- `showing` puts a band behind the days that a `WeekView` beside it shows.
- `wheels` makes the month's name a button that turns the days into wheels for the month
  and the year, and back. Use it wherever the day may be years off, such as a birthday.
- A swipe turns the month, unless it's a strip of one week.
- `one_week` shows one week as a strip. In a `Pager` of weeks, put
  `weekday_letters` once above it and use `weekdays(false)` on each. `going`
  moves the fill along with a swipe elsewhere.

Keys: the arrows move by day and week, Home and End to the ends of the week,
Page Up and Page Down by month, or by year with Shift.

Screen readers: a grid named by its month. Each day says its date, and whether
it is today or has events.

### TimeWheel

A time, turned to on wheels for the hour, the minute and, on a twelve-hour clock, am or pm.
Use it where `Window::types_on_screen` is true. With a keyboard, a field to type the time in
is quicker.

```rust
TimeWheel::new("starts", self.time, &self.wheels)
    .every(5)
    .on_change(cx.listener(|this, &time, _, cx| {
        this.time = time;
        cx.notify();
    }))
```

- Keep a `TimeWheelState` in the app, and call `rest` on it when the wheels are opened for
  another time.
- `every` sets the minutes between rows. A time between two keeps a row of its own until
  it's turned from.

Keys: Up and Down turn a wheel, and Tab goes to the next.

Screen readers: a spin button for each wheel.

### MonthView

A month of events, a week to a row. A full day says how many more it has, and in a
window too low for any, a day with events has a dot.

- `open_days` makes a click open the day, for a narrow window.
- `weekdays(false)` leaves out the weekdays, where `Calendar::weekday_letters` are over
  this view and another, and stay still between them.
- `scrolling` makes the months go on without end.
  On a phone six weeks fit, each with room for three events. Go to a day with
  `MonthView::first_with`, for its week to be in sight.
- `MonthView::range` gives the first and last days to load events for.

Keys: as `Calendar`. Enter goes into a day's events, where Up and Down move,
Enter opens one and Escape comes back out.

Screen readers: a grid as `Calendar`'s. Each day says how many events it has,
and each event its title, time, calendar and place.

### WeekView

Up to seven days side by side, with events placed by the hour and a red line at
the time now.

- `days` sets how many to show.
- `scrolling` makes the days go on without end.
- `WeekView::scroll_to` opens the day at a sensible hour.
- `on_create` says which empty half hour was clicked, as a `CalendarSlot`. Draw
  the new event there with `adding`. The keyboard can't click an empty time, so
  give it a button or Enter on a day.

Keys: Up and Down move through a day's events, Left and Right to the next day,
Home and End to a day's first and last, Page Up and Page Down by week. Enter
opens an event or a day.

Screen readers: a list for each day. Each event also says how many others it
overlaps.

## Feedback

The `feedback` example shows most of these, `dialogs` shows toasts, and
`controls` the spinner and progress bar. Unless an entry says otherwise, they
take no keyboard focus.

### Toast

A short message at the window's foot. Keep a `Toasts` in the app, and draw a
`ToastOverlay` last in the window, over any dialog.

```rust
let toasts = cx.new(|_| Toasts::new(Duration::from_secs(6)));
toasts.update(cx, |toasts, cx| {
    toasts.push(Toast::new("Moved 3 items to Trash").action("undo", "Undo"), cx)
});
```

- `failed` marks a failure, which stays until it is closed. `succeeded` adds a
  tick.
- `detail`, `icon`, `picture` and `progress` add more to it.
- `drain` shows the time it has left, in a ring round its close button. `timeout` gives
  it a time of its own. The circular hover and press fills follow that ring.
- `ToastOverlay::on_action` runs when a button is pressed.
- `push` shows a toast in place of the one showing. `queue` waits if that one has a
  button that goes with it, so that a message nobody asked for doesn't take Undo away.
- `ToastOverlay::live` shows work under way, drawn from the app's own state.
- A new toast replaces the one showing. The time stops while the pointer is on
  it.

Keys: its buttons can be reached. Escape closes the toast showing, before it does
anything to the page. A menu or dialog the focus is in closes first.

Touch: a swipe down closes it, as it does a sheet. One without a close button stays.

Screen readers: the message as it appears, at once for a failure.

### Banner

News about a page that stays until it is dealt with, under the header.

```rust
Banner::new("offline", "Steam is offline")
    .kind(BannerKind::Warning)
    .revealed(self.offline)
    .button("Retry", retry)
    .on_dismiss(dismiss)
```

- Kinds are `Info`, `Warning` and `Error`.
- Draw it in every frame, so that `revealed` can open and close it smoothly.
- `narrow` puts its buttons under the words, and `touch` makes them larger.

Keys: its buttons can be reached.

Screen readers: the news as it appears, at once for an error.

### StatusPage

Fills an empty view with an icon, a title and a `description` of what to do
next. Add buttons with `child`. `compact` is for part of a page, and `narrow`
for a phone's width.

Screen readers: a group, with its title as a heading.

### ItemStatus

Gives the full name of the selected or focused item, in a pill at the foot of a
page of many things. Draw it in every frame, last in the page.

- `about` is the name, and `detail` a fact such as a size.
- `detail_coming` says the fact is still being found. The pill waits for it
  rather than change size twice.
- `clear_of` is where the item is, so the pill never covers it.
- `away` takes it away at once, for when a dialog opens over the page.

It grows out of the page's corner, and glides to the length of each new name.

Screen readers: nothing, as the item says the same.

### Spinner

Work whose length isn't known. `decorative` is for one inside a control that
already says it is busy.

Screen readers: busy, called "Loading" or its `label`.

### ProgressBar

A thin bar for how far work has got. `glide` moves smoothly to each new value.

Screen readers: a progress indicator from 0 to 100, if it is given an `id`.

### ProgressRow

A row for work under way, such as a download: a title, a `detail`, a bar and
buttons.

- `state` is `Running`, `Paused`, `Indeterminate`, `Failed`, `Done` or
  `Waiting`.
- `icon_action` adds an icon button, `prefix` a picture, and `suffix` anything
  else.
- `on_activate` makes the row a button.
- `narrow` puts the detail under the title.

Keys: its buttons can be reached.

Screen readers: a list item, or a button with `on_activate`, and how far the
work has got.

### LevelBar

How full something is, in parts. Each `LevelSegment` has a share and a
`LevelTone`, such as a drive's used space and a new game's.

Screen readers: a meter, with each part in words, such as "Used 62%, Celeste
8%".

### StatusIndicator

A coloured dot before words, such as "Online". `presence` or `colour` sets the
dot. `status_dot` is the dot alone.

Screen readers: its words. `announced` has them said as they change, for how an
account syncs, say.

### Avatar

A person's picture in a circle, or their initials until it loads.

- `presence` adds a dot for online, away, busy or in a game, and dims someone
  offline.
- `colour_key` keeps the colour behind the initials the same when a name
  changes.
- `decorative` is for a row that already names the person.

Screen readers: the person's name and presence.

### Badge and Tag

A `Badge` is a count in a grey pill, up to "99+". Use `on_fill` on a chosen
item.

A `Tag` is a word or two in a tinted pill. `TagTone` is neutral, accent,
success, warning or error. `Tag::sale` is for a discount and `Tag::file_type`
for a file's type. `over_picture` can be read over a photo.

Screen readers: the count or words, if given an `id`. `label` says it another
way.

## Pictures

### Media viewers

See the [design guidelines](hig.md#media-viewers) for the gestures and controls.

Keep a `filmstrip::Filmstrip` for the lifetime of the viewer. Pass the selected
index, count and a function that builds each visible `filmstrip::Tile` with a
thumbnail, accessible name and optional duration. The app owns the ordered
files. Reset the strip when the order changes and omit it for a single image.
The desktop rail is solid. The selected tile stays centred. Its 9-point corners sit inside a 12-point highlight. Use `preview` to show a cached still under
the finger and during momentum without committing the selection or starting a video. Only the
final choice opens a file. Use `busy` and `contains` to keep page gestures off the strip.

Use `PictureView::zoom_in` and `zoom_out` for directional commands. They double
or halve the target between fit and 6×. Use `fit` to reset magnification while
keeping controls hidden or visible. Reserve `toggle` for a two-state gesture.

`PictureView::immersive_surface` distinguishes a tap from a second tap, a
swipe or a zoom. Hide the header and strip when `immersive` is true. Use
`change` when navigating and `reset` after dismissal has finished.

For a gallery, keep the opening and closing picture on the page spring with
`Presence::sync_page` and `Dialog::media_viewer`. Give `PictureView::frame`
the thumbnail bounds in window coordinates, original dimensions and space
for both bars. Draw the image at the returned bounds with its corner radius
and fade the controls together. Use the cached preview while decoding at a
stable target size, independent of the moving frame.

For video or audio, `scrub::Scrub` takes the duration and frame interval
in seconds. Measure the track in points, call `press` and `drag` with the
distance along and above it, and use `run` while the pointer pushes past
an edge. Call `release` to commit or `cancel` to restore the old time.
`scrub::paint` draws the track from the player's clock. Keep playback
and seeking separate from file selection.

### img

Draws a picture from a file or from the app's assets. It decodes the picture at
the size shown, away from the main thread, and files in a sandbox. HDR pictures
show in HDR on an HDR display. See [images](images.md) and [HDR](hdr.md).

`img` is part of Skaera's core, so its path is `skaera::img`.

### SurfaceView

Live frames from another program, such as a video decoder, drawn without copying
them.

- `frame` is the newest frame.
- `opaque` is for frames with no alpha, such as a game's.
- `Fit::Fit` shows all of it, and `Fit::Fill` covers the view and crops.
- `rounded` sets its corners, and `backdrop` the colour round it.

A video decoder's own frames (NV12, or P010 with ten bits) are drawn with
`Shapes::paint_video` inside `Window::paint_live` instead, HDR ones in HDR. The app
says when there is another (`Window::live_on`), and only the video is drawn again.

Keys: none.

Screen readers: a picture, named by its label.

### icon

`icon("open-menu", 16.)` draws an icon by name in the colour of the text round
it. The names are the files in `crates/skaera-widgets/assets/icons`.

Screen readers: nothing, so the control it is in needs a label.

## For games

A window that shows a game asks for these. The `game` example shows them.

| Call | What it does |
| --- | --- |
| `Window::lock_pointer` | Holds the pointer in place, hidden, and says how far it moves (`PointerLockEvent`) |
| `Window::unlock_pointer` | Lets it go, and says where in the window it comes back |
| `Window::keep_screen_on` | Keeps the screen from dimming, blanking and locking while the window shows |
| `App::prompt_for_paths_of` | Asks for files of the types you give, each a `FileType` |

- `Moved` gives each move at the desktop's pointer speed (`by`), and before it
  (`raw`).
- The desktop lets the pointer go when another window takes the keyboard, and says so
  with `Unlocked`. Call `lock_pointer` again to hold it again.
- `lock_pointer` and `keep_screen_on` return false where the desktop can't do it.
- The game's own frames go in a [`SurfaceView`](#surfaceview).

## The focus ring

Each window keeps one `focus::Ring`, which shows where the keyboard is.

1. Call `ring.begin()` at the start of `render`.
2. Give the ring to each control, in one of the ways below. Pass the same
   ring to `Dialog::focus_ring` and set `Dialog::phase` for an animated
   dialog. Its initial field receives keys as it opens. The dialog places
   `ring.local_overlay()` inside the card so the ring follows its motion.
   Custom moving surfaces can do the same after `ring.raise()`.
3. Add `ring.overlay(keyboard, cx.animations_enabled())` as the window's last
   child. For `keyboard`, pass `window.focus_visible()`, which is true while the
   keyboard is in use, and turns false after 3 seconds with no key pressed.

| Way | For |
| --- | --- |
| `.focus_ring(&ring)` | Widgets that have this option |
| `ring.control(element, id, radius, cx)` | A button that `build` returned |
| `ring.card_row(row, id, cx)` | A row on a card, such as a `SwitchRow` or `ComboRow` |
| `build_with` | Widgets with several parts, such as `ToggleGroup` and `Sidebar` |
| `ring.follow_focus(true)` | A window whose controls don't take the ring themselves |

A controller can turn the ring on with `Window::set_focus_visible`, and move the
focus with `Window::focus_toward`.

## Motion

Widgets animate themselves. For an app's own content, use `widgets::motion`. The
[design guidelines](hig.md#motion) list the timings.

| Call | What it does |
| --- | --- |
| `appear(id, key, child)` | Fades something in at first and whenever `key` changes. `rise` lifts it too |
| `crossfade(id, key, backing, child)` | Fades what a tab shows in over what was there. The header stays. `near` says how much closer a look the new one is, and it grows or settles in to match. `along` says where its tab is among the others, and it comes in from that side |
| `in_turn(child)` | Brings visible rows in from the side in sequence with `along`. Settings rows already do this within each group |
| `turn_tile(index, columns, child)` | Gives a custom grid tile and its caption one place in the sequence. Pass the zero-based index and column count |
| `turn_grid_heading(child)` | Moves a grid heading with the first visible tile below it |
| `arrive(id, ready, child)` | Fades in content once it has loaded |
| `reveal(id, shown, child)` | Eases something in and out, such as a name under the pointer |
| `Presence`, `Phase` | Keep a closed dialog until it has faded out |
| `Fade`, `ColourFade` | Ease a number or a colour |
| `Spring` | The three springs: `settle`, `lively` and `bouncy`, each at any speed. See [Motion](hig.md#motion) |
| `Glide` | Slides something large, or anything on a `Spring` (`Glide::on`) |
| `OpeningRows` | A column whose rows open as they come and close as they go, rather than jumping |
| `SwitchSpring` | Moves something small between two places |

For anything else, check `motion::animate(cx)`, read the time from
`motion::now`, and call `motion::next_frame` only while something is moving. That
draws the whole window again, so where only a colour or a size changes, paint it with
`motion::paint_moving` instead.

## The desktop's settings

`init` applies these, and the widgets follow them as they change.

| Setting | What it changes |
| --- | --- |
| Light or dark style | The palette, in windows that call `Style::follow_window` |
| Accent colour | The [accent](hig.md#the-accent), in the same hue |
| Animations off | Everything moves at once, and spinners stand still |
| Large text | Text sized with `text::BODY.px()` and `.line_px()` |
| High contrast | A palette with stronger text, lines and outlines |
| Window buttons | Which ones show, and on which side |
| Double click on a header | What it does |

- `Desktop::read` waits at most a quarter of a second for the desktop.
  `Desktop::request` starts reading earlier, in the background.
- An app that changes the palette installs it with `style.install(cx)`, so that
  `Style::current()` finds it where there is no context.

## Testing

Turn on the `test-support` feature for test windows.

See [Testing interactions](architecture.md#testing-interactions) for stepping
through gestures and animations.

- `VisualTestContext::a11y_tree()` gives everything a screen reader would hear,
  and `a11y_focused()` the control with the focus.
- A focused control acts when Enter or Space is released, so a test must send
  the release as well as the press.
- `window::record_actions` records moving, minimising and closing, which a test
  window can't do.
- `Application::inaccessible()` turns screen-reader support off, to test without
  it.

## Sharing interaction behaviour

- Use `Button::build_with_ring` when the focus stop has the same identity as
  the button. The focus contour follows size, role and explicit corners.
  Compact filled buttons use 10 points and large ones use 12. Use
  `Button::outlined` for optional actions. Its rim moves with the press.
- Use `Style::on_card_button` for a neutral suffix on a group. Apply
  `Style::with_resolved_accent` only for colours already adjusted for the surface.
- Use `input::label_above` and `inline_error` for form-level text. Give each
  live message a stable, unique ID. Use `Entry::error` for one field.
- Prefer `MenuButton`. Custom triggers can attach `menu::measured_anchor`
  or record bounds with `menu::measure_bounds` during prepaint.
- Use `ScrolledWindow::max_height` for bounded content. A parent may call
  `ScrolledWindow::forward_wheel` over its margins. `GridLayout::reveal`
  keeps a focused row in sight on a scrolling page.
- `PictureCard::background` places artwork beneath interaction feedback.
  `fitting::Tuck` measures a moving neighbour and its gap.
  `motion::Layer::carried` moves painted content with a live transform.
- Use `CalendarClock::hour` and `WeekView::MIN_EVENT_MINUTES` in event previews.
