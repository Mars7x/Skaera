# Human Interface Guidelines

How to design an app built on Skaera. These are the rules Aera (a file
browser), Skiff (a game launcher) and Luma (a wallpaper library) are built
to, taken from their design pages and the widget set they share, so a new
app fits beside them.

Skaera's widgets ([widgets.md](widgets.md)) draw in Skaera's own look on every
desktop. The design takes inspiration from GNOME and iOS; for a Skaera app,
this page is the one to follow.

Every value given here is checked against the code, and each section says
where it lives. Paths are in this repository unless they name an app. If
the code and this page disagree, the code is right and this page is out of
date: fix it.

## Principles

- **The cleanest design, and the most maintainable one.** Faced with two
  ways to do something, choose the simpler. Fix a look once, in the
  toolkit, rather than adding a flag to one app. One toolkit rule beats an
  app's special case.
- **One way to show each thing.** Hover, selection, focus, a header's edge,
  a floating surface: each looks and moves the same wherever it appears,
  in every app.
- **Every control is a Skaera widget.** Views compose widgets and draw no
  controls of their own (see [Built from widgets](#built-from-widgets)).
  A fix to a widget then reaches every app at once, keyboard and screen
  readers included.
- **Neutral, with one accent.** Surfaces, hover and selection are neutral
  greys. The accent is kept for the one main action, a switch that's on,
  progress, the focus ring, the text caret and selected text.
- **Quiet chrome.** No frames round things that don't need them, no ruled
  lines where space or a fill already separates, no dot separators in text.
- **Crisp on the pixel grid.** Boxes, their shadows, outlines, text and
  icons land on whole device pixels, scrolled content too.
- **Motion that explains.** Things move to show where they came from or
  went. Nothing animates for its own sake, and nothing pops in. With the
  desktop's animations off, everything happens at once.
- **Mockups before changes.** A change to how the interface looks or
  behaves starts as a few options drawn as mockups. The owner picks one,
  and the design page records which ("option K, chosen from mockups").
  Don't redesign straight in code.

A value off the scales below, or a surface built by hand where a widget
exists, is a bug to fix, not a variant (`crates/skaera-widgets/src/style.rs`,
module comment).

## Built from widgets

The views of an app compose `skaera::widgets` and draw nothing that
answers the pointer or the keyboard themselves. Rows are `ActionRow`s,
groups `PreferencesGroup`s, fields `Entry`s, menus `MenuButton`s and
`PopoverMenu`s, dialogs `Dialog`s and `AlertDialog`s, and so on.

Shadows belong to `ToolbarView`: every page, pane and dialog casts its
header and footer shadows from it, never from a gradient or shadow placed
by hand (`crates/skaera-widgets/src/navigation/toolbar_view.rs`).

Both apps hold themselves to this with `scripts/check-nothing-custom.sh`,
which fails on app code that has:

- a raw hover or press fill (`press_fill`, `hover_fill`, `rimmed_*`): a
  hand-built button or row;
- painting on a canvas (`canvas(`);
- a rounded box with a fill of its own (`.rounded*` with `.bg(`): a
  hand-built pill, badge, button or card;
- a shadow placed by hand (`header_shadow(`, `footer_shadow(`,
  `scroll_shadow(`, `linear_gradient(`).

What is truly the app's content may be drawn by hand, marked where it's
drawn with `// nothing-custom: <kind>, <why>`. Skiff's kinds are a QR code,
game art, the store's web view and a chat bubble; Aera's are file pictures
and its preview area. A new app copies the script, lists its own kinds and
runs it with its tests or in CI.

If you need a control Skaera doesn't have, add it to Skaera, named plainly for
what it is, with its screen-reader role and keys, and list it in
`docs/widgets.md` with a picture.

## Layout and adaptivity

### The window

- The window is Skaera's frame (`crates/skaera-widgets/src/window.rs`).
  Floating, it has rounded corners of `radius::SURFACE` (20 points,
  `size::WINDOW_RADIUS`), a soft shadow in an 18-point margin
  (`size::RESIZE_INSET`) of which only the inner band takes presses to
  resize, and a one-pixel translucent outline (7% white, or 12% black in
  the light palette: `Colours::edge`). The outline is drawn just outside
  the content's clip so it stays even at the corners.
- The window clips everything inside it to its corners. Nothing inside
  rounds itself to match.
- Window buttons follow the desktop's button layout: Close, and Minimize and
  Maximize where the desktop shows them, at the start or end as it says.
  They're `window::round_button`, `window_button` and `close_button`.
- Headers move the window from a drag anywhere on them, a button included,
  once the press has travelled. A press that moved the window clicks
  nothing. Only a double click on a header's empty space does what the desktop
  is set to do (maximize by default); a right click there shows the window
  menu (`HeaderBar`).
- The pointer stays an arrow over buttons, rows, sliders and checks.
  Only links (`LinkButton`) show the hand. The text beam is
  for text fields only, the resize arrows for the window's edge.

### The sidebar

- Use `NavigationSplitView` (or `OverlaySplitView`), with a `Sidebar` in it
  (`crates/skaera-widgets/src/navigation/split_view.rs`, `sidebar.rs`).
- The sidebar runs the window's full height, flush with its edge, set apart
  from the content by the sidebar colour alone. No line between them, unless
  both sides share a colour (over art), where `divider` adds one.
- It's never a floating card, nor a panel over the content on a scrim.
- Its header is as tall as the page's and moves the window too. The app's
  name sits there, and the main menu at its end (see [Menus](#menus)).
- The two panes' header bars share the window buttons: the
  start buttons in the sidebar's, the end buttons in the content's.
- One that can be put away is an `OverlaySplitView`: a flap that slides, the
  content taking up its room. Its button (`sidebar-show`) is at the start of
  the content's header.
- What a sidebar shows or hides that has a colour of its own, such as a
  calendar, is a `CheckButton::flat`.

### Header bars and ToolbarView

- Each page, pane and dialog is a `ToolbarView`: bars along the top
  (`HeaderBar`, `SearchBar`) and foot (`ViewSwitcherBar`, `ActionBar`)
  round its content.
- A header bar is 56 points high, 64 on a touchscreen
  (`size::header_height`).
- Give the view the content's scroll. The top bar then casts a 14-point
  feathered shadow once content has scrolled under it, and a bottom bar
  casts one while there's more beneath (`SHADOW_HEIGHT`). Content that
  scrolls its own way passes `top_shadow` or `bottom_shadow` instead.
- `frosted(true)` is only for a view that already lies on blur (Skiff's
  game page over its art).
- The top bars, content and bottom bars are each a focus section: one Tab
  stop each (see [Keyboard and focus](#keyboard-and-focus)).

### Pages

- Push pages with `NavigationView`. A deeper page slides in from the end
  over the one before, which drifts back and dims; going back uncovers it;
  a page at the same depth fades in.
- A page's header has its title centred and Back at its start, an icon
  alone (`navigation::back_button`).
- Back is also Alt+Left, the mouse's back button and Escape (unless a text
  field has the keyboard). Forward is Alt+Right and the forward button
  where the app has a forward history.
- Pages that hold rows use `PreferencesPage` or a centred column (`Clamp`,
  600 points wide by default). A wide window gets margin, not stretched
  rows. A grid of items may use the full width and show more across.

### Phone widths

Skaera lays out in one pass, so the app reads the room it has and tells
each widget how to lay out (`crates/skaera-widgets/src/navigation/breakpoints.rs`):

| Breakpoint | Width | What changes |
| --- | --- | --- |
| `Layout::Phone` | up to 412 points | Dialogs become bottom sheets |
| `Layout::Narrow` | below 600 | Split views collapse into pages |
| `switcher_at_foot` | below 550 | A `ViewSwitcherBar` shows along the foot |
| `Layout::Wide` | from 600 | Sidebar beside the content |

- Collapsed, a `NavigationSplitView` starts on the sidebar, full screen.
  Choosing a place pushes its page over it, with Back in its header.
  Neither app ever floats the sidebar over the page.
- At phone width a dialog is a sheet across the window, rising from its
  foot, with a handle on top and top corners of `radius::SHEET` (20). It
  stops 64 points short of the window's top (`SHEET_GAP`). Alerts become
  sheets too (`crates/skaera-widgets/src/dialog/mod.rs`, `alert.rs`).
- Every sheet that can be closed closes with a swipe down, following the
  fingers (`dialog/sheet.rs`). What's in it scrolls first.
- `PreferencesDialog` shows its pages as tabs along a sheet's foot.
- Menus and popovers narrow to fit the window but never become sheets
  (`menu::placement`).
- A view switcher bar's tab is its icon over a smaller label, so several
  share the width. It fills the bar but for 4 points round it.
- Design for 360 points wide. Skiff's smallest window is 360 by 294; Aera's is 320 by 320.

## Controls

### Shapes

Corners come from one family (`radius` in `style.rs`):

| Token | Points | For |
| --- | --- | --- |
| `radius::BUTTON` | 12 | Buttons, fields, switchers, toggle groups, bars. An icon button is a rounded square |
| `radius::ROW` | 14 | A row lit inside a surface (sidebar places, menu rows): the surface's corners less the 6 points round its rows, so the curves run side by side |
| `radius::CONTROL` | 8 | Control-height things that aren't controls: list rows, settings rows, a picture's box |
| `radius::SURFACE` | 20 | Surfaces: the window, dialogs, menus, groups, notices |
| `radius::SHEET` | 20 | A sheet's top corners at phone width |
| `radius::PILL` | round | Avatars, dots, a radio, and the one capsule below |

Everything is a rounded rectangle, with one exception: **a view's main
action may be a capsule**, `Button::pill()`. Skiff's
Play, Install and Update are. Use it once per view at most, and nowhere
else. A highlight or a focus ring follows its control's own corners.

### Buttons

`Button` (`crates/skaera-widgets/src/button.rs`) has a role and a size:

| Size | Height | For |
| --- | --- | --- |
| `Large` | 40 | A page's or dialog's main actions |
| `Medium` | 32 | Chips and tabs |
| `Small` | 34 | A button on a settings row, a chooser with a chevron |
| `Icon` | 36 | An icon alone, in a header or toolbar |

- `primary()` is the main action, in the accent. One per page or dialog.
- `destructive()` is an action that can't be taken back: tinted red, its
  label red. Never a solid red button.
- `flat()` is unfilled until hovered or chosen. `circular()` holds an icon
  alone; its label is its tooltip and what screen readers say.
- `chosen(true)` keeps a chip, tab or icon button filled while it's on: the
  button that shows a sidebar, while the sidebar's out.
- `progress(...)` fills a button under its label as work goes (Skiff's
  Install turning into its download). It doesn't spring, so fill and
  progress stay together.
- An icon-only button always has a `label`, which is its tooltip and what
  screen readers say, and `shortcut` with any keys that do the same. A
  button whose words show never gets a tooltip (see
  [Tooltips](#tooltips)).

### Toggles and switches

- **`ToggleGroup`** picks one of a few choices in a rounded track. The
  active toggle fills in place; nothing slides between toggles
  (`toggle_group.rs`).
- **`Switch`** is a 48 by 28 track with a 20-point knob, 4 points from each
  edge. On, it's the accent. Under the pointer, on the switch or anywhere on
  its row, the track takes a faint tint; the row itself stays plain
  (`switch.rs`).
- **`CheckButton`** is a 20-point rounded square, or a circle as a radio.
  Checked, it's the accent with a white tick or dot.
- **`CheckButton::flat`** is for things known by a colour: a circle in that
  colour, filled with a tick while it's on and a ring while it's not. The
  check is the colour's mark, so don't put a dot or a shape beside it.

### Lists and rows

- Settings-style lists are `PreferencesGroup`s of rows: `ActionRow`,
  `SwitchRow`, `ComboRow`, `EntryRow`, `ButtonRow`, `ExpanderRow`,
  `CheckRow`, `RadioRow`, `SpinRow`, `ProgressRow`. A row is 44 points
  high, 52 to touch (`size::row_height`). Hairlines go only between rows
  of a group.
- A row with a control at its end doesn't light up as a whole. Its control
  lights; a switch row takes a faint tint on its switch. Only what will act
  is lit. A row whose whole width is the control (a switch row, a check
  row) takes the click anywhere on it.
- Say what a setting does in plain words first, the tool behind it second
  ("Frame rate overlay", with MangoHud in the small print).
- Many items are `ListView`, `GridView` or `ColumnView`: windowed, so only
  what's on screen is built. A selected item is filled grey, in place.
- Mark what's current (the wallpaper on the desktop) with
  `Item::current`, apart from selection, and say it in words too.
- A grid of pictures with `fill(None)` draws its own look: Skiff's covers
  lift 3 points under the pointer (`collections::lift`) and carry no
  buttons or marks.
- Don't show a disabled menu row or button that can never apply. Leave it
  out.

### Menus and popovers

- Menus are `PopoverMenu` over the `Menu` model, opened by a `MenuButton`,
  `SplitButton` or `ContextMenuArea` (`crates/skaera-widgets/src/menu/`).
- A menu opens on the press, 4 points from its button (`placement::GAP`),
  with no arrow, at least 8 points from the window's edge, above when
  there's no room below. It's as wide as its longest row, 200 to 420
  points.
- The main menu ends the same way in every app: Keyboard shortcuts, About
  {app}, then Settings, always last. The app's own actions come before them.
- An action whose result isn't plain from its name gets a `subtitle`, a
  second line saying what happens ("Steam deletes its files"). Keep
  `detail` for the few words beside a label.
- Group items into sections between separators. A current choice is a
  radio item; an on/off option a check item. The default action may be
  bold, a destructive one red.
- Shortcut hints are muted key caps (`ShortcutLabel`), written the same way
  as in the Keyboard shortcuts dialog.
- A click anywhere outside closes the menu and does nothing else. So does
  the wheel, so nothing scrolls under an open menu.
- A context menu may open as a native popup (`PopoverMenu::open_popup`),
  which can reach past the window's edge. A native popup is always solid,
  and appears and goes at once.
- `Popover` is a card for content of the app's own (Skiff's account card).
  About something in the page, such as an event, it opens to one side of it
  (`beside`), so what it's about stays in sight. It stays open while a menu
  opened from it is (`held`).
- A card to read and the form that edits the same thing open in the same
  place. At `Layout::Phone` the form is a `Dialog`, and so a sheet, with the
  same lines.

### Forms that grow

A form for something quick to add starts with only what it always needs. An
event's has its title, its time and its calendar.

- What's optional is a row of small outlined buttons under that, named for
  what they add ("Location", "Repeat", "Alert"). Pressing one puts its line
  in the form, with the keyboard on it, and takes the button away. Don't hide
  them behind "More options", nor list empty fields.
- Editing uses the same form, opened with the lines that have something to
  say.
- Start from a good guess (the day being looked at, from the next full hour)
  and put the keyboard on the title.
- Show what's being made in the page as it's written, where it will be.
- Left half written, it isn't lost: a `Toast` says it wasn't added, with
  "Continue" to go back to it.

### Dialogs and sheets

- `Dialog` is a card over the window dimmed by a `Scrim` (black 44%, 25% in
  light), in the page's own colour with the floating outline. It's 420
  points wide unless the content asks otherwise, and keeps 12 points from
  the window's edges (`dialog::MARGIN`). Its padding is 20 points.
- Titles and ways out go in the dialog's header bar. A
  form has Cancel at the start and its action at the end; other dialogs a
  close button.
- `AlertDialog` asks a question: a heading, what it means, and answers
  sharing the width along its foot. An answer that can't be taken back is
  destructive, and the dialog then opens with the keyboard on Cancel, so
  Enter can't do it by accident.
- Escape, a press on the scrim, Cancel and Close all close a dialog. Tab
  goes round its controls, never to the page behind.
- Settings is `PreferencesDialog`: its pages down the side, tabs along the
  foot as a sheet. Keyboard shortcuts is `ShortcutsDialog`, opened from the
  main menu and with Ctrl+?. About is `AboutDialog` (see
  [About windows and credits](#about-windows-and-credits)).
- Dialogs are solid. They're frosted only over a view that already blurs
  (see [Colour](#colour-accent-and-light-and-dark)).

### Tooltips

- Every icon-only button has a tooltip: its label, then its keys if it has
  any ("Search", Ctrl+F). `Button` and `MenuButton` make it from `label` and
  `shortcut`; don't write one by hand. The window's and a dialog's own
  Close, Minimise and Maximise have none.
- Give the keys whenever there are any the shortcuts dialog lists. Leave out
  Escape, which closes whatever's open.
- The same button says the same thing in every app: "Menu", "Sort",
  "Search" (Ctrl+F), "Back" (Alt+Left), "Forward" (Alt+Right), "Show
  sidebar" or "Hide sidebar" (Ctrl+B). One that adds says what: "Add game",
  "Add event".
- A button that does the opposite the second time says what it'll do now
  ("Hide sidebar"), with `Button::tooltip`; its `label` stays the same.
- Files and pictures are said at the foot of their page, not beside each:
  `HoverStatus`, a name in full with its size after it in brackets, frosted
  as a toast is.

### Banners, toasts and status

- **`Banner`** is news about the page that stays until it's dealt with
  ("Signed out of Epic"): under the header, inset 16 points from the page's
  edges, with an icon by kind, an optional button and Dismiss. It grows
  and fades in and out of its place.
- **`Toast`** in a `ToastOverlay` reports work and results without taking
  the focus. A failure stays until it's closed.
- **`StatusPage`** fills an empty view: a large muted icon, a title, and a
  line saying what to do next.
- **`StatusIndicator`**, `Avatar` presence and `Badge` counts never tell
  anything by colour alone: the words are always there too.
- A `Badge` count is neutral, never the accent. A `Tag` sits beside text,
  never on a picture's art.
- Values not known yet say so ("Checking…") rather than inventing one.

### Text fields

- `Entry`, `PasswordEntry`, `SearchEntry` and the entry rows hold a
  `TextInput`. A field is 36 points high, 40 to touch, with its label above
  it. An error rings the field in red with its message under it.
- Search is a `SearchBar` that slides down under the header (56 points)
  with a `SearchEntry`. Ctrl+F opens it and, from inside the field, closes
  it. The header's search button is lit while it's open, and closes it. Typing over a view opens it. Escape empties the field, then closes
  the bar (`input/search.rs`).
- Selected text is a tone of the accent (`Style::selected_text`) on a quiet
  wash of it (`Style::text_selection`), with 4-point corners and 3 points
  of room past the text's first and last letters. High contrast keeps the
  text its own colour.
- Notes are a `TextInput::lines`, which grows with its text and then scrolls.
  Enter starts a line there, and Ctrl+Enter submits.
- Edit in place where one line of text is all there is. Save on Enter or
  on leaving, and send nothing if it's unchanged.

## Keyboard and focus

Everything can be reached from the keyboard, and the same moves will serve
a controller's d-pad.

- **Tab and Shift+Tab move between sections**: the sidebar, the header bar,
  the page, a bottom bar. Not through every control. A section is entered at
  the stop it last had, or its first stop on screen
  (`Window::focus_next_section`, `crates/skaera-core/src/input/tab_stop.rs`).
  Mark a section with `focus_section()`; `ToolbarView` marks its bars and
  content for you.
- **The arrows move within a section, spatially**: to the nearest control
  that way on screen. Up and Down keep to the column they started in and to
  their pane; Left and Right go anywhere (`Window::focus_toward`,
  `crates/skaera-core/src/input/spatial.rs`). A widget with its own arrows
  (a list, a toggle group, a menu) uses them first and passes on what it
  doesn't take; past its first or last item the arrow goes on to what's
  beside it. Menus go round from the last item to the first.
- **Escape goes back**, closes what's open, or empties a field or clears a
  list's selection first (`has_selection`: with nothing selected it goes
  on). Alt+Left and the mouse's back button go back too. Skiff also leaves a game's page
  or a profile with Backspace.
- If the focused control goes away, keys go to the nearest control still
  drawn round where it was, so window shortcuts keep working.
- **Enter and Space** activate the focused control. A destructive dialog
  never starts with Enter on its destructive answer.
- **No F keys.** Every action is a chord away (Aera: Rename is Ctrl+R, the
  context menu Ctrl+M or the Menu key). Many laptops hide F keys behind Fn.
- Keep the menus' shortcut hints and the Keyboard shortcuts dialog in step.
  Aera has a test that holds them to the same list.

### The focus ring

One `focus::Ring` per window, drawn last, over everything
(`crates/skaera-widgets/src/focus.rs`):

- a 2-point line in the accent;
- 3 points outside its item, its corners following the item's own (a
  rounded rectangle stays one; it's never forced to a capsule);
- while the keyboard is on an item, the item shows its hover state too: a
  row or tab fills, a cover lifts. It reads from across a room;
- it never slides. The new ring fades in at its item, tightening from just
  outside, while the old one fades out where it was;
- it shows only while the keyboard is in use: on with any key, off with a
  press of the pointer (`Window::focus_visible`). A controller's input
  turns it on as keys do (`Window::set_focus_visible`).

Give each control its ring through `ring.control(...)`, a widget's
`build_with` or `focus_ring(&ring)`, or let it follow the focused tab stop
with `ring.follow_focus(true)`.

## Motion

Two kinds of motion (`crates/skaera-widgets/src/motion.rs`):

- **Springs** answer a press physically: a switch's knob, an accent
  button's or tab's fill, a dialog opening.
- **Eases** are everything else, on one curve: `ease_out`, a cubic ease out.

A sidebar slides on `motion::Glide`, a spring that gathers speed and doesn't
go past its place: something that wide setting off at full speed looks to
have dropped frames.

| Token | Value | For |
| --- | --- | --- |
| `HOVER_IN` | 100 ms | Hover lighting a button or row |
| `HOVER_OUT`, `QUICK` | 160 ms | Hover fading back; a press; a colour or opacity changing in place: selection, the focus ring |
| `MOVE` | 240 ms | Something changing size or place, or appearing: the search bar, a header's shadow, a scrollbar's glide |
| `ENTER` | 200 ms | A page, tab or dialog fading in |
| `EXIT` | 140 ms | A dialog going: quicker than it came |
| `PAGE` | 500 ms | A page sliding over another, on a spring that settles softly: most of the way there by 200 ms (`page_progress`) |
| `SNAP` | 300 ms | Something snapping into place as it opens (a dialog, a sheet, a popover, the search bar), on the `snap` spring |
| `RISE` | 10 points | How far something coming in rises |
| `GROW_FROM` | 80% | The size a dialog grows from as it opens |

- A pressed button's fill shrinks 6% and springs back a little past its
  size; every click holds at least 70 ms so a quick one shows. The label
  stays put (`press.rs`). Accent buttons, pills and tabs spring; others
  only change colour.
- Pages and tabs come in with `motion::appear` (fading and rising),
  content that loads fades in with `motion::arrive` (`LOAD`, 240 ms), and
  something shown on hover, such as a tile's name, eases in with
  `motion::reveal`. Use these rather than timing a fade yourself.
- A switch's knob slides on the shared bounce, a damping ratio of about 0.7
  (`motion::bounce`, `SwitchSpring`).

### No sliding highlights

Choices fill in place. A chosen tab, toggle, sidebar place, list item or
menu row fades in where it is while the one left fades out. Nothing slides
from one choice to the next. Tabs and pills spring when pressed; the
sidebar's selection only fades, with no spring (`Sidebar`, the view
switchers, `ToggleGroup`, `PopoverMenu`).

### Reduced motion

With the desktop's animations off (`enable-animations`, read through the portal
into `motion::animate`), every widget's motion happens at once and a
spinner stands still. Anything an app animates itself must check
`motion::animate` and ask for frames with `motion::next_frame` only while
it moves.

## Colour, accent, and light and dark

### The palette

Every colour is a token with a dark and a light value, in `Colours::DARK`
and `Colours::LIGHT` (`style.rs`), read through the `Style` global. Draw
with these; never with a colour of your own.

| Role | Token | Dark | Light |
| --- | --- | --- | --- |
| The page | `main` | #000000 | #fafafa |
| The sidebar, cards on the page | `sidebar` | #0c0c0c | #efefef |
| Floating surfaces: menus, dialogs | `surface` | #131313 | #f6f6f6 |
| Inset cards and groups | `inset` | #0f0f0f | #f0f0f0 |
| Filled boxes: buttons at rest, badges | `fill` | #1a1a1a | #e6e6e6 |
| A chosen control or item | `selected` | #222222 | #e2e2e2 |
| Text | `text` | #f0f0f0 | #1f1f1f |
| Secondary text, icons at rest | `muted` | #9a9a9a | #6b6b6b |
| Errors | `error` | #f28b82 | #c62828 |
| Irreversible actions | `destructive` | #b3261e | #c0392b |
| Behind a dialog | `scrim_opacity` | black 44% | black 25% |

Hover, selection and the current place stay neutral grey.

### Light and dark

- Follow the desktop's colour scheme as it changes (`Style::follow_window`).
- **Dark mode stays dark.** Colour taken from art, or from a web page, is
  laid into a dark band in the dark palette so a page is never lifted to a
  mid grey (Skiff's game page; `Style::shop` is always dark, as sites are).
- High contrast (the portal's `contrast`, or GNOME's a11y setting) swaps in
  its own palette: secondary text at 7:1 or more, lines at 3:1 or more,
  stronger fills, outlines on controls, nothing translucent
  (`Style::with_high_contrast`). Colours worked out from art give way to it.

### The accent

- The accent comes from the desktop, through the portal's
  `org.freedesktop.appearance accent-color`, falling back to
  blue #3584e4 (`DEFAULT_ACCENT` in `style.rs`; read by `crates/skaera-widgets/src/desktop.rs`).
- Skaera doesn't draw the desktop's accent as it is. It takes the nearest
  in colour (OKLab hue and chroma, not lightness) of ten named accents (Cerulean, Cornflower, Lavender, Rose, Coral,
  Amber, Lime, Jade, Turquoise, or Graphite for a greyish accent), each
  with a dark and a light shade (`ACCENTS`, `muted_accent`). Each is a
  colour the xkcd colour survey's people call by its name, at its hue's
  natural lightness and the least chroma that keeps the name, and stands
  out from its page; text on it is white or black, whichever APCA reads as
  stronger (`on_accent`).
- GNOME's ten swatches are one accent each, so every one can be chosen in
  GNOME's Settings (`SYSTEM_ACCENTS`): blue Cerulean, teal Turquoise, green
  Jade, yellow Lime, orange Amber, red Coral, pink Rose, purple Lavender,
  slate Cornflower, brown Graphite.
- The accent marks: the one main action, a switch that's on, a check that's
  ticked, progress, the focus ring, the caret, selected text, a drop
  target's ring. Not hover, not selection, not counts.
- An app may take colour from its content. Skiff works out each game's page
  colour and accent from its art, held to contrast as they're chosen (text
  7:1 on the page, quiet text and the accent 4.5:1), and runs that accent
  through the page's Play, chosen tab and progress. A calendar's colour is
  the same: it's on its events and its check, and nothing else. Content
  colour is the only other saturated colour on screen, but for today's red
  (see [Calendars and dates](#calendars-and-dates)).

### Frosted surfaces

Blur earns its place only over something worth seeing through, such as a
game's art. No "Liquid Glass" look: no glassy controls, no frosting over
plain pages.

- **One surface rule**: menus, popovers and dialogs are solid, a step above
  the page. The dark page is black, but nothing floating over it is: what
  floats is a grey, and what's on it a step lighter (`Style::raised`; an app
  draws what it puts in one with `dialog::content_palette`). They're frosted only when drawn in a palette from
  `Style::over_blur()`, which a view that already blurs its background
  passes on (`Style::blurred`). There's no per-menu or per-dialog switch.
- A native popup is always solid.
- `allow_blur(false)` turns every frosted surface solid, as an app's own
  setting asks. Skiff has a Blur switch, off by default; off, its game page
  shows the flat colour from the art.
- Controls never sit frosted over art.

### Edges and elevation

- Floating surfaces share the window's outline colour.
- A sheet has no outline, its own colour, and a shadow cast up onto the
  dimmed page (`sheet_shadow`).
- A floating surface's shadow is soft: black 18% in dark, 12% in light
  (`Colours::shadow_opacity`). Keep shadows to floating things.
- A shadow's blur is written as in CSS: the distance it fades over.

### HDR

On a display GNOME runs in HDR, Skaera draws a window in HDR only while it
shows an HDR picture. The interface stays at SDR reference white and looks
exactly as in SDR; only HDR pictures go brighter. Apps need do nothing:
`img()` handles it (`docs/hdr.md`). Don't brighten interface colours for
HDR.

## Calendars and dates

`Calendar`, `MonthView` and `WeekView` (`crates/skaera-widgets/src/calendar/`)
draw all of this. Follow it in what an app puts round them.

- **Red is today**, and only today: its date, and the line at the time now.
  **A fill is the day chosen.** Today chosen is a red fill. The accent is
  only the keyboard's ring, so the three are never mistaken for each other.
- A month shows its own days. Those of the months beside it are left blank,
  not greyed.
- An event is in its calendar's colour: a tint with its title in the same
  colour. A tentative one, or an invitation not answered yet, has a dashed
  outline and no tint. One being added is outlined in full.
- Colour never tells which calendar on its own. Say its name wherever an
  event is opened or listed. The colours to choose from are the accents, by
  name, and any other.
- A title too long for its event fades out (`text_fade`). In so narrow a
  place "…" costs a letter or two.
- Events that overlap are set in over each other, each clear of the title
  below, rather than squeezed into slivers.
- **One way to do each thing.** A click on an empty time adds an event there;
  one button in the header (`list-add`, Ctrl+N) adds one on the day chosen.
  Both open the same form.
- Days, weeks and months go on without end under a swipe or the wheel
  (`scrolling`), one at a time unless flicked hard. The hours stay where they
  are. Today and previous and next buttons do the same.
- At a phone's width, show two days of hours under a strip of the week to
  choose them from, and a month whose days open.
- Open a day at a sensible hour (`WeekView::scroll_to`), not at midnight.
- Follow the desktop for the first day of the week, and offer it and 24 or 12
  hours (`CalendarClock`) in Settings. Write every time the same way.

## Typography and spacing

### Type

Inter, bundled as its variable font (`assets/fonts/InterVariable.ttf`,
`icons::FONT_FAMILY`), so each weight is drawn at its own weight.

- **Medium (500)** is the base: names, labels, buttons, rows.
- **Regular (400)** for secondary text in `muted`: descriptions, sizes,
  dates, paths, statuses.
- **Semibold (600)** for titles and headings only. A chosen option isn't
  bolded; its fill marks it.

The scale (`style::text`):

| Token | Size / line | For |
| --- | --- | --- |
| `TITLE_1` | 28 / 34 | The largest display text: a person's name on a profile |
| `TITLE_2`, `LARGE_TITLE` | 24 / 30 | A page's large title at phone width |
| `TITLE_3` | 20 / 26 | A large figure, a section's display line |
| `TITLE_4`, `TITLE` | 17 / 24 | Dialog and card titles |
| `BODY` | 14 / 20 | Rows, menu items, buttons, fields, body copy |
| `SECONDARY` | 13 / 18 | Group headings, values, shortcuts |
| `CAPTION` | 12 / 16 | Footnotes, descriptions |

Every text is one of these. Size text with `text::BODY.px()` and
`.line_px()`, never the bare constants, so the desktop's Large Text scales it.
Skiff's game title (40 points) is the one size of its own in either app;
don't add others.

### Spacing

The scale is 4, 8, 12, 16, 20 (`space::XS` to `space::XL`). Use 2 only
between tightly stacked items.

| Size | Value |
| --- | --- |
| Controls, menu rows, fields | 36 (48 to touch), `size::control_height` |
| Settings rows | 44 (52 to touch), `size::row_height` |
| Header bars, bottom tab bars | 56 (64 to touch), `size::header_height` |
| Around a floating window | 18, `size::RESIZE_INSET` |
| A dialog's padding | 20, `dialog::PADDING` |
| A banner's inset from the page | 16, `banner::INSET` |

### Scrollbars and scrolling

Every scroll area uses the overlay `ScrollBar`: 4 points thin while
scrolling, 8 under the pointer over a faint track, taking no room. It's 4 points in
from the edge and ends where the window's corners start to curve
(`collections/scrollbar.rs`). Scrolling is the core's own: a wheel notch
glides, a touchpad moves at once and flings on. Swiping between pages, and
lists of dates without end, are `Pager`'s and `PagerState`'s
(`navigation/pager.rs`). Don't write scrolling or swiping code in an app,
and always have buttons that do what a swipe does.

## Icons

- Draw icons with `icon(name, edge)`, which places them on whole device
  pixels in the text colour (`crates/skaera-widgets/src/icons.rs`).
- Skaera Icons, in `assets/icons`, is the one set for every app: familiar
  shapes from Lucide (ISC) redrawn. An app adds only what is its own, such
  as a service's logo, and falls back to these. An icon another app could
  use goes in the set.
- Draw a new one on the 16-point grid with 1.5-point lines, round ends and
  soft corners. Put a straight line's centre a quarter point off a whole or
  half one (1.75, 6.25), so it fills whole pixels at 2×. Leave a line's
  width between lines, and leave out what doesn't fit.
- Bars that stand alone (a list's rows, a plus) are filled shapes with
  square ends, their edges on whole and half points. The menu's bars are 2
  points thick.
- Draw it at 16 points, in a button as in a row, so every icon's lines are
  as thick and as sharp. Only a large round button's is 18. Icons at rest are `muted`.
- A logo keeps its own shape and is drawn at 20 points, not 16
  (`SidebarItem::logo`).
- An icon-only control always has a label for screen readers and a
  tooltip (see [Tooltips](#tooltips)).
- An app icon is flat colours with no tile behind it, each part with a
  darker copy of its own colour just below it, as Aera's and Skiff's are.
- Check in a test that every icon named in the source ships (Aera's
  `every_icon_named_in_the_source_ships`).

## Writing

- Plain, short and specific. Say what something does, in a player's or a
  user's words, not the program's ("Windows games need Proton").
- Sentence case for labels, buttons, headings and menu items.
- British-leaning spelling where the apps use it: colour, favourite,
  licence.
- **Never a middle dot (U+00B7) as a separator.** Use words or commas: "Installed today,
  2.1 GB".
- Facts read as words: "41 hours", "Yesterday", "42.1 GB". Sizes are
  decimal.
- An ellipsis (…) marks work under way ("Checking…") or a menu item that
  asks more before acting ("Move…").
- Say why something failed and what to do about it, in a line in the error
  colour, or a toast that stays.
- A button's tooltip stays away while the menu or popover it opened is open.
  `MenuButton` does this; a `Button` opening the app's own menu says so with
  `popup`.
- A tooltip never repeats words already on screen.

## Accessibility

- Every widget publishes its role, name, states and keys to screen readers
  through the AccessKit tree (`docs/architecture.md`, "Accessibility";
  `docs/widgets.md` lists what each one says). Composing widgets gets this
  for free; drawing by hand loses it.
- Give every element a stable id so screen readers see the same node from
  frame to frame.
- Never tell anything by colour alone. Status dots, presence and tags carry
  words.
- Respect the desktop's settings: reduced motion, Large Text and High
  Contrast (`docs/widgets.md`, "The desktop's settings").
- Test with `VisualTestContext::a11y_tree()` and `a11y_focused()`, and test
  keyboard paths with `a11y_tests::press`.

## About windows and credits

- Use `AboutDialog` (`crates/skaera-widgets/src/about.rs`), opened from
  About in the main menu, not from Settings. It's second last in
  that menu, Settings under it.
- It shows the app's icon, name, a one-line tagline ("A file browser for
  Linux") and the version in small print, over three rows: What's new
  (`about::recent_changes` from the changelog), System details
  (`about::system_details`, with Copy for a bug report, and Report a
  problem beside it where the app takes them on the web) and Credits.
- Credits are `CreditGroup`s: who made it, then what it's built on, then
  the licence as a line of small print.
- "About {name}" isn't written on it: the name is there under the icon.
- Its pages slide in over the first, titles, close buttons and all, and back on Back,
  Alt+Left or a swipe right.
  Escape, its close button or a press outside closes it. At phone width
  it's a sheet.

## Checklist for a new app

- [ ] Every control is a Skaera widget. `scripts/check-nothing-custom.sh`
      is copied, its allowed kinds listed, and it runs with the tests.
- [ ] Every page, pane and dialog is a `ToolbarView`; no shadow is placed
      by hand.
- [ ] Colours, radii, spacing and type come from `style.rs` tokens; text
      is sized with `.px()`.
- [ ] Corners are rounded rectangles; at most one `Button::pill()` per
      view, for its main action.
- [ ] One accent button per page or dialog.
- [ ] Sidebar is a `NavigationSplitView`, flush and full height; the main
      menu ends in Keyboard shortcuts, About and Settings.
- [ ] The window works at 360 points wide: pages full screen, dialogs as
      sheets, a bottom view switcher where there are tabs.
- [ ] Tab moves between sections, the arrows reach every control,
      Escape goes back, nothing needs an F key.
- [ ] The focus ring is wired for every control and shows the item's
      hover state.
- [ ] Choices fill in place; nothing slides between them.
- [ ] All motion uses `motion`'s durations and stops with animations off.
- [ ] Menus and dialogs are solid unless drawn over a view that blurs.
- [ ] Dark stays dark; the accent comes from the desktop through `Style`.
- [ ] No middle dot (U+00B7) in any string; sentence case; plain words.
- [ ] Icon-only buttons have labels and tooltips; nothing is told by
      colour alone.
- [ ] About uses `AboutDialog` with release notes, system details and
      credits; shortcuts use `ShortcutsDialog`, matched to the menus.
- [ ] A quick form shows only what's always needed and grows line by line;
      nothing typed is lost by closing it.
- [ ] Today is red, the day chosen is filled, and neither is the accent.
- [ ] Changes to the interface start as mockups, and the chosen option is
      recorded in the app's design page.
