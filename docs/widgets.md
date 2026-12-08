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
| `Scrim` | None (part of `AdwDialog`) | Nothing: it only dims. | None. |
| `window::round_button`, `window_button`, `close_button` | `GtkWindowControls`' buttons | A button named for what it does. | A Tab stop. Enter and Space press it. |

The foundations, which aren't widgets of their own: `style` (the design
tokens and the `Style` palette), `desktop` (what's read from the desktop),
`motion` (durations, easing, springs and fades), `press` (hover and press
fills), `focus` (the focus ring) and `icons`.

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
