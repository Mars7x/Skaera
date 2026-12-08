# Widgets

`skaero-widgets` (`skaero::widgets` to apps) is the widget set Skiff and
Aera share. Widgets are named as libadwaita and GTK name theirs, drawn in
Skaero's own look. Each one is reachable by screen readers, through the
AccessKit tree the core builds (`docs/architecture.md`), and works from the
keyboard.

## The widgets

| Widget | libadwaita / GTK | Screen readers hear | Keys |
| --- | --- | --- | --- |
| `Button` | `GtkButton`, `GtkToggleButton`, `GtkMenuButton` | A button named by its label (an icon button by its `label`). Told `chosen`, a toggle button, pressed or not. Busy while its spinner turns, disabled when it is, opening a menu when it has a chevron. | A Tab stop unless disabled or `spoken_for`. Enter and Space press it. |
| `Switch` | `GtkSwitch` | A switch named by its `label`, on or off. Without `on_toggle` it's drawn for a row that speaks for it. | A Tab stop with `on_toggle`. Enter and Space turn it over. |
| `ToggleGroup`, `Toggle` | `AdwToggleGroup`, `AdwToggle` | A radio group named by its `label`, of radio buttons, each saying whether it's the active one and its place in the group. | Each toggle is a Tab stop. With `on_activate`, Left and Up, Right and Down move to the toggle before or after (going round) and make it active. Home and End go to the first and last. Enter and Space activate the focused one. |
| `Spinner` | `AdwSpinner` | A busy progress indicator, "Loading" unless given a `label`. A `decorative` one (inside a busy button) isn't heard. | None. |
| `ProgressBar` | `GtkProgressBar` | With an `id` (or the id it glides under), a progress indicator named by its `label`, saying how far it's got, 0 to 100. Without one it's drawn only. | None. |
| `TextInput` | `GtkText` | A text field (a password field when `secret`) named by its `label`, or by its placeholder for want of one. What's typed is its value (dots for a password), and it has its placeholder. Screen readers can set its text. | Every key GTK's entries have: moving and selecting by character and word, Home and End, deleting by word, the clipboard, undo and redo, Enter and Escape as events. |
| `HeaderBar` | `AdwHeaderBar` | A title bar holding its content and the window buttons, each a button named for what it does (Minimize, Maximize or Restore, Close). | The window buttons are Tab stops. Enter and Space press them. |
| `Dialog` | `AdwDialog` | A modal dialog named by its `label` (its title), with its `description`. | It takes the focus as it opens. Tab and Shift+Tab go round its controls, never to the page behind. Escape (or a press on the scrim) calls `on_close`. Enter, while the dialog itself has the focus, calls `on_enter`. |
| `AlertDialog` | `AdwAlertDialog` | An alert dialog named by its heading, its body as its description. Its tick box is a check box, ticked or not, its detail as its description. Its answers are buttons. | As `Dialog`. Enter gives the `default_response`. Space ticks the box. |
| `Toast`, `ToastOverlay`, `Toasts` | `AdwToast`, `AdwToastOverlay` | Told of each toast as it comes, without it taking the focus: a status (an alert, said at once, for a failure) named by its title, its detail as its description. Its buttons and Dismiss are buttons. | Its buttons and Dismiss are Tab stops. Enter and Space press them. |
| `PreferencesGroup` | `AdwPreferencesGroup` | A list named by its heading, and the heading as a level 2 heading, to jump between groups by. | None of its own. |
| `ActionRow` | `AdwActionRow` | Named by its title, its subtitle as its description. With `on_click` a button. Otherwise a list item, with its value. | With `on_click`, a Tab stop that Enter and Space press. |
| `SwitchRow` | `AdwSwitchRow` | A switch named by its title, on or off, its subtitle as its description. | A Tab stop with `on_toggle`. Enter and Space turn it over (unless `keyboard(false)`). |
| `ComboRow` | `AdwComboRow` | A combo box named by its title, its value what's chosen, saying whether its menu is open (`open`) and that it opens a list. | A Tab stop with `on_open`. Enter and Space open the menu (unless `keyboard(false)`). |
| `EntryRow` | `AdwEntryRow` | A group named by its title (or subtitle) round the `TextInput` it holds. | Those of the `TextInput`. A press anywhere on the field focuses it. |
| `ButtonRow` | None: an `AdwActionRow` with a button at its end (libadwaita's `AdwButtonRow` is a row that's all button) | A list item named by its title. Its button says which row it's on, in its description. | The button's. |
| `Footnote` | None | Its link is the app's element. | The link's. |
| `PreferencesPage` | `AdwPreferencesPage` | Its groups. | Its groups'. |
| `PreferencesDialog`, `PageTab` | `AdwPreferencesDialog` | A modal dialog named by its title, holding a tab list (vertical down the side, horizontal along a sheet's foot) of its pages, each saying whether it's shown and its place among them, and a Close button. | As `Dialog`. Each page in the list is a Tab stop. With `on_page` and `keyboard` on, Enter and Space show it, and the arrows (Up and Down the side list, Left and Right along the tabs), Home and End move to another page and show it. |
| `AboutDialog` | `AdwAboutDialog` | A modal dialog named "About {name}". Its name, version, tagline and every page's words are read. Its rows (What's new, System details, Credits), Back, Copy and Close are buttons. | As `Dialog`. Enter and Space open a row's page. Alt+Left (or the mouse's back button) goes back. |
| `ToolbarView` | `AdwToolbarView` | Nothing of its own: its bars and content, top to bottom. | None of its own. |
| `NavigationSplitView` | `AdwNavigationSplitView` | Nothing of its own: the sidebar's page, then the content's. Collapsed, the page shown, with Back a button named "Back". | Collapsed, as `NavigationView`'s: Back, Escape, Alt+Left and the mouse's back button go back to the sidebar. |
| `OverlaySplitView` | `AdwOverlaySplitView` | As `NavigationSplitView`. | Collapsed, as `NavigationView`'s: going back hides the sidebar. |
| `NavigationView`, `NavigationPage` | `AdwNavigationView`, `AdwNavigationPage` | The page's title as a heading (level 1), and Back as a button named "Back". | Back is a Tab stop that Enter and Space press. Alt+Left, the mouse's back button and Escape (`pop_on_escape`, unless a text field has the keyboard) go back; Alt+Right and the forward button go forward where the app has `on_forward`. |
| `ViewSwitcher`, `ViewSwitcherBar`, `InlineViewSwitcher` | `AdwViewSwitcher`, `AdwViewSwitcherBar`, `AdwInlineViewSwitcher` | A tab list named by its `label`, of tabs: each named by its label, saying whether it's shown, its place among them, its count as its description, and disabled when it is. | Each tab is a Tab stop. With `on_activate`, Left and Right move to the tab before or after (going round, passing disabled ones), Home and End to the first and last, and show it. Enter and Space show the focused tab. |
| `Sidebar`, `SidebarSection`, `SidebarItem` | `AdwSidebar`, `AdwSidebarSection`, `AdwSidebarItem` | A navigation landmark named by its `label`; a list per section named by its heading, which is a level 2 heading too; each row a list item named by its title, saying whether it's selected, its place in its section, its suffix as its description, and disabled when it is. | Each row is a Tab stop that Enter and Space choose. Up and Down move between rows, Home and End to the first and last, passing disabled ones. |
| `Clamp` | `AdwClamp` | Nothing: only its content. | None. |
| `PathBar`, `PathSegment` | None (Files' path bar) | A navigation landmark named by its `label` ("Location"), of buttons, one per folder; the folder shown says it's the current one and that it opens the location to type in. Editing, the app's `TextInput`. | Each folder is a Tab stop that Enter and Space press. Ctrl+L (`path_bar::bind_keys`) asks for the location field. |
| `Scrim` | None (part of `AdwDialog`) | Nothing: it only dims. | None. |
| `window::round_button`, `window_button`, `close_button` | `GtkWindowControls`' buttons | A button named for what it does. | A Tab stop. Enter and Space press it. |

The foundations, which aren't widgets of their own: `style` (the design
tokens and the `Style` palette), `desktop` (what's read from the desktop),
`motion` (durations, easing, springs and fades), `press` (hover and press
fills), `focus` (the focus ring) and `icons`.

## Structure and navigation

`skaero::widgets::navigation` holds group a: the widgets a window is laid
out with and moved about in. `examples/navigation.rs` builds a window from
all of them, and narrows to a phone's width.

- **Breakpoints** (`navigation::breakpoints`). Skaero lays out in one pass,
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
  it, and keeps its own room for them at its top.
- **`NavigationSplitView` and `OverlaySplitView`**: the sidebar runs the
  window's full height, flush with its edge, on the sidebar colour, with a
  hairline between it and the content. It's never a floating card, nor a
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
  slides between tabs), a count as a neutral pill after its label.
  `ViewSwitcher` goes in a header, `ViewSwitcherBar` along the foot on
  narrow windows (`reveal`), and `InlineViewSwitcher`, in a rounded track,
  inside a page.
- **`Sidebar`**: sections of rows under headings, each row an icon, a
  title and a suffix (a count or a note) or something of the app's at its
  end (`end`, a badge). The row you're on is filled grey, the fill fading
  between rows as you choose (no slide, no spring). `footer_section` keeps
  sections at the foot while everything fits, with `footer` above them.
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

Each takes a `build_with` hook (`Sidebar`, the switchers, `PathBar`) or a
`focus_ring` (the split and navigation views) for the window's focus ring,
as the other widgets do.

A window whose controls are plain Tab stops, rather than each taking the
ring through `ring.control`, can have the ring follow whatever has the
focus: `ring.follow_focus(true)`. The core records where the focused tab
stop was painted (`Window::focused_tab_stop`), and the ring draws round it
at its corners.

## Renamed for libadwaita

| Was | Now |
| --- | --- |
| `SegmentedControl` (module `segmented`) | `ToggleGroup` (module `toggle_group`) |
| `SegmentedControl::option(id, label)` | `ToggleGroup::toggle(Toggle::new(name, label))` |
| `SegmentedControl::selected(index)` | `ToggleGroup::active(index)` |
| `SegmentedControl::on_select(..)` | `ToggleGroup::on_activate(..)` |
| `progress::spinner(id, size, colour)` | `Spinner::new(id, size, colour)` |

The rest already had libadwaita's or GTK's names. `TextInput` keeps its
name, as `Text` is the core's text element; libadwaita's `AdwEntryRow` is
`EntryRow`, and a framed `Entry` comes with the input widgets.

## The focus ring

Each window has one `focus::Ring`, drawn last, over everything. A widget's
focusable parts take a ring from the app:

- round what `build` returns (`ring.control(button, id, radius, cx)`);
- through `build_with` (`ToggleGroup`, `ButtonRow`) or a `wrap`
  (`PreferencesDialog::build_body_with`, `AboutDialog::build_body_with`);
- or, for the widgets that draw their own controls as elements,
  `focus_ring(&ring)` (`AlertDialog`, `ToastOverlay`, `HeaderBar`,
  `PreferencesDialog`, `AboutDialog`).

The app shows it only while the keyboard is in use: `ring.overlay(keyboard,
animations)`, with `keyboard` set on a key press and cleared on a pointer
press. `examples/controls.rs` does all of this.

## The desktop's settings

`widgets::init` reads them before the first window (`Desktop::read`) and
`desktop::follow` keeps to them:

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

`SKAERO_NO_A11Y` stays the switch for testing without the accessibility
tree: an app that sees it builds its `Application` with `.inaccessible()`.

## Testing

`VisualTestContext::a11y_tree()` gives a test window's whole tree as a screen
reader has it, and `a11y_focused()` the node with the keyboard focus. Each
widget's tests check its nodes (role, name, value, states, place in its set)
and its keyboard path. Skaero's tests send only the press of a key
(`simulate_keystrokes`), while a focused control acts on Enter or Space as
it's let go: the widgets' tests use `a11y_tests::press`, which sends both.
