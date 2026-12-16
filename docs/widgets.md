# Widgets

`skaera-widgets` (`skaera::widgets` to apps) is the widget set Skiff and
Aera share. Widgets are named as libadwaita and GTK name theirs, drawn in
Skaera's own look. Each one is reachable by screen readers, through the
AccessKit tree the core builds (`docs/architecture.md`), and works from the
keyboard.

## The widgets

| Widget | libadwaita / GTK | Screen readers hear | Keys |
| --- | --- | --- | --- |
| `Button` | `GtkButton`, `GtkToggleButton`; `circular`, libadwaita's `.circular`; `destructive`, `.destructive-action` (tinted red, its label red; solid in high contrast) | A button named by its label (an icon button by its `label`). Told `chosen`, a toggle button, pressed or not. Told `popup`, that it opens a menu or dialog and whether that's open. Busy while its spinner turns, disabled when it is, opening a menu when it has a chevron. A circular one's label is its tooltip too. With `progress`, how far its work has got as its value (0 to 100), busy while that isn't known. An `indicator` dot isn't heard: the label says it. | A Tab stop unless disabled, `spoken_for` or `tab_stop(false)` (a button inside a field). Enter and Space press it. |
| `Switch` | `GtkSwitch` | A switch named by its `label`, on or off. Without `on_toggle` it's drawn for a row that speaks for it. | A Tab stop with `on_toggle`. Enter and Space turn it over. |
| `ToggleGroup`, `Toggle` | `AdwToggleGroup`, `AdwToggle` | A radio group named by its `label`, of radio buttons, each saying whether it's the active one and its place in the group. | Each toggle is a Tab stop. With `on_activate`, Left and Up, Right and Down move to the toggle before or after (going round) and make it active. Home and End go to the first and last. Enter and Space activate the focused one. |
| `Spinner` | `AdwSpinner` | A busy progress indicator, "Loading" unless given a `label`. A `decorative` one (inside a busy button) isn't heard. | None. |
| `ProgressBar` | `GtkProgressBar` | With an `id` (or the id it glides under), a progress indicator named by its `label`, saying how far it's got, 0 to 100. Without one it's drawn only. | None. |
| `LevelBar`, `LevelSegment` | `GtkLevelBar` | A meter (AT-SPI's level bar) named by its `label`, how full it is in all (0 to 100) as its value, each part in words as its description ("Used 62%, Celeste 8%"). | None. |
| `TextInput` | `GtkText` | A text field (a password field when `secret`) named by its `label`, or by its placeholder for want of one. What's typed is its value (dots for a password), and it has its placeholder. Screen readers can set its text. | Every key GTK's entries have: moving and selecting by character and word, Home and End, deleting by word, the clipboard, undo and redo, Enter and Escape as events. |
| `HeaderBar` | `AdwHeaderBar` | A title bar holding its content and the window buttons, each a button named for what it does (Minimize, Maximize or Restore, Close). | The window buttons are Tab stops. Enter and Space press them. A drag from anywhere in its band, on a control too, moves the window; a double click does what GNOME is set to; a right click shows the window menu. |
| `Dialog` | `AdwDialog` | A modal dialog named by its `label` (or its `title`), with its `description`. A form's Cancel and action, and its close button, are buttons. | It takes the focus as it opens (`initial_focus` where the app says). Tab and Shift+Tab go round its controls, never to the page behind. Escape, a press on the scrim, Cancel and Close call `on_close`; Escape in a field in it first lets go of a selection (a search field first empties), then closes. Enter, while the dialog or a field in it that passes Enter on has the focus, calls `on_enter` (the action, without). |
| `AlertDialog` | `AdwAlertDialog` | An alert dialog named by its heading, its body as its description. Its tick box is a check box, ticked or not, its detail as its description. Two files compared are groups named by what each is ("Already there, 4.1 MB, Today, 08:14"). Its answers are buttons. | As `Dialog`. It opens on itself, so Enter gives the `default_response`; with a destructive answer it opens on its close answer (Cancel), so Enter never does that by accident. Space ticks the box. |
| `ShortcutsDialog`, `ShortcutsSection`, `ShortcutsItem` | `AdwShortcutsDialog`, `AdwShortcutsSection`, `AdwShortcutsItem` | A modal dialog named by its title, holding a search field ("Search shortcuts"); each section a list named by its heading (a level 2 heading too), each row a list item named by what it does, its keys as its description ("Ctrl+Shift+N"). Close is a button. | It opens on its search field: typing filters every section. Escape empties the search, then closes. Tab goes between the field and Close. |
| `Toast`, `ToastOverlay`, `Toasts` | `AdwToast`, `AdwToastOverlay` | Told of each toast as it comes, without it taking the focus: a status (an alert, said at once, for a failure) named by its title, its detail as its description. Its buttons and Dismiss are buttons. | Its buttons and Dismiss are Tab stops. Enter and Space press them. |
| `PreferencesGroup` | `AdwPreferencesGroup` | A list named by its heading, and the heading as a level 2 heading, to jump between groups by. | None of its own. |
| `ActionRow` | `AdwActionRow`; `selected`, a `GtkListBoxRow` chosen in its list (filled grey) | Named by its title, its subtitle as its description. With `on_click` a button. Otherwise a list item, with its value. Selected when it is. | With `on_click`, a Tab stop that Enter and Space press. |
| `SwitchRow` | `AdwSwitchRow` | A switch named by its title, on or off, its subtitle as its description. | A Tab stop with `on_toggle`. Enter and Space turn it over (unless `keyboard(false)`). |
| `ColourRow` | None: GTK's `GtkColorDialogButton` opens a dialog; this keeps the choice in the row | A radio group named by its title, of radio buttons named by each colour's name, the last "A colour of your own". Its sliders, open, are sliders (Hue in degrees, Saturation and Lightness in percent). | Each swatch a Tab stop; Enter and Space choose it. |
| `SurfaceView` | `GtkGraphicsOffload` holding a `GtkPicture` | A picture named by its label. | None. |
| `ComboRow` | `AdwComboRow` | A combo box named by its title, its value what's chosen, saying whether its menu is open (`open`) and that it opens a list. | A Tab stop with `on_open`. Enter and Space open the menu (unless `keyboard(false)`). |
| `EntryRow`, `PasswordEntryRow` | `AdwEntryRow`, `AdwPasswordEntryRow` | A group named by its title (or subtitle) round the `TextInput` it holds, which is named so too, its error (or the Caps Lock warning) as its description, invalid while it has an error. A password row's eye is a toggle button, "Show password". | The field is a Tab stop (unless disabled), with the `TextInput`'s keys. A press anywhere on the field focuses it. The eye isn't a Tab stop. |
| `ButtonRow` | None: an `AdwActionRow` with a button at its end (libadwaita's `AdwButtonRow` is a row that's all button) | A list item named by its title. Its button says which row it's on, in its description. | The button's. |
| `Footnote` | None | Its link is the app's element. | The link's. |
| `PreferencesPage` | `AdwPreferencesPage` | Its groups. | Its groups'. |
| `PreferencesDialog`, `PageTab` | `AdwPreferencesDialog` | A modal dialog named by its title, holding a tab list (vertical down the side, horizontal along a sheet's foot) of its pages, each saying whether it's shown and its place among them, and a Close button. | As `Dialog`. Each page in the list is a Tab stop. With `on_page` and `keyboard` on, Enter and Space show it, and the arrows (Up and Down the side list, Left and Right along the tabs), Home and End move to another page and show it. A drag along its head moves the window (`{id}-header-drag`). |
| `AboutDialog` | `AdwAboutDialog` | A modal dialog named "About {name}". Its name, version, tagline and every page's words are read. Its rows (What's new, System details, Credits), Back, Copy and Close are buttons. | As `Dialog`. Enter and Space open a row's page. Alt+Left (or the mouse's back button) goes back. A drag along its head moves the window. |
| `ToolbarView` | `AdwToolbarView` | Nothing of its own: its bars and content, top to bottom. | None of its own. |
| `NavigationSplitView` | `AdwNavigationSplitView` | Nothing of its own: the sidebar's page, then the content's. Collapsed, the page shown, with Back a button named "Back". | Collapsed, as `NavigationView`'s: Back, Escape, Alt+Left and the mouse's back button go back to the sidebar. |
| `OverlaySplitView` | `AdwOverlaySplitView` | As `NavigationSplitView`. | Collapsed, as `NavigationView`'s: going back hides the sidebar. |
| `NavigationView`, `NavigationPage` | `AdwNavigationView`, `AdwNavigationPage` | The page's title as a heading (level 1), and Back as a button named "Back". | Back is a Tab stop that Enter and Space press. Alt+Left, the mouse's back button and Escape (`pop_on_escape`, unless a text field has the keyboard) go back; Alt+Right and the forward button go forward where the app has `on_forward`. |
| `ViewSwitcher`, `ViewSwitcherBar`, `InlineViewSwitcher` | `AdwViewSwitcher`, `AdwViewSwitcherBar`, `AdwInlineViewSwitcher` | A tab list named by its `label`, of tabs: each named by its label, saying whether it's shown, its place among them, its count as its description, and disabled when it is. | Each tab is a Tab stop. With `on_activate`, Left and Right move to the tab before or after (going round, passing disabled ones), Home and End to the first and last, and show it. Enter and Space show the focused tab. |
| `Sidebar`, `SidebarSection`, `SidebarItem` | `AdwSidebar`, `AdwSidebarSection`, `AdwSidebarItem` | A navigation landmark named by its `label`; a list per section named by its heading, which is a level 2 heading too; each row a list item named by its title, saying whether it's selected, its place in its section, its suffix as its description, and disabled when it is. | Each row is a Tab stop that Enter and Space choose. Up and Down move between rows, Home and End to the first and last, passing disabled ones. |
| `Clamp` | `AdwClamp` | Nothing: only its content. | None. |
| `ActionBar` | `GtkActionBar` | A toolbar named by its `label`, holding its buttons. | None of its own: each button is a Tab stop. |
| `PathBar`, `PathSegment` | None (Files' path bar) | A navigation landmark named by its `label` ("Location"), of buttons, one per folder; the folder shown says it's the current one and that it opens the location to type in. Editing, the app's `TextInput`. | Each folder is a Tab stop that Enter and Space press. Ctrl+L (`path_bar::bind_keys`) asks for the location field. |
| `MenuButton` | `GtkMenuButton`; `circular`, libadwaita's `.circular` | A button named by its label, that opens a menu (or a dialog, for a popover), and whether it's open (expanded), not a toggle button. | A Tab stop. Enter and Space open it, the menu's first item (in a menu of radio items, the chosen one) taking the focus. Escape closes what it opened and gives it the focus back. |
| `PopoverMenu`, `Menu`, `MenuItem` | `GtkPopoverMenu`, `GMenu` | A menu named by its `label` (a submenu by the item that opened it), of menu items: check and radio items as such, ticked or not; each with its place in the menu, its shortcut ("Ctrl+N"), its detail as its description, disabled when it is, and a submenu's opener saying it opens a menu. A section's heading is a label. A submenu's Back row is a menu item named "Back", the submenu's name its description. | Up and Down (going round, passing disabled items), Home and End, typing an item's first letters (one letter again steps on), Enter and Space choose, Right opens a submenu and Left goes back, Escape and Tab close it. The row the keyboard's on has the focus ring. |
| `SplitButton` | `AdwSplitButton` | Two buttons: the action, named by its label, and the arrow, named by its `menu_label`, that opens a menu and whether it's open. | Each half is a Tab stop that Enter and Space press. The arrow's menu as `PopoverMenu`'s. |
| `Popover` | `GtkPopover` | A dialog named by its `label`, holding what the app puts in it. | It takes the focus as it opens. Tab and Shift+Tab go round its controls. Escape closes it and gives the focus back. |
| `ContextMenuArea` | `GtkGestureClick` (secondary) and `GtkGestureLongPress` | Nothing of its own. | The Menu key or Shift+F10, with the focus inside it, asks for its menu, which opens with its first item focused. |
| `ShortcutLabel` | `GtkShortcutLabel` | With an id, a label named by its keys ("Ctrl+Shift+N"); without, drawn only (a menu item carries its shortcut itself). A word to do ("Ctrl+click") is read as written. | None. |
| `StatusPage` | `AdwStatusPage` | A group named by its title, its description as its description; the title a level 1 heading. | None of its own: what the app puts under it. |
| `Banner` | `AdwBanner` | A status named by its title, told politely as it comes (an alert, said at once, for an error), without taking the focus. Its button and Dismiss are buttons. | Its button and Dismiss are Tab stops that Enter and Space press. |
| `Tooltip` | `GtkTooltip` | A tooltip named by its words and shortcut ("Search, Ctrl+F"); its widget is described by it while it shows. | It shows when its widget takes the keyboard focus. Escape hides it until the focus and pointer leave, and goes on to do what it does there (closing a dialog, going back). |
| `Avatar` | `AdwAvatar` | An image named by the person and how they are ("juno, in game"); a `decorative` one isn't heard. | None. |
| `Badge`, `Tag` | libadwaita's `.pill` and `.tag` style classes | With an id, a label named by its count or words (`label` to say it otherwise; a sale is "40% off"); without, drawn only, for a row that carries it. `over_picture` draws a tag to read on a file's picture; it's heard the same. | None. |
| `StatusIndicator` | None (GNOME's apps draw a dot icon beside a label) | A label named by its words ("Online"); the dot isn't heard. | None. |
| `ProgressRow` | None: an `AdwActionRow` with a `GtkProgressBar` | A list item (a button with `on_activate`) named by its title, its detail as its description, holding a progress indicator named by the title: how far (0 to 100), "Paused" or "Failed" as its description, busy while indeterminate. | With `on_activate`, a Tab stop that Enter and Space press. Its icon actions are Tab stops, with tooltips. |
| `Entry` | `GtkEntry` | A text field named by its `label` (or placeholder), its error as its description and invalid while it has one. Disabled, it isn't heard. | A Tab stop unless disabled, with the `TextInput`'s keys. A press anywhere on the pill focuses it. |
| `PasswordEntry` | `GtkPasswordEntry` | A password field (dots as its value, even while shown) named by its label; "Caps Lock is on" as its description while it warns. The eye is a toggle button, "Show password", pressed while the password shows. | As `Entry`. The eye isn't a Tab stop (as GTK's isn't). |
| `SearchEntry`, `SearchBar` | `GtkSearchEntry`, `GtkSearchBar` | A search field named by its placeholder, its status ("2 games") as its description; a "Clear search" button while it holds text. The bar is only its entry and what's beside it. | The field is a Tab stop. Ctrl+F opens the bar, and from inside the field closes it (`search::find_closes`); typing over the view opens it (`search::typed`); Escape empties the field, then closes the bar (`search::escape`); emptied, Ctrl+Z brings the text back. A search run as it's typed waits for a pause of 150 ms (`SearchDelay`, GTK's `search-delay`), and runs at once when the field is emptied. |
| `CheckButton` | `GtkCheckButton` | A check box (a radio button, made with `radio`) named by its label, checked, unchecked or mixed, a radio with its place in its group, disabled when it is. `over_picture` draws it to read on a photo; it's heard the same. | A Tab stop unless disabled (a disabled radio in a group stays one). Space and Enter toggle a check and choose a radio. On a radio, the arrows move to the next or previous radio of its group, going round, never out of it. |
| `CheckRow`, `RadioRow` | `AdwActionRow` with a `GtkCheckButton` prefix | A check box (or radio button) named by its title, its subtitle as its description, a radio with its place in its group, disabled when it is. | The row is a Tab stop; Space and Enter toggle or choose it. On a radio row, the arrows move within its group, going round. |
| `LinkButton` | `GtkLinkButton` | A link named by its words, its URI as its value; disabled when it is. | A Tab stop. Enter and Space open it, through the OpenURI portal (or `on_click`). |
| `SpinButton`, `SpinRow` | `GtkSpinButton`, `AdwSpinRow` | A spin button named by its label (a row's title), with its number, least, most, step and page, the number in words ("20 MB/s") as its value, a row's subtitle as its description. Screen readers can step and set it. Its minus and plus are buttons, "Decrease" and "Increase", disabled at the limits. | The pill is a Tab stop. Up and Down a step, Page Up and Page Down a page, Home and End the limits; digits (and `.` and `-`) type a number, Enter, Tab or leaving set it, Escape leaves it; Enter on what isn't a number marks it invalid, in red, and leaving puts the value back. The wheel steps it once it has the keyboard. The minus and plus aren't Tab stops. |
| `Scale` | `GtkScale` | A slider named by its label, horizontal, with its number, least, most, step and page, the number in words ("62%") as its value. Screen readers can step and set it. | A Tab stop. Left and Down a step less, Right and Up a step more, Page Up and Page Down a page, Home and End the limits. |
| `ExpanderRow` | `AdwExpanderRow` | Its header a button named by its title, its subtitle as its description, saying whether it's expanded (disabled while its switch is off); its switch a switch named by the title. Its rows while open. | The header and the switch are Tab stops. Enter and Space open and close it, or turn the switch over. |
| `ScrolledWindow`, `ScrollBar` | `GtkScrolledWindow` and its overlay scrollbar | Only its content: the bar is drawn, not spoken. | The keyboard scrolls it by moving through its content (a list's cursor, a field's Tab). Content with nothing to move to is given `keyboard(&focus)`: the area is then a Tab stop that the arrows, Page Up and Page Down (and Space), Home and End scroll, an arrow at an end going on. |
| `ListView` | `GtkListView` | A list named by its `label` (multiselectable in a multiple selection), its current item the one the keyboard is on (the active descendant); each row a list item named by the app, saying whether it's selected (`selected`) and its place in the list. | The view is a Tab stop with `focus`. Up and Down, Home and End, Page Up and Page Down move and select; Shift extends from the anchor, Ctrl moves alone, Ctrl+Space toggles, Ctrl+A selects all, Escape none (with nothing selected, as the app says with `has_selection`, Escape goes on: back, or closing a dialog), Enter activates; typing a name's first letters goes to it. Without `on_select`, the keys it would select with go on. |
| `GridView` | `GtkGridView` | A grid named by its `label`, with its row and column counts, of rows of grid cells, each named by the app with its row and column, saying whether it's selected; its current cell the one the keyboard is on. | As `ListView`, Left and Right moving by item and Up and Down by row. |
| `ColumnView`, `ColumnViewHeader` | `GtkColumnView` | A table named by its `label`, its header a row of column headers (the sorted one saying which way), each row a row named by the app, saying whether it's selected, holding a cell per column. | The rows as `ListView`'s. Each sortable title is a Tab stop that Enter and Space sort by. |
| `DragIcon`, `DropZone`, `drop_highlight` | GTK's drag icon and drop target highlight | Nothing: dragging is the pointer's. | None: the keyboard moves things with cut and paste. |
| `Scrim` | None (part of `AdwDialog`) | Nothing: it only dims. | None. |
| `window::round_button`, `window_button`, `close_button` | `GtkWindowControls`' buttons | A button named for what it does. | A Tab stop. Enter and Space press it. |

The foundations, which aren't widgets of their own: `style` (the design
tokens and the `Style` palette), `desktop` (what's read from the desktop),
`motion` (durations, easing, springs and fades), `press` (hover and press
fills), `focus` (the focus ring) and `icons`.

The `Style` palette is a global (`cx.global::<Style>()`). A view's helpers
that only draw, with no `cx`, read the same palette with `Style::current()`
(or `Style::with_current(|style| ...)`, without a copy), on the thread the
windows draw on. It follows the global from the first `Style::install`,
which `skaera::widgets::init` makes; an app that builds its palette itself
installs it with `style.install(cx)` rather than `cx.set_global(style)`.

## Structure and navigation

`skaera::widgets::navigation` holds group a: the widgets a window is laid
out with and moved about in. `examples/navigation.rs` builds a window from
all of them, and narrows to a phone's width.

- **Breakpoints** (`navigation::breakpoints`). Skaera lays out in one pass,
  so a widget can't see its own width before it's drawn: the app reads the
  room it has (`breakpoints::available_width(window)`, the window less a
  floating frame's shadow) and tells each widget how to lay out.
  `Layout::of(width)` is `Phone` up to 412 points, `Narrow` below 600 and
  `Wide` from there; `Layout::collapsed()` is what a split view's
  `collapsed` takes, and `switcher_at_foot(width)` (below 550) what a
  `ViewSwitcherBar`'s `reveal` takes.
- **`ToolbarView`**: bars along the top and foot round the content. Given
  the content's scroll (`scroll`), the top bar casts a soft shadow over
  content scrolled under it, and the bottom bars one while there's more
  beneath. `frosted(true)` is only for a view already on blur (Skiff's game
  page over its art): the content runs on under the top bars, which blur
  it, and keeps its own room for them at its top. Content that doesn't
  scroll by one `ScrollHandle` the view can watch gives each edge its own
  source (`top_shadow`, `bottom_shadow`: an `EdgeShadow::Scroll`, or an
  `EdgeShadow::Strength` the app works out and eases itself), drawn along
  that edge of the content even where the view has no bar of its own there
  (a page under a header outside it, a folder running past the window's
  foot). `content_top` drops the top shadow below a strip the content keeps
  fixed at its top (a list's column titles); `shadow_colour` and
  `shadow_inset` are for an app whose look has its own (Aera's darker edge,
  kept a point clear of the window's outline). Each shadow is the same
  14-point feather (`SHADOW_HEIGHT`), `{id}-top-shadow` and
  `{id}-bottom-shadow`. Apps never place shadows of their own
  (`window::header_shadow` and `footer_shadow` are the low-level pieces).
  `PreferencesDialog` is a toolbar view: its page's header on top and, as
  a sheet, its tabs along the foot, both casting the standard shadows from
  its `scroll`.
- **`NavigationSplitView` and `OverlaySplitView`**: the sidebar runs the
  window's full height, flush with its edge, set apart from the content by
  the sidebar colour alone, with no line between them (`divider` adds one
  where both sides share a colour, such as over art). It's never a floating card, nor a
  panel over the content on a scrim. Collapsed (below the breakpoint), the
  view is a navigation view of two pages: a `NavigationSplitView` starts on
  the sidebar, full screen, and choosing in it (`show_content(true)`)
  pushes the content over it with Back in its header (`on_show_sidebar`);
  an `OverlaySplitView` starts on the content and pushes the sidebar
  (`show_sidebar`, `on_close_sidebar`). On a desktop an `OverlaySplitView`'s
  sidebar can be hidden, and fades in when shown; it can sit at the end
  (`sidebar_position`). The header bars of the two panes share the window
  buttons: GNOME's start buttons in the sidebar's, its end buttons in the
  content's.
- **`NavigationView` and `NavigationPage`**: the app keeps its stack and
  hands the view the page on top and its `depth`. A deeper page slides in
  from the end over the one before (which drifts back and dims), a
  shallower one is uncovered, another at the same depth fades in. The page
  left is drawn only when the app hands it over (`leaving`); an app that
  times the move itself passes `transition`. With animations off, pages
  change at once. A page's header has its title centred and Back, an icon
  alone, at its start; a page with a header of its own (`header`) puts Back
  in it with `navigation::back_button`. For an app whose keyboard focus
  sits above the view, `navigation::is_back_key` and `is_forward_key` say
  which keys to pass on.
- **The view switchers**: each tab is its icon and label in a pill, the
  one shown filled in place (a choice made fades in where it is; nothing
  slides between tabs), a count as a neutral `Badge` after its label.
  `ViewSwitcher` goes in a header, `ViewSwitcherBar` along the foot on
  narrow windows (`reveal`; a tab with an icon has it over a smaller
  label there, as libadwaita's bar on a phone, so many tabs share the
  width), and `InlineViewSwitcher`, in a rounded track,
  inside a page.
- **`Sidebar`**: sections of rows under headings, each row an icon, a
  title and a suffix (a count or a note) or something of the app's at its
  end (`end`, a badge). The row you're on is filled grey, the fill fading
  between rows as you choose (no slide, no spring). `footer_section` keeps
  sections at the foot while everything fits, with `footer` above them.
  A row's `count` is a neutral `Badge`, and its description.
  The sidebar is its rows; the app scrolls it.
- **`Clamp`**: a centred column at most `maximum_size` wide (600). Given
  its room (`within`), it tightens as libadwaita's does from
  `tightening_threshold` (400).
- **`PathBar`**: the folders on the way in one rounded track, the last the
  folder shown. A folder on the way opens it (`on_activate`); the folder
  shown, the track beside the folders, or Ctrl+L asks for the location
  field (`on_edit`), which the app makes and hands back (`editing`). A
  folder a drag would drop into shows an accent ring and tint
  (`drop_target`). Too long, the path keeps its end in view and fades out
  where it's cut.
- **`ActionBar`**: GTK's action bar, in Skaera's look a floating pill on
  the raised surface with its edge and a soft shadow, holding the actions
  on what's chosen (Aera's Copy, Cut and Trash in selection mode). The app
  places it near the window's foot and times its coming and going.

Each takes a `build_with` hook (`Sidebar`, the switchers, `PathBar`) or a
`focus_ring` (the split and navigation views) for the window's focus ring,
as the other widgets do.

A window whose controls are plain Tab stops, rather than each taking the
ring through `ring.control`, can have the ring follow whatever has the
focus: `ring.follow_focus(true)`. The core records where the focused tab
stop was painted (`Window::focused_tab_stop`), and the ring draws round it
at its corners.

## Menus and popovers

`skaera::widgets::menu` holds group b: what opens from a widget, or at
the pointer. `examples/menus.rs` has every one of them.

- **The model** (`Menu`, `MenuItem`), as GTK's `GMenu`: items, each with
  an icon, a shortcut (`"ctrl-n"` or `"Ctrl+N"`, drawn as key caps; the
  app's keys bind it, not the menu), a quieter detail beside its label, a `subtitle` under it (a second
  line saying what an action does, "Steam deletes its files": the item
  grows to hold it, and screen readers hear it as the description), a kind (plain,
  `check` or `radio`), and disabled, destructive (red) or default (bold);
  `section(label, menu)` sets items apart between separators, under a
  heading if it has one; `submenu(item, menu)` opens `menu` in the menu's
  place. Each item's `on_activate` runs once the menu has closed, in the
  window the menu was opened from.
- **`PopoverMenu`**: the menu in a popover, drawn in the window. The app
  says whether it's open, where it opens from (`anchor(bounds)` a widget,
  or `at(point)`), and what closing does (`on_close`); it draws it every
  frame, open or not, so it fades out and gives the focus back. Rows are
  34-point pills (44 to touch), lit grey in place under the pointer or the
  keyboard, never sliding; a menu opened under a still pointer lights
  nothing until the pointer moves. A submenu slides in in the menu's
  place, with a Back row at its top, as libadwaita's do; the menu keeps
  its width (its widest row at any level, 200 to 420 points).
  Its surface follows the rule below: solid, a step above the page, or
  frosted over a view that already blurs.
- **Native popups**: `PopoverMenu::open_popup` opens the same menu in an
  `xdg_popup` the compositor places and which can pass the window's edge:
  for context menus. The popup is as wide as the menu's widest row and as
  tall as the level shown: opening or leaving a submenu resizes it
  (`Window::resize`, which places a popup again at its new size with
  `xdg_popup.reposition`), so there's no empty room under a shorter
  level. The test platform opens no popups, so the tests check the size
  each level asks for. It needs the press or key that asked for it, so it's
  opened from that handler; where it can't open (a test, no such input),
  it fails and the app draws the menu in the window. A popup can't blur,
  and appears and goes at once, as GNOME's menus do. `MenuPopup::find`
  gives the open one, for an app or test to close (`dismiss`) or choose
  in (`choose`).
- **`MenuButton`**: an icon alone (libadwaita's `open-menu`) or a label
  with a chevron, opening a `Menu` or a `Popover`. It keeps whether it's
  open itself, or the app does (`open`, `on_toggle`). Open, it keeps its
  fill.
- **`SplitButton`**: one pill, a hairline between the action and the
  arrow that opens its menu; `primary(true)` puts it in the accent.
- **`Popover`**: a card opened from a widget (Skiff's account card): solid,
  rounder than a menu, holding what the app puts in it. It's placed by
  its height as last drawn (a guess the first frame, put right the next).
- **`ContextMenuArea`**: wraps what a context menu is for, and asks the
  app to open one at the pointer on a right click, near its start on the
  Menu key or Shift+F10 (`keyboard` set, so the menu's first item has the
  focus), or on a long press where the app turns that on (`long_press`,
  for touch: holding the mouse still is how a drag begins).
- **Placement** (`menu::placement`): a popover drops just below what it
  opens from, `GAP` (4 points) away, with no arrow; above when there's no
  room below; on the side with more room, scrolling, when it fits
  neither. Along it as `Align` says (a header's end by default, the
  pointer's start for a context menu), flipped to the other edge where it
  would leave the window, then shifted in, at least `MARGIN` (8) from the
  window's edge (a floating window's shadow left out). At a phone's
  width it narrows to fit; it never becomes a bottom sheet, as
  libadwaita's popovers don't.

**One surface rule**, as for the header bar: menus and popovers are
solid by default, and frosted only over a view that already blurs what's
behind it (Skiff's game page over its art). The rule is decided in one
place, the palette: a view with blur draws in `style.over_blur()`
(`Style::blurred`), and every `PopoverMenu`, `MenuButton`'s menu and
`Popover` given that palette (`palette`, or the window's `Style`) is
frosted; there's no per-menu switch. A native popup is always solid, as
it can't blur.

Open, a popover takes the keyboard focus. Escape, a press or the wheel
anywhere outside it closes it, and the press does nothing else; the focus
goes back to what had it (the button). Every unmodified key is the menu's
while it's open. With animations off it comes and goes at once.

## Feedback and identity

`skaera::widgets::feedback` holds group c: what says how things stand,
and who someone is. `examples/feedback.rs` has every one of them.

- **`StatusPage`**: a large plain icon (muted), a title that's a name
  ("Folder Is Empty"), a line saying what to do next, and whatever the
  app puts under it, centred, filling its parent. `compact(true)` is
  smaller and as tall as its content, for part of a page; `narrow(true)`
  tightens its edges at a phone's width.
- **`Banner`**: a floating pill on the surface, inset `banner::INSET` (16)
  from the page's edges, under the header bar: an icon by its kind (info
  in the accent, warning yellow, error red), its title, an optional
  button (`button`, `primary_button`) and Dismiss (`on_dismiss`). The app
  says whether it's `revealed`; it grows and fades in and out of its
  place (at once with animations off). `narrow(true)` puts its buttons
  under its words.
- **`Tooltip`**: on the menu surface, just below its widget
  (`tooltip::GAP`, 6 points; placed by `menu::placement`, above where
  there's no room), never over the pointer. It shows after the pointer
  rests `tooltip::DELAY` (500 ms, GTK's), at once while another is showing
  or went within `tooltip::BROWSE`, and at once on keyboard focus. A press
  on its widget or Escape hides it until the pointer and focus leave.
  `Button::tooltip` gives an icon button one; `Tooltip::attach` any
  positioned element with an id. Only for icon-only buttons and words cut
  short: never a label that shows, never a link.
- **`Avatar`**: a picture through `img()` (so decoded at its size, in a
  sandboxed worker for a file), fading in over the initials, which show
  while it loads or if it can't. Initials are up to two letters on one of
  the muted accents, picked from the name (or `colour_key`, an account's
  id) so a person keeps one colour. `presence` puts a dot in the corner,
  cut out of the colour behind (`cutout`): online green, away yellow, do
  not disturb red, in game the accent; offline has no dot and is dimmed.
  The status is in its accessible name too, never told by colour alone.
- **`Badge`**: a count in a neutral pill (never the accent), "99+" past 99;
  `on_fill` when it sits on a chosen fill. The view switchers and the
  sidebar draw their counts with it.
- **`Tag`**: a word or two in a tinted pill, by `TagTone`: neutral, the
  accent (`Tag::sale`, beside a price), success, warning, error.
  `Tag::file_type` tints by extension (`TagTone::for_extension`). Tags sit
  beside text, never on a game's cover. A file's type can sit on its
  picture: `over_picture(colour)` is a dark tint of the type's colour under
  light words (`badge::PICTURE_TEXT`), the same in both themes, its fill a
  whole number of pixels wide in its exact place, so it moves smoothly
  with a picture a press scales.
- **`StatusIndicator`**: how something stands as a dot (`status_indicator::DOT`,
  8 points) before its words: `presence` colours it as an avatar's (muted
  offline), or `colour` any tone. The words are always there: the colour
  only sorts what they say. A new colour fades in over `motion::QUICK` (at
  once with animations off). `status_dot` is the dot alone, for a control
  whose label carries the words: `Button::indicator` and
  `MenuButton::indicator` put it before their label (Skiff's status
  button).
- **`ProgressRow`**: a row for a boxed list (`PreferencesGroup`): an
  optional prefix (art, an icon), its title with its detail beside it
  (under it with `narrow`), a thin bar under the words, and what goes at
  its end (`suffix`, or `icon_action`: a round icon button with a
  tooltip). Running fills the bar with the accent; paused greys it;
  indeterminate sweeps a sliver (still with animations off); failed turns
  bar and detail red; done drops the bar and ticks the detail in green.

Two more say how things stand, beside the module:

- **`Button::progress(Option<f32>)`**: a button whose fill grows from its
  start to its end under its label as its work goes (the accent at 55% on
  a neutral button), gliding to each new figure over `progress::GLIDE`; a
  `None` sweeps a sliver across (`progress::sweep_fill`), still a third of
  the way in with animations off. The label is the app's ("Downloading
  42%"), the press its own (Skiff's game page opens Downloads). It doesn't
  spring, so fill and progress stay together.
- **`LevelBar`** (`level_bar`), as GTK's: a thin rounded track of parts,
  each a `LevelSegment` with its share and a `LevelTone` (neutral, the
  accent, success, warning, error, or the app's colour), one after another
  from the start, cut off at the end. Each part glides to a new share
  (at once with animations off); in high contrast a sliver of track sets
  them apart. Skiff's install dialog shows each drive's used space and the
  game's share with it.

The core gives screen readers the tooltip relation: an element's
`aria_described_by(child)` names a descendant (reached through elements
without ids) that describes it, dropped while that isn't drawn, and
`aria_hidden` keeps something fading out from being read.

## Inputs

`skaera::widgets::input` holds group d: what's typed, chosen and set.
`examples/inputs.rs` has every one of them, and narrows to a phone's width.

- **`ColourRow`** (in `preferences`): a colour setting as a row, its
  swatches round at its end, the chosen one ringed in the accent; the
  last is a colour of your own, opening hue, saturation and lightness
  `Scale`s under the row (the app keeps whether they're open,
  `custom_open` and `on_custom`). A colour matching no swatch shows in
  that last one, ringed.
- **`SurfaceView`** (`skaera::widgets::surface_view`): a live frame from
  another process (a wallpaper engine, a video decoder), shared as a
  dma-buf and drawn without copying, placed by `Fit::Fit` (all of it,
  bars where the shapes differ) or `Fit::Fill` (covering the view,
  cropped); `surface_view::placed` is the arithmetic. It's the app's
  content, not a control: mark it so for the nothing-custom check.
- **Fields** (`Entry`, `PasswordEntry`, `SearchEntry`, and the rows
  `EntryRow` and `PasswordEntryRow`): the app's `TextInput`, which it keeps
  and hears as before, in a filled pill (36 points, 40 to touch;
  `entry::FIELD_PADDING` at its ends), lit under the pointer, with its
  label above it in small semibold type. An error rings the pill in red
  with its message under it; a warning (Caps Lock) is a line in yellow.
  The entry names the field for screen readers and makes it a Tab stop,
  as it's drawn. `disabled` fades it and takes it out of the Tab order;
  `passive` draws it at full strength taking nothing, for a field fading
  out after closing. A password entry's eye shows the password as it is
  (`TextInput::set_revealed`); it still can't be copied.
- **Search**: a `SearchBar` slides down under the header (56 points; at
  once with animations off) holding a `SearchEntry`, a search icon before
  the text and a Clear button after it while it holds text. The app keeps
  whether it's open, and wires three helpers to its keys: `search::typed`
  (the text a key press starts a search with: a plain printable key while
  the keyboard isn't in a field, checked by the `TextInput` key context),
  `search::find_closes` (Ctrl+F closes search only from inside its field)
  and `search::escape` (Escape empties the field, then says to close). An
  app timing the slide itself drives the bar with `progress`.
- **Checks and radios**: `CheckButton` is a 20-point rounded square
  (6-point corners), or a circle for a radio (`CheckButton::radio`, its
  place in its group from `group`); unchecked, the plain fill with an edge;
  checked, the accent with a white tick (a dash, mixed) or dot. A change
  fades in place, and a press shrinks it a little. `CheckRow` and
  `RadioRow` are rows whose whole width toggles, lit under the pointer;
  `prefix`, `detail` (under the title: a drive's room) and `suffix` add to
  them, and `inset` draws one as a rounded pill outside a group's card.
- **`LinkButton`**: words in the accent, underlined under the pointer, with
  an arrow when it leaves the app. It opens through `App::open_url`, which
  goes to the desktop's OpenURI portal: the toolkit starts no `xdg-open`
  or browser itself (`open_with_system` and `reveal_path` use the portal
  too). `on_click` makes an in-app link.
- **Numbers**: an `Adjustment` (value, limits, step, page, decimal places)
  drives `SpinButton`, `SpinRow` and `Scale`. A spin button is a pill:
  minus and plus either side of the number, flat circles faded at the
  limits. A `Scale` is a fat pill with no knob, the accent filling it as
  far as its value; a press sets it there and a drag carries on, a bubble
  over the fill's end saying the value while it lasts; `mark` puts ticks
  and words under it.
- **`ExpanderRow`**: a row whose header opens it to more rows, which slide
  open as their height grows (at once with animations off), on the pane
  colour. With `switch`, the rows take part only while it's on.
- **Circular buttons** (`Button::circular`): a flat circle as high as its
  size (34, 36 or 40 points) holding an icon, filled under the pointer; its
  label is its tooltip.

Choices fill in place: nothing slides between them. Fields, scales and
rows take the width they're given, so they work at a phone's width.

## Collections

`skaera::widgets::collections` holds group e: what shows many things.
`examples/collections.rs` has 800 files as a grid, a list and a column
view, 300 covers in a page that scrolls as a whole, and drag and drop.

- **The current item** (`Item::current`): one item marked as current
  apart from what's selected (the wallpaper on the desktop, the song
  playing), with a thin accent ring just outside its corners, inside
  where the focus ring goes. Only words say what current means, so the
  app gives them as the item's `description` too.
- **`ScrolledWindow`**: content scrolling under an overlay `ScrollBar`,
  with a soft shadow along an edge content has scrolled past (the top once
  it's scrolled down, the foot while there's more below; `shadows` turns
  them off under a `ToolbarView` that casts its own). It holds children,
  or a `ListView` or `GridView` that scrolls itself through the same handle
  (`list`). The scrolling is the core's: a mouse wheel's notch glides in
  over a few frames, a touchpad moves at once, and a touchpad's fingers
  lifting mid-swipe fling it on, slowing to a stop (kinetic scrolling,
  from the Wayland `axis_stop` event); a press stops a fling.
  `ScrollHandle::glide_by` and `glide_to` ease it from code
  (`collections::reveal` brings a stretch into view that way, as the
  keyboard does). With animations off every move is at once.
- **`ScrollBar`**: thin (4 points) while its area scrolls, fading a moment
  after; under the pointer or dragged it widens (8 points) over a faint
  track, and lingers when the pointer leaves, as GNOME's does. Dragging the
  thumb scrolls (Escape lets go of it, where it is); a press on the track
  takes the area there, gliding. It
  takes no room, and nothing shows when everything fits. What it scrolls
  is anything `Scrolled`: a `ScrollHandle`, a uniform list's handle, or
  something scrolled elsewhere that reports where it is (Skiff's store,
  scrolled in Chromium), whose thumb glides to each report.
  `autoscroll_speed` is how fast a rubber band or a drag held at an edge
  scrolls. Merged from Skiff's `scrollbar.rs` and Aera's `scrollbar.rs`
  and `scrolling.rs`.
- **`ListView`, `GridView`, `ColumnView`**: windowed, so only the rows in
  view are built, and the pictures of the rest aren't asked of the image
  loader (those scrolled away are cancelled before they're decoded:
  `docs/images.md`). A view scrolls itself (`Windowing::Own`, a
  `UniformListScrollHandle` the app keeps, every row the same height), or
  sits in a page that scrolls as a whole (`Windowing::in_page`, its rows
  built in chunks near the screen by `LazyRows`, which also windows plain
  long lists in a page: Skiff's achievements, friends and chat). Each item
  is an `Item` the app draws, with its name for screen readers, and
  whether it's `selected` (filled grey, in place: nothing slides between
  items), `dimmed` (cut) or a `drop_target`. Each item is one element of
  the view's own (and a grid's row another), painting its fill under the
  app's content, with no state of its own between frames: the pointer, a
  press and the fills' fades are kept once for the whole view. An item
  drawn as divs (a lane, the item, a canvas for its fill, a box round its
  content) made each key 15% slower in Aera's folder of 50,000 files,
  where the window is drawn again each key. `fill(None)` is for items that
  draw their own look: a library cover lifts under the pointer
  (`collections::lift`) and carries no buttons or marks. A `GridLayout`
  says where a grid's items go: `fixed`, `spread_gaps` (the room to spare
  shared between the gaps, so the grid meets its padding: Skiff's
  library) or `spread_lanes` (shared between the lanes, each item in its
  lane's middle: Aera's files), down to one across at a phone's width.
  `ColumnView` adds a header (`ColumnViewHeader`, usable alone): plain
  labels, the sorted one with an arrow; a press sorts by a column and on
  the sorted one reverses it (`on_sort`; the app sorts). Columns are a set
  width or fill what's left, and don't resize: an app hides the ones a
  narrow window has no room for.
- **Selection** (`collections::selection`): a view turns presses, keys and
  rubber bands into a `SelectionChange` the app applies, to a `Selection`
  (keyed by the app's own keys, so it survives sorting) or to its own set
  (Aera keeps names with inodes). `SelectionMode` is none (the cursor
  moves, items only activate: Skiff's library), single, or multiple, where
  a drag on empty space draws a rubber band (an accent tint and edge) that
  selects what it touches (no further than what's in view), scrolling the
  view while held near an edge; Escape lets go of it, back to what was
  selected before. A press on empty space starts a band over nothing, so
  selects nothing (with Ctrl or Shift, keeps what's there). `band_margin`
  lets a band start and reach into a pane's padding round the view
  (Aera's, to the pane's edges, as Files'). A plain press on an item
  already selected waits for the release, so a drag carries the whole
  selection. A double click activates, or a single one with
  `single_click_activate`; Enter activates, once however long it's held.
  `TypeAhead` and `find_typed` go to an item by its first letters, one
  letter again stepping on. During a drag, Escape is the drag's.
- **Who answers what**: a view answers presses on its items, the
  keyboard (with `focus`), type-ahead (with `names`) and the rubber band.
  `item_presses(false)` leaves presses to the app's items (Aera's tiles,
  which tap, hold and drag) while the view keeps the keys, type-ahead and
  the band (which starts only on empty space), and the fill still lights
  and presses; `keys(false)` leaves the keys to the app (Aera's search
  results, whose keys work from the search field too) while the view
  keeps the focus. Either way the view holds the focus, so screen readers
  hear the item the keyboard is on (`cursor`) as its active descendant.
  An app that gives a key its own meaning takes it first, in the capture
  phase: Aera's Space previews, where the view would select.
- **Drag and drop** (`collections::dnd`), on the core's `on_drag`,
  `drag_over`, `on_drop` and `ExternalPaths`: `DragIcon` follows the
  pointer, the item as a card with up to two more peeking out behind it,
  their count in an accent pill on its corner, a green "+" while a drop
  would copy, and what a drop will do in a pill under it ("Move to
  Trips"). `drop_highlight` rings what a drop would land in (a folder, a
  sidebar place, a queue row) in the accent with an accent tint, and
  `DropTarget` times it fading in and out and bounces a target as it takes
  a drop. `DropZone` is a whole view as a target: a dashed accent edge and
  what a drop does in the middle. `landing` and `gather` place a stack
  flying into its target, and the other chosen items flying into the
  stack.
- **Spring-loaded folders** (`collections::spring`): a drag resting on a
  folder (a tile, a sidebar place) opens it, as Files' do. `spring_fill`
  draws the countdown: the selection's grey rising from its foot as the
  drag waits, then blinking a brighter grey (`spring_colour`) before the
  folder opens. The app times it.
- **Views in a page drawn by the app**: a view in a page that scrolls as a
  whole (`Windowing::in_page`) builds its rows as it's built, so an app
  whose items reach back into its own state (Aera's Recent) builds the
  views in an element of its own (`RenderOnce`), drawn once the app's view
  has finished drawing.
- **Checks over pictures**: `CheckButton::over_picture` is a circle with a
  white ring, barely filled, and a soft shadow, so it reads on a light
  photo and a dark one; checked, the accent with a white tick. It's for
  selection mode on a file's tile (`size`: 22 on a tile, 18 on a list
  row), replacing Aera's own circles.

The core gives screen readers a list's current item without moving the
focus off the list: `aria_active_descendant(path)` names the item (by the
ids on the way to it), dropped while it isn't drawn. `aria_multiselectable`
and `aria_sort` say the rest.

## Dialogs

`skaera::widgets::dialog` holds group f: what asks, and what's shown over
the window. `examples/dialogs.rs` has a form, a destructive alert, a file
conflict and the shortcuts dialog, and narrows to a phone's width.

- **`Dialog`**: a card over the window dimmed by a `Scrim`, in the page's
  own dark colour with its outline. Given a `title` it has a header bar of
  its own, as libadwaita's dialogs do: the title in the middle, a form's
  Cancel (`cancel`, flat) at its start and its action (`action`, with a
  `ResponseAppearance`) at its end, faded and taking nothing until
  `action_enabled`, a spinner while `action_busy`; or a close button
  (`close_button`); or what the app puts there (`header_start`,
  `header_end`). The header moves the window, as a header bar does. Its
  content goes under the header with room round it. `content_width` and
  `content_height` say how big it wants to be (420 points wide without),
  never more than the window has room for.
- **Bottom sheets**: at a phone's width (`breakpoints::Layout::Phone`) a
  dialog is a sheet across the window, rising from its foot with a handle
  on top, as libadwaita's `AdwDialog` is; `sheet(bool)` says otherwise. An
  alert stays a card in the middle, its answers stacked full width.
- **`AlertDialog`**: an optional icon in a round tint, a heading and what it
  means, centred; then, as the app needs, two files compared side by side
  (`compare`, each a `ComparedFile`: its picture or icon, what it is, its
  size and date, the newer on the accent's tint; stacked on a phone), a
  tick box (`choice`) and anything of the app's (`extra_child`). Its
  answers share the width along its foot. Each has a `ResponseAppearance`:
  default, suggested (the accent) or destructive (tinted red, its words in
  red: never a solid red button). An alert with a destructive answer opens
  with the keyboard on its close answer (`close_response`, or the first
  plain one), so Enter can't do what can't be taken back by accident.
- **`ShortcutsDialog`**: the app's keyboard shortcuts, from a model it
  fills from its own bindings: `ShortcutsSection`s (grouped as its menus
  are) of `ShortcutsItem`s, each what it does and its keys, with other ways
  to do it (`or`). Keys are `ShortcutLabel` key caps; a word in lower case
  ("Ctrl+click", "start typing") is drawn as words. A search field filters
  every section as it's typed; sections sit in two columns, one in a
  narrow window or on a phone, where it's a sheet. Rows fill in place under
  the pointer. Apps open it from their main menu and with Ctrl+?.

**The surface rule**, as for menus: a dialog is solid, and frosted only
over a view that already blurs, which its palette says (`Style::blurred`,
from `Style::over_blur`). There's no per-dialog switch;
`dialog::content_palette` is the palette for what an app puts in one.

**Window moves**: a drag that starts on a header's control moves the window
and clicks nothing as it's let go: `Window::start_window_move` marks the
press spent (`Window::press_moved_window`), so no element takes the release
as a click, whichever compositor hands it back. Apps keep no drag state of
their own.

With reduced motion a dialog comes and goes at once (its `Phase` from a
`motion::Presence`).

## Renamed for libadwaita

| Was | Now |
| --- | --- |
| `SegmentedControl` (module `segmented`) | `ToggleGroup` (module `toggle_group`) |
| `SegmentedControl::option(id, label)` | `ToggleGroup::toggle(Toggle::new(name, label))` |
| `SegmentedControl::selected(index)` | `ToggleGroup::active(index)` |
| `SegmentedControl::on_select(..)` | `ToggleGroup::on_activate(..)` |
| `progress::spinner(id, size, colour)` | `Spinner::new(id, size, colour)` |
| `AlertDialog::response(id, label, ButtonRole::..)` | `AlertDialog::response(id, label, ResponseAppearance::..)` |
| `Dialog::frosted(bool)`, `AlertDialog::frosted`, `AboutDialog::frosted` | The palette: `palette(&style.over_blur())` |

The rest already had libadwaita's or GTK's names. `TextInput` keeps its
name, as `Text` is the core's text element (GTK's `GtkText`); the framed
`Entry` holds one.

## The focus ring

Each window has one `focus::Ring`, drawn last, over everything. A widget's
focusable parts take a ring from the app:

- round what `build` returns (`ring.control(button, id, radius, cx)`);
- through `build_with` (`ToggleGroup`, `ButtonRow`) or a `wrap`
  (`PreferencesDialog::build_body_with`, `AboutDialog::build_body_with`);
- or, for the widgets that draw their own controls as elements,
  `focus_ring(&ring)` (`Dialog`, `AlertDialog`, `ShortcutsDialog`,
  `ToastOverlay`, `HeaderBar`, `PreferencesDialog`, `AboutDialog`).

The app shows it only while the keyboard is in use: `ring.overlay(keyboard,
animations)`, with `keyboard` set on a key press and cleared on a pointer
press. `examples/controls.rs` does all of this.

## The desktop's settings

`widgets::init` takes them as read before the first window
(`Desktop::read`: one `ReadAll` from the portal, waiting at most 250 ms;
`Desktop::request` starts it on a thread of its own, for an app to ask
early and `wait` for it once its window's about to open) and
`desktop::follow` keeps to them, through one portal proxy and one stream
of its changes:

- **Reduced motion** (`org.gnome.desktop.interface enable-animations` off):
  every widget's motion happens at once (`motion::animate`), and a spinner
  stands still.
- **Large Text** (`org.gnome.desktop.interface text-scaling-factor`): the
  widgets' type scales by it. They size text with `text::BODY.px()` and
  `.line_px()`, not the bare constants.
- **High Contrast** (the portal's `org.freedesktop.appearance contrast`, or
  `org.gnome.desktop.a11y.interface high-contrast` where the portal hasn't
  it): the `Style` global becomes its high-contrast palette
  (`Style::with_high_contrast`). Secondary text reads nearly as strong as
  text (7:1 or more), lines and edges are at half the text colour (3:1 or
  more), chosen fills are stronger, controls on a fill get an outline, and
  nothing is translucent.

`SKAERA_NO_A11Y` stays the switch for testing without the accessibility
tree: an app that sees it builds its `Application` with `.inaccessible()`.

## Testing

`VisualTestContext::a11y_tree()` gives a test window's whole tree as a screen
reader has it, and `a11y_focused()` the node with the keyboard focus. Each
widget's tests check its nodes (role, name, value, states, place in its set)
and its keyboard path. Skaera's tests send only the press of a key
(`simulate_keystrokes`), while a focused control acts on Enter or Space as
it's let go: the widgets' tests use `a11y_tests::press`, which sends both.
