# Design guidelines

How to design an app built on Skaera, so that it fits beside Jellyfiche, Cubby, Henday
and Frogspawn. The [widgets page](widgets.md) describes each widget named here.

- [Principles](#principles)
- [The window](#the-window)
- [Buttons and choices](#buttons-and-choices)
- [Text fields and forms](#text-fields-and-forms)
- [Lists and settings](#lists-and-settings)
- [Media viewers](#media-viewers)
- [Menus and popovers](#menus-and-popovers)
- [Dialogs and sheets](#dialogs-and-sheets)
- [Tooltips and messages](#tooltips-and-messages)
- [Calendars](#calendars)
- [Icons](#icons)
- [Colour](#colour)
- [Type and words](#type-and-words)
- [Motion](#motion)
- [Keyboard and touch](#keyboard-and-touch)
- [Accessibility](#accessibility)
- [Checklist for a new app](#checklist-for-a-new-app)

## Principles

- Choose the simpler of two designs. Fix a look once, in the toolkit, rather
  than in one app.
- Show each thing one way. Hover, selection, focus and floating surfaces look
  and move the same in every app.
- Keep surfaces neutral grey. The accent marks only what matters most.
- Leave out frames and lines where space or a fill already separates things.
- Keep edges crisp: boxes, text and icons sit on whole pixels of the screen.
- Move things only to show where they came from or went.
- Draw before building. A new or changed widget starts as a few mockups, and one
  is chosen before any code is written. The app's design page describes the
  chosen design.

### Built from widgets

Every control in an app is a Skaera widget, so a fix reaches every app at once,
with the keyboard and screen readers included. An app does not draw its own
buttons, rows, badges, cards or header shadows.

Only the app's content may be drawn by hand, such as a game's art, a picture of
a file or a QR code. Keep a short register of custom content in the app.
Give each exception a source location, reason and condition for removal.
Keep its controls, keyboard input, accessibility and interaction feedback
in Skaera. Check new drawing and input paths in Rust tests alongside the
app. Review exceptions whenever another app needs the same behaviour.

If a control is missing, add it to Skaera with a plain name, a screen-reader
role and keys, and describe it in [widgets.md](widgets.md).

### Design values

Sizes, colours and timings come from the tables on this page. They are named
constants in `crates/skaera-widgets/src/style.rs` and `motion.rs`. A value that
isn't in them is a mistake to fix. If this page and the code disagree, the code
is right.

All sizes are in points, which the desktop's scale turns into pixels.

## The window

- A floating window has 20-point corners, a soft shadow and a faint one-pixel
  outline. The window clips everything inside it to its corners.
- Window buttons go where the desktop puts them.
- Dragging a header moves the window, even when the drag starts on a button. So
  every button there, the menu's and Close too, acts as it is let go.
  That button is then not clicked.
- A double click on a header's empty space does what the desktop is set to do. A
  right click there shows the window menu.

### Sidebar

- The sidebar runs the window's full height, flush with its edge. Its colour
  alone sets it apart from the page. Add a line only where both share a colour,
  such as over art.
- It is never a floating card, and never a panel over a dimmed page.
- Its header holds the app's name, with the main menu at the end.
- A sidebar that can be hidden slides away, and the page takes up its room. Its
  button is at the start of the page's header.

### Header bars

- Every page, pane and dialog is a `ToolbarView`. It draws the shadow that
  appears when content scrolls under a header or footer.
- Beside a sidebar, the window buttons are shared: those at the start go in the
  sidebar's header, those at the end in the page's.
- A header is solid unless it lies over artwork.
- At phone width put actions directly on the header, without a blurred backing,
  edge or shadow. Use `Button::mobile_header` and `MenuButton::mobile_header`
  in the page palette. Group neighbours with `HeaderBar::actions`. Light each
  action individually on hover, focus or press. Use the same rounded rectangle
  as on desktop for all three states. Keep Close a separate solid circle.

### Pages

- A page has its title in the middle of its header and Back at the start, as an
  icon alone.
- Pages slide the same way, through `NavigationView`. A deeper page slides
  in from the end over the one before, and going back uncovers it. The page
  behind stays where it is and dims. A page at the same depth fades in.
- A page opened from a picture that it shows too, larger, grows out of that picture
  instead (`NavigationView::grows`), and going back returns the picture to its place.
  The page before shrinks a little and fades. A swipe back still slides.
- The window's own buttons stay still as one page fades into another.
- A page keeps to the fingers that swipe it, but goes no faster than the eye can
  follow. What moves with it, such as the sidebar's highlight, glides close behind.
- Back is also Alt+Left, the mouse's back button, Escape and a swipe. Where an
  app can go forward, so are Alt+Right and the mouse's forward button.
- Keep text and rows in a centred column. A wide window gets wider margins, not
  stretched rows. A grid may use the full width.

### Tabs

Tabs are for places kept open side by side, such as folders (`TabBar`). For the few
views a page has, use a view switcher. It has no strip behind it, in a header or in a
page: only the chosen tab is filled. A toggle group keeps its strip, which shows that
its choices are one setting.

- They are a strip under the header, shown only with more than one tab. Leave them out
  at a phone's width.
- They share the strip's width. When they no longer fit, the strip scrolls, and a
  button at its end lists them all.
- A tab opened from a link or folder with the middle button opens behind. A new tab
  asked for from the keyboard or a menu opens in front.
- A new tab grows in as the others make room, and a closed one shrinks away. The page
  under them changes at once.
- Dragging a tab moves it along the strip, or to another strip. It has some weight: it
  follows the pointer on a spring and stretches a little, and it can be thrown. The others
  step aside, barely past their places: a few tabs swinging at once is too much. The strip
  holds on to it until it's 60 points off, whichever way.
  While it's held it has the fill of the tab that's shown.
- A tab let go outside the window becomes a window there. Until then it's still a tab, and
  can be brought back.
- Closing a tab shows the one beside it.
- Ctrl+T opens a tab, Ctrl+W closes it, and Ctrl+Tab and Ctrl+Shift+Tab go to the next
  and the one before.

### Rows in an order of the user's

- Rows whose order matters are dragged into place. Each has a grip at its start, but the
  whole row can be dragged. The one on top comes first.
- The row follows the pointer exactly. Its highlight stretches with its speed, and its
  words don't. The others move aside, barely past their places.
- Let go, it springs into place. The app's order changes then, not on the way.
- Alt+Up and Alt+Down move the focused row the same way.
- A row that is added fades in as the others make room.

### Narrow windows

Design for a window 360 points wide. The layout changes at these widths:

| Window width | What changes |
| --- | --- |
| Below 600 | The sidebar and the page become two full-screen pages |
| Below 550 | View tabs move from the header to a pill floating over the page's foot |
| 450 or less | Dialogs become sheets that rise from the foot |

- A `NavigationSplitView` starts on the sidebar. Choosing a place opens its page
  over it, with Back.
- An `OverlaySplitView` starts on the page, and the sidebar opens over it.
- Tabs at the foot show an icon above a smaller label.
- Menus and popovers get narrower but never become sheets.
- Nothing jumps as the layout changes. What stays grows or shrinks to its new size,
  cards go to their new places, and a button that no longer fits shrinks away.

### Spacing and sizes

| Token | Points |
| --- | --- |
| `space::XS` | 4 |
| `space::S` | 8 |
| `space::M` | 12 |
| `space::L` | 16 |
| `space::XL` | 20 |

Use 2 points only between tightly stacked items.

| Size | Pointer | Touch |
| --- | --- | --- |
| Header bar, bottom tabs | 56 | 64 |
| Sidebar row, icon button | 36 | 48 |
| Text field | 36 | 40 |
| Menu row | 34 | 44 |
| Settings row, at least | 60 | 60 |

A dialog has 20 points of padding, a banner sits 16 points in from the page's
edges, and a floating window has 18 points round it for its shadow.

### Corners

| Token | Points | For |
| --- | --- | --- |
| `radius::SURFACE` | 20 | Windows, menus, dialogs and groups |
| `radius::FIELD` | 12 | Path bars, search fields, text inputs and password entries |
| `radius::HIGHLIGHT`, `radius::ROW`, `radius::TAB` | 12 | Form header actions, flat buttons, toolbar icons, menu and sidebar rows, docked tabs and inline selections |
| `radius::SMALL` | 8 | Minimize, Maximize and Restore |
| `radius::COMPACT` | 10 | Small and medium filled actions outside form headers |
| `radius::BUTTON` | 12 | Large filled actions |
| `radius::CONTROL` | 8 | Timed events, compact list items and selection bands |
| `radius::STRIP` | 16 | Floating strips and toasts |
| `radius::SHEET` | 20 | Sheets |
| `radius::PILL` | round | Window and dialog Close, days, date ranges, time markers, tags, badges, avatars, dots and radio buttons |

Choose the corners for the visible shape. A compact item inside a group
should leave a straight edge and follow the curve of its container.

- The standalone Close button in a window or dialog is a 24-point circle
  with a 16-point X. Keep it circular at rest, on hover and during presses.
  Centre it in a 36-point target, or 48 points for touch. An X that clears
  a field follows the field’s controls.
- A segmented control has a 12-point track. Its selection and hover are inset
  3 points and use 9-point corners. A path segment inset 4 points uses 8.
- Filmstrip thumbnails have 9-point corners inside a 12-point selection.
- A calendar range has round ends and the selected day is a circle. Calendar
  events use 8-point corners so even short events read as blocks.
- Keep count badges and short tags such as game sources and discounts pill-shaped.

Text fields use 12-point corners for the fill, error border and focus ring.
Use the same 12-point curve for hover, press, selection and focus on flat
controls on desktop and mobile. Enlarge the hit area for touch
without enlarging the visible highlight. A 36-point toolbar icon button
keeps its 36-point highlight inside a larger target. Keep the full menu anchor.

Use rounded rectangles for actions including Save, Install, Retry and Stop.
Reserve `Button::pill` for the main Play or Launch action. Play on a world
or installation row uses the same compact rectangle as adjacent actions.
A Play tab keeps its tab shape. Use 10-point corners on a 34-point filled
button and 12 on a 40-point one. A button aligned 8 points inside a
20-point window corner then follows its contour. For a selection inset
inside a track, subtract the inset from the outer radius. Preserve the
visible geometry when enlarging touch targets.
Floating navigation, floating actions and switches keep their original shapes.

A toast is a rounded rectangle at every size: it grows wider or taller, and its corners
stay the same. At phone width, what sits in the bottom bar's place is a pill, such as
floating tabs. That goes by the window's width, never by the system. A pill with one
button in it is the button: all of it lights and shrinks under a press. Held and pushed
past an edge, a floating pill stretches that way and springs back. What's in it stays put.

Floating view tabs share one neutral surface. Blur the page behind it by 16 points
and keep 70% of its colour. Tint it #fafafc at 76% in light mode or #26272a at
80% in dark mode. The chosen tab has a fine edge and a white fill
at 48% or 15% respectively. Keep the targets 44 points tall. An action beside
the tabs uses the same tint at full opacity. Use a solid bar in high contrast, with
reduced transparency or where the renderer cannot blur.

## Buttons and choices

| Button size | Pointer | Touch | For |
| --- | --- | --- | --- |
| `Large` | 40 | 48 | Page actions and answers at the foot of an alert |
| `Icon` | 36 | 48 | An icon alone, in a header |
| Form header | 34 | 44 | Cancel and the action opposite it |
| `Small` | 34 | 40 | A button on a settings row |
| `Medium` | 32 | 40 | Chips and tabs |

- Use one accent button on a page or dialog, for its main action.
- An action that can't be undone has a red tint and a red label, never a solid
  red fill.
- An icon-only button has no fill until the pointer is over it. It stays filled
  while what it opens or shows is on screen.
- An icon-only button always has a label, for its tooltip and screen readers.
- Leave out a button or menu item that can never apply, rather than showing it
  disabled.

For a choice, use:

- `ToggleGroup` for one of a few options
- `Switch` for on or off
- `CheckButton` for picking several, or as a radio for one of a list
- `CheckButton::flat` for things known by a colour, such as calendars. The check
  shows the colour, so don't add a dot beside it.

A tick or a radio button fills in place. In a toggle group the fill slides to the new
choice ([Presses and highlights](#presses-and-highlights)).

## Text fields and forms

- A field has its label above it. An error rings the field in red, with the
  message under it.
- Search is a bar that slides down under the header. Ctrl+F or typing over the
  page opens it. Escape empties the field, then closes the bar.
- What lights inside a field or a filled control, such as the eye that shows a password,
  is a step from that fill and not from the page.
- Text too long for its field fades out at the edge it runs past. This is built in.
- Notes use a field of several lines, where Enter starts a new line and
  Ctrl+Enter submits.
- Where one line of text can be edited in place, save it on Enter or on leaving
  the field.

A form for adding something quickly starts small and grows:

- Show only what is always needed. For an event, that is a title, a time and a
  calendar.
- Offer each optional line as a small button named for what it adds, such as
  Location or Repeat. Pressing it adds the line and puts the keyboard there.
  Don't hide these behind "More options".
- To edit, open the same form with the lines that are filled in.
- Start from a good guess. On desktop, focus the title.
- Show what is being made in the page as it is written.
- If the form is closed half written, a toast says so and offers Continue.

## Lists and settings

- Settings are `PreferencesGroup`s of rows, with a thin line between rows.
- In a `ComboRow`, hover lights the chooser only while the pointer is over it.
  Pressing anywhere on the row lights the chooser and releasing opens the menu.
  Keyboard focus belongs to the row. For a separate button at the end of a row,
  keep both hover and activation on the button itself.
- A tap lights no row: what it opens is its answer. A finger that rests on a row lights
  it after 150 ms.
- Say in plain words what a setting does. Name the tool behind it in the small
  print.
- Use `ListView`, `GridView` or `ColumnView` for many items. A selected item is
  filled grey, in place.
- In a gallery, use a `GridView` item when pressing the thumbnail opens the
  picture itself. Put less frequent actions in its context menu.
- Use a `PictureCard` for a named item such as a game or world. Pressing the
  card opens the item. It can also have one independent action such as Play.
  Give that button standard compact corners, even when the featured Play
  button on the same page is a pill.
- A grid can contain cards. Let just one layer draw the interaction highlight.
- Mark what is in use, such as the current wallpaper, with `Item::current`, and
  say it in words too.
- A progress display under a row title belongs to that row. Keep one focus
  stop and expose the progress in words. Give separate controls their own stops.
- In a viewer, repeated Zoom In stops at the upper limit and Zoom Out stops
  at fit. Neither command changes the visibility of controls.
- Always use the shared scroll bar. It has no track and takes no room: a line 3 points
  wide that slides in from the edge as the page moves, and out when it rests. Under the
  pointer it widens to 5. It squashes against its end as the page bounces.
- It ends above a floating bar, clear of the page fading there.
- Don't write scrolling or swiping code in an app.

## Media viewers

- Open a picture from its thumbnail and return it there on close. Fit the
  whole picture in the space available. A tap hides the controls and lets
  the picture use the whole window. Tap again to bring the controls back.
- At fit, swipe between pictures. Double-tap or pinch to zoom, then drag to
  pan. A zoom, swipe or press on a control leaves the controls where they are.
- For more than one item, show a filmstrip below the picture. Centre the
  selection in a filled highlight, even at either end. Mark videos with
  their duration. During a flick, preview cached stills and open only the
  item the strip settles on.
- Keep playback controls off still pictures. On a phone, centre play and
  pause on the video with a separate skip button on either side. On desktop,
  keep them together near the seek bar.
- Drag along the seek bar to move through the recording. Pull up for finer
  control. Keep that gesture on the bar even when the finger crosses the
  picture or filmstrip.

See [Media viewers](widgets.md#media-viewers) for the shared widgets.

## Menus and popovers

- The main menu ends the same way in every app: Keyboard shortcuts, About
  followed by the app's name, then Settings last. The app's own actions come
  first.
- A menu opens as its button is let go, 4 points from it and with no arrow. It is
  200 to 420 points wide. On every layout, keep the trigger visible
  and show the standard anchored popover. Its surface has 20-point corners.
- Group items into sections. Use a radio item for one choice of several and a
  check item for on or off.
- The default action may be bold. An action that can't be undone is red.
- Where a name doesn't make the result plain, add a second line saying what
  happens, such as "Steam deletes its files".
- Shortcuts in a menu match those in the Keyboard shortcuts dialog. Where the keyboard
  is on the screen (`window.types_on_screen()`), menus show none, and the main menu
  leaves out Keyboard shortcuts.
- A click or scroll outside closes the menu and does nothing else.
- A menu too tall for the screen scrolls, its rows running to its edges. They fade at
  an edge with more past it, and the shared scroll bar shows.
- A card about something in the page opens beside it, so that it stays in sight.
  A card to read and the form that edits it open in the same place.

## Dialogs and sheets

- On phones, wait for a tap on a field before showing the keyboard. An
  explicit typing action such as Search can focus its field directly.
  Keep the page behind a sheet still as the keyboard rises and falls.

- A dialog is a card over the dimmed window, 420 points wide unless its content
  needs another size.
- A form has a flat Cancel at the start of its header and a filled action
  at the end. Use the accent for the primary action and the destructive
  appearance for irreversible actions. Both buttons are visibly 34 points
  tall with 12-point corners and 16 points of horizontal padding per side.
  Touch increases the target to 44 points. Hover, press and keyboard focus
  follow the button shape. Keep the title short and centred. Show the
  filename in the field and avoid repeating it in the title.
- Keep filled answers together at the foot of a confirmation, including
  Cancel. Other dialogs have a close button, except as sheets.
- Escape, a press outside, Cancel and Close all close a dialog.
- A question is an `AlertDialog`: a heading, what it means, and the answers
  along the foot. If an answer can't be undone, the keyboard starts on Cancel.
- A sheet has a handle at the top and closes with a swipe down. A toast closes with one
  too.
- Settings is a `PreferencesDialog`, with tabs centred between the title and
  the close button. Show icons with labels when they fit, and icons with
  tooltips when space is tight. On a sheet the tabs float over its foot.
- Keyboard shortcuts is a `ShortcutsDialog`, opened from the main menu and with
  Ctrl+?.

### About

About is an `AboutDialog`, opened from the main menu. It shows the app's icon,
name, a one-line description and the version. Under them are three rows:

- What's new, from the changelog
- System details, with Copy, and Report a problem where the app has an address
  for it
- Credits: who made it, what it is built on, and the licence

## Tooltips and messages

### Tooltips

- Every icon-only button has a tooltip: its label, then its keys, such as
  "Search" and Ctrl+F. `Button` makes it from `label` and `shortcut`, and
  `MenuButton` from `label`.
- A button whose words show has no tooltip. A tooltip never repeats words
  already on screen.
- Close, Minimise and Maximise have none.
- It appears after the pointer rests for half a second. The keyboard's focus
  doesn't bring it. It stays away while the button's menu is open.
- Give the keys whenever the shortcuts dialog lists them, but leave out Escape.
- Use the same words in every app: "Menu", "Sort", "Search" (Ctrl+F), "Back"
  (Alt+Left), "Forward" (Alt+Right). A button that adds something says what,
  such as "Add event".
- A button that switches something says what it will do next: "Show sidebar" or
  "Hide sidebar" (Ctrl+B).
- Give a selected or focused file's full name at the foot of the page, with
  `ItemStatus`. Resting the pointer on a file shows nothing.

### Messages

| Widget | Use it for |
| --- | --- |
| `Banner` | News about the page that stays until it is dealt with |
| `Toast` | The result of an action. A failure stays until it is closed |
| `StatusPage` | An empty view: an icon, a title and what to do next |
| `ProgressRow` | Work under way in a list |
| `Badge` | A count, always neutral grey. Beside a view tab's label it is a plain number |
| `Tag` | A word or two beside text, such as a file type |

- Say why something failed and what to do about it.
- If a value isn't known yet, say so. Don't invent one.

## Calendars

- Red means today: its date and the line at the time now. A fill means the
  chosen day. If today is chosen, its fill is red. The accent shows only where
  the keyboard is.
- A month shows only its own days. Only a `MonthView` that doesn't scroll fills its first
  and last weeks with the days beside it, faintly.
- An event takes its calendar's colour. A tentative one has a dashed outline.
- Say the calendar's name wherever an event is opened or listed.
- A title that is too long fades out.
- Overlapping events are set in over each other, clear of the title below.
- A click on an empty time adds an event there. One button in the header
  (Ctrl+N) adds one on the chosen day. Both open the same form.
- Days, weeks and months go on without end. Give Today, previous and next
  buttons as well as the swipe.
- At a phone's width, show two days of hours under a strip of the week.
- Open a day at a sensible hour, not at midnight.
- Follow the desktop for the first day of the week. Offer that, and 24 or 12
  hours, in Settings.

## Icons

- Use Skaera Icons, the shared set in `crates/skaera-widgets/assets/icons`. An
  app adds only what is its own, such as a service's logo. An icon another app
  could use goes in the shared set.
- Draw icons at 16 points, so their lines are equally thick everywhere. The exceptions
  are 18 points in a large circular button, 20 points for a logo, 14 for the arrow that
  says something opens or is sorted, and 10 to 13 for a mark on a badge, in a tag or
  beside small print.
- Icons at rest are in the `muted` colour. A button that's an icon alone has it in the
  colour of text, as it has no words to say it can be pressed.
- Test that every icon the app names exists.

To draw a new icon:

1. Start from a 16-point grid with lines 1.5 points thick, round ends and soft
   corners.
2. Put the centre of a straight line a quarter point off a whole or half point,
   such as 1.75 or 6.25. It then fills whole pixels at double scale.
3. Leave at least a line's width between lines, and leave out detail that
   doesn't fit.
4. Draw bars that stand alone, such as a plus, as filled shapes with square
   ends. The menu icon's bars are 2 points thick.

### App icons

An app icon is a thing the app is about, drawn with some character. The thing
and its layout are each app's own. What the icons share is their finish.

- Start from the app's own thing, such as a folder, a game's screen or a block
  of land, and give it its own outline.
- Never put a character on a plain tile. Henday's hen is a 2 on a page because a
  date belongs on a calendar.
- Keep to one idea, one main colour that sets the app apart, and one or two
  accents.
- Each part has a darker copy of its own colour just below it, and is a little
  lighter at the top than at the foot.
- No outlines, light lines round an edge or soft shadows. A part is see-through
  only if the real thing is, such as a jellyfish.
- Ends and corners are round. An app about blocks is the exception: its icon is
  crisp, with every part on one grid, and its sides show the depth.
- An eye is a plain dark dot, with no glint.
- Check it on both a white and a black background.

Draw it on a 128-point square, 97 to 112 points wide. The darker copy is 5 or 6
points below the main shape, and 3 to 5 below smaller parts. Draw it again for
32, 24 and 16 pixels, with fewer and larger parts.

## Colour

Draw with the palette, `Style`, and never with a colour of the app's own. These
are its main colours:

| Role | Token | Dark | Light |
| --- | --- | --- | --- |
| The page | `main` | #000000 | #fafafa |
| The sidebar | `sidebar` | #0c0c0c | #efefef |
| Settings and file chooser groups | `card` | #151515 | #ededed |
| Menus, popovers and dialogs | `surface` | #131313 | #f6f6f6 |
| Inset cards and groups | `inset` | #0f0f0f | #f0f0f0 |
| Buttons at rest, badges | `fill` | #1a1a1a | #e6e6e6 |
| A chosen item | `selected` | #1f1f1f | #d8d8d8 |
| Text | `text` | #f0f0f0 | #1f1f1f |
| Secondary text, icons at rest | `muted` | #9a9a9a | #6b6b6b |
| Errors | `error` | #f28b82 | #c62828 |
| Actions that can't be undone | `destructive` | #b3261e | #c0392b |
| Something done | `success` | #26a269 | #26a269 |

### Light and dark

- Follow the system light or dark style as it changes. Keep the dark page at
  OLED black and the sidebar at `#0c0c0c`. Use `Style::card` for grouped rows,
  independent of the accent colour. In dark dialogs the card rises to
  `#1f1f1f` against `#131313`. Use `Style::card_rule()` between rows. It
  blends 6% of the text colour over a solid card and keeps high contrast solid.
- Keep dark mode dark. Darken colours taken from art or a web page to match.
- High contrast has its own palette, with stronger text and lines and nothing
  see-through. It overrides colours taken from art.

### The accent

Use the accent for:

- the main action
- a switch that is on, or a ticked check
- progress
- the focus ring, the text caret and selected text
- the place a dragged item would drop

Hover, selection and counts stay grey.

The accent follows the desktop's, so it's the colour someone picked. Skaera keeps
its hue and changes only two things:

- It is a little softer, at 85% of its strength.
- It is made lighter in the dark style, or darker in the light one, only as far
  as it takes to show on a selected row.

These are GNOME's accents, and Ubuntu's brown. Any other colour is treated the
same way.

| Accent | From the desktop | Dark | Light |
| --- | --- | --- | --- |
| Blue, the default | #3584e4 | #4687d7 | #3b7bcb |
| Teal | #2190a4 | #3e91a1 | #308495 |
| Green | #3a944a | #4b9456 | #40894b |
| Yellow | #c88800 | #c18b34 | #a46f07 |
| Orange | #ed5b00 | #e16731 | #cd551a |
| Red | #e62d42 | #e65157 | #d9454d |
| Pink | #d56199 | #cc6a98 | #ba5a88 |
| Purple | #9141ac | #af6cc7 | #8c4aa3 |
| Slate | #6f8396 | #768798 | #6b7c8c |
| Brown | #b39169 | #af9271 | #917555 |

Text on the accent is white or black, whichever reads better.

To tell things apart, such as calendars or people, use Skaera's own ten colours
(`style::ACCENTS`): Cerulean, Cornflower, Lavender, Rose, Coral, Amber, Lime,
Jade, Turquoise and Graphite. They don't change with the accent.

The main action on a picture is white (`Button::white`), as the accent could be a colour
the picture has too. Shade the picture under it and under what's written there
(`picture_shade`).

An app may also take colour from its content, such as a game's art or a
calendar's colour. Keep it on that content, and keep text at a contrast of at
least 4.5:1.

### Surfaces

- Use `Style::separator()` between menu sections. Over glass, artwork or tint,
  use 12% of the text colour for dividers and 8% for quieter rules. Keep
  high-contrast lines solid.

- Reserve backdrop blur for the floating view tabs. Keep separate actions,
  toolbars, popovers, menus, filmstrips and media controls solid. Hover and
  press highlights can still be translucent over their own surface.
  Leave the page around the tabs untouched, without a shadow or edge fade.
- A toast’s dismiss highlight is circular in every state, centred on the
  countdown ring when present. Keep the countdown visible during hover.
- In the dark style they are a step lighter than the page (`Style::raised`).
- Only floating things have a shadow. In the dark style menus and tooltips have none: they
  are lighter than a dialog instead (`Style::menu`).
- HDR pictures can be brighter than the interface. Don't brighten interface
  colours to match ([HDR](hdr.md)).

## Type and words

The typeface is Inter, which Skaera includes.

| Token | Size / line | For |
| --- | --- | --- |
| `TITLE_1` | 28 / 34 | The largest text, such as a name on a profile |
| `TITLE_2` | 24 / 30 | A page's large title at phone width |
| `TITLE_3` | 20 / 26 | A large figure |
| `TITLE_4` | 17 / 24 | An alert's heading |
| `BODY` | 14 / 20 | Rows, menus, buttons, fields and page titles |
| `SECONDARY` | 13 / 18 | Group headings and values |
| `CAPTION` | 12 / 16 | Descriptions and small print |

- Medium (500) is the usual weight.
- Regular (400) is for secondary text, in the `muted` colour.
- Semibold (600) is for titles and headings. Don't make a chosen option bold.
- Size text with `text::BODY.px()` and `.line_px()`, so that it follows the
  desktop's Large Text setting.

### Words

- Write short, plain sentences in the user's words.
- Use sentence case for labels, buttons, headings and menu items.
- Use Canadian English: colour, favourite and licence, but trash, not bin.
- Never separate facts with a middle dot (U+00B7). Use words or commas:
  "Installed today, 2.1 GB".
- Write facts as words: "41 hours", "Yesterday". File sizes are decimal.
- Use curly apostrophes and quotation marks in what's shown and in what screen readers
  hear: "What’s new", not "What's new".
- Don't end a label with an ellipsis.

## Motion

Things move on a spring or ease out on one shared curve. Which presses bounce
is under [Presses and highlights](#presses-and-highlights).

There are three springs, by what a movement is for. Only their speed differs from one
use to the next, and `Spring` can't be made any other way.

| Spring | Damping | Goes past its place | For |
| --- | --- | --- | --- |
| `Spring::settle` | 1 | Never | What moves because something else did: panels, pages, sheets, tabs making room for a new one |
| `Spring::lively` | 0.8 | By a sixty-fifth of the way | What the user moves, what makes room for that, and what opens: dragged tabs and rows, highlights, dialogs, menus |
| `Spring::bouncy` | 0.5 | By a sixth of the way | Something small: a button let go, an icon that's knocked, the circle on a day that's chosen, a view switcher's highlight popping as it lands |

- What follows a finger or the pointer keeps as close to it as it can: either exactly,
  or on a fast `settle`. A dragged tab does the second, for some weight.
- What scrolls and pages that are swiped are on `settle` as well. One flung into its end
  goes past it for the speed it had, not for its spring.

| Token | Time | For |
| --- | --- | --- |
| `HOVER_IN` | 40 ms | Lighting up under the pointer |
| `FOCUS_IN` | 150 ms | Lighting up under the keyboard's focus, with its ring |
| `HOVER_OUT` | 120 ms | Either light fading |
| `LIGHT_IN` | 160 ms | A whole card or picture lighting up |
| `LIGHT_OUT` | 260 ms | That light fading |
| `RISE_IN` | 100 ms | A picture sinking in, a name coming in |
| `RISE_OUT`, `QUICK` | 160 ms | Either going back, a press, a selection |
| `MOVE` | 240 ms | Changing size or place |
| `LOAD` | 240 ms | Loaded content fading in |
| `ENTER` | 200 ms | A page, tab or dialog fading in |
| `EXIT` | 140 ms | A dialog closing |
| `SNAP` | 300 ms | A dialog, popover or search field opening |
| `SHEET` | 420 ms | A sheet rising from the foot |
| `PAGE` | 500 ms | A page sliding over another, most of the way by 200 ms |
| `progress::GLIDE` | 800 ms | A bar going to each new figure |
| `progress::FINISH` | 350 ms | A bar going to its end, before what comes next |

- A row that comes in a form or a dialog opens, and one that goes closes, so that what
  they're in grows and shrinks rather than jumping (`motion::OpeningRows`).
- An event that moves in a month or a week glides to its new time, and a new one grows in
  about its middle. One that's deleted goes at once, and what was under it closes up.
- Something fading in may rise 10 points (`RISE`). A dialog grows from 80% of
  its size (`GROW_FROM`). A menu, a popover or a pill in a corner grows from 60%
  (`SPROUT_FROM`), out of the pointer, the button or the corner it belongs to, and
  goes back into it. Keep the trigger visible on every screen size. Mobile headers and
  touch context menus use the same anchored popover as desktop menus.
- A dialog that takes another's place, such as a form after a choice, grows or shrinks from
  that one's size about its middle, and what's in it fades in.
- The focus ring has timings of its own ([The focus ring](#the-focus-ring)).
- Never use `bouncy` for anything larger than a button. A page that makes room for
  something, such as a search bar, glides there and stops (`Glide`), and the field drops into its
  place and stops there too, as it's wide and there are words in it.
- What opens over a page is painted once: a menu, a dialog, a sheet, a toast, a
  tooltip. Its frames only scale, fade and move that picture, and nothing behind it is
  drawn again. The ready-made widgets do this by themselves.
- What only changes how it's painted, such as a highlight, a focus ring or a
  progress bar, is painted again alone (`motion::paint_moving`).
- A slow frame never makes motion skip. A menu that takes a moment to build carries on
  from where it was last drawn. This is built in too.
- What scrolls bounces at its ends. Pulled past one by fingers it follows them less
  and less, and springs back when they lift. A fling runs into the same spring. A
  mouse wheel stops at the end. What fits stays still, and a short area gives less.
  This is built in, so an app adds nothing.
- An item held by a finger presses in, then lifts off the page. Held on, the window
  dims and its menu comes beside it (`Lift`). A mouse's right click lifts nothing.
- Use the ready-made `motion::appear`, `arrive` and `reveal` rather than timing
  a fade in the app.
- With the desktop's animations off, everything happens at once. An app that
  animates something itself must check `motion::animate`.

## Presses and highlights

What a control does under a press depends on what it is.

| What it is | Examples | Pressed |
| --- | --- | --- |
| It has a shape at rest | Main, plain and red buttons of any size, close and window buttons, tabs, toggles, ticks, colour swatches | It bounces |
| Its shape shows only under the pointer | Icon buttons, the menu button, + and −, the path bar, links, days in a calendar | It changes colour |
| It is a row or an item | Menus, the sidebar, settings rows, calendar events | It darkens and never bounces |
| It is a switch | Switches and switch rows | Only the knob moves |
| It is one half of a button | A split button's action and its arrow | It changes colour, as the other half stays |
| It is a picture | File tiles, game covers | It presses in and comes back, without going past its size |

- Nothing rises or grows under the pointer or the keyboard's focus.
- Every highlight fades in over 40 ms (`HOVER_IN`) and out over 120 ms
  (`HOVER_OUT`). Under the keyboard's focus it comes in over 150 ms
  (`FOCUS_IN`), as the focus ring opens. That includes menus, switches and drop
  targets. A whole card or picture is so large that it lights over 160 ms
  (`LIGHT_IN`) and fades over 260 ms (`LIGHT_OUT`). Never change a colour at once
  with `.hover()` or `.active()`.
- On opaque neutral surfaces, a highlight is a set step lighter than what is
  behind it, or darker in the light style, measured by eye (CIE L*):

  | State | Step | Token |
  | --- | --- | --- |
  | Under the pointer | 8 | `Style::hover` |
  | Chosen | 12 | `Style::selected` |
  | Pressed, or chosen and under the pointer | 16 | `Style::pressed` |

- Those tokens are for the page. Take them from `Style::on(surface)` for a sidebar,
  a card or any other surface. `Style::raised` has them for what floats.
- Over pictures, glass and tinted surfaces, preserve the background. Use
  `Style::translucent_highlights()` for flat controls, `Style::over_art()` for
  a whole palette or `Style::on_glass()` for popover contents. The text colour
  overlays the backdrop at 9% for hover, 13% for selection and 17% for press.
  High contrast keeps solid fills.
- `Style::fill` is what a button or a field is filled with at rest. It is not a
  highlight.
- A highlight has round corners and covers the row or inner button. On a card it
  sits 6 points inside the 20-point corners on every side. The 14-point
  highlight shares their centres. Use that outline for hover, selection,
  press and the inner shape of the focus ring.
- Text and icons that brighten do so with the fill behind them.
- A finger's press comes in over 40 ms, as nothing was lit before it.
- A press shows for at least 70 ms, however quick the tap. Enter and Space show
  the same press.
- A finger presses a button in as it lands. A picture and anything in an area that
  scrolls or can be swiped wait until the finger has rested for 60 ms, so that scrolling
  doesn't flash what it starts on. A row waits 150 ms, so that a tap doesn't flash all of it.
  Lifting it clicks, and moving off lets go without a click.
- A tap sinks a picture as a click does.
- The keyboard's focus lights a control as the pointer does.
- A row with one action normally lights as a whole. In a `ComboRow`, hover
  lights the chooser only while the pointer is over it. The full row still
  accepts clicks, taps and keyboard activation, with press feedback on the chooser.
- Keep a neutral settings button distinct from the card even at rest. Use
  `row_button` and `row_button_hover` for the button on its card, including
  cards on raised surfaces. Keep the stronger outlines in high contrast.
- A card or a large picture that opens something lights whole, and stays lit while the
  pointer is on a button on it. Over a picture the light is `Style::picture_light`.
- A tick fades in and out. A press on its label or its row presses the box too.
- In a toggle group and in tabs, the chosen fill slides to the next one. The edge in
  front goes ahead, the fill thins as it goes, and each label brightens as the fill
  passes over it. It's the only one: a press on another lights that one's words.
- A view switcher's fill, and a toggle group's, can be held and slid along, or thrown.
  Pushed past the last tab, it squashes. An icon rocks only as the fill runs into it, and
  as hard as that was going: one that's already under it, left or gone over slowly stays
  still. One that's only passed rocks less than half as much, and less again
  while the fill is held. Names stay still. The choice changes only once it's let go, and
  Escape puts it back.
- A switch's knob can be slid across, as far as the finger goes, and turns over if it's
  let go past the middle. It stretches symmetrically through the middle and
  settles without overshoot. Keep both ends inside the track.
- What a tab shows slides in from the side the tab is on, and what was there slides out beside
  it, so that two pages are never read over each other (`Crossfade::along`). Settings pages slide
  horizontally in tab order, both in a window and on a sheet. Rows within a
  group and tiles within a grid follow one another closely. Keep a heading with
  its first row and a caption with its tile. Limit the delay so long pages
  settle as quickly as short ones. The title is in a bar
  that stays, so it goes 24 points and fades.
- Views of the same thing have no side. They fade, and a nearer one also grows into its
  place from 96.5% of its size, such as a month's days, and one further off settles back
  into its own (`Crossfade::near`). What's the same in both, such as a month's name and the
  weekdays, is over them and stays still.
- Scroll bars and text fields have no press of their own. A slider thickens while it's
  held, and stretches when it's pulled past an end.

| Use | For |
| --- | --- |
| `press_fill` | A button's or row's fill, with its hover and press |
| `hover_fill` | A fill that only lights |
| `whole_light` | A card or a large picture that lights, and stays lit over a button on it |
| `preferences::row_fill` | A whole row in a `PreferencesGroup` |
| `press_in` | A picture that sinks in under a press. It stays still under the pointer |
| `drop_glow` | A row that takes a drop |
| `motion::reveal_still` | A mark or ring that comes and goes in place |

### What a finger feels

On a phone, what's done is felt too (`Window::haptic`). What happened is named, and the
platform chooses how that feels. iOS has all of these, and Linux none yet.

| Named | Feels | For |
| --- | --- | --- |
| `Tick` | Crisp and faint | One of several going by: a wheel's row, a page, a tab that's slid over, a slider's mark, a row's new place, a letter as text is selected, somewhere that takes what's dragged |
| `Press` | Soft | A button going in as the finger lands, and fainter as it comes back if it was held. A slider that thickens |
| `Click` | Light and clear | What changes over: a switch, a tick box, a toggle, the tab that's shown, a day that's chosen, a menu's item that's turned on or off |
| `Lift` | Firm | Something coming up into the hand. A menu that a hold opens is firmer than a row that can now be dragged |
| `Drop` | Full and soft | That being set down, a slid tab landing, a sheet pulled away, a page swiped back |
| `Stop` | Dull | Going no further: a slider's end, a pill or tabs pushed past theirs |
| `Success`, `Warning`, `Failure` | iOS's own | How something turned out. A dialog that asks before deleting warns as it comes |

- Only a finger feels anything: nothing plays once a mouse was used.
- It's felt as it's seen: a switch as its knob goes over, not once it's let go.
- It's as strong as it looks. A wide button is felt more than an icon's.
- One thing is felt once. A tick box clicks as it changes, so its press isn't felt, and a tab
  is the same.
- What snaps to a place ticks, and what flows doesn't: days that turn do, and a month's weeks
  don't.
- Rows, cards, links and scrolling aren't felt. They're touched most, and by accident.
- What moves by itself isn't felt, but for a wheel or page that a finger set going.
- Two closer than 32 ms are one, unless the second matters more. Ticks that come fast are
  fainter, down to 45%.
- The widgets do all of this. An app adds only what it alone knows, such as `Success` once
  something slow is done, and never one for what a widget has already said.
- iOS's System Haptics setting turns them off. An app has no setting of its own.

## Keyboard and touch

Everything can be reached from the keyboard.

| Key | What it does |
| --- | --- |
| Tab, Shift+Tab | Move between sections: the sidebar, the header, each part of the page, a bottom bar |
| Arrow keys | Move to the nearest control that way on screen |
| Page Up, Page Down | Move by a page, the focus with it |
| Home, End | Go to the start or end of the page or list |
| Enter, Space | Press the focused control |
| Escape | Empties a field, clears a selection, closes what is open, or goes back |
| Alt+Left, Alt+Right | Back and forward |
| Alt+Up, Alt+Down | Move the focused row, where rows can be put in order |
| Ctrl+F | Search |
| Ctrl+? | Keyboard shortcuts |

- Never use F keys. Many laptops hide them behind Fn. Rename in Jellyfiche is Ctrl+R,
  and a context menu is Shift+F10, Ctrl+M or the Menu key.
- The Keyboard shortcuts dialog lists every shortcut the menus show.
- A window opens with the focus on what it's for, such as the first file or
  event, not on the whole window.
- What closes gives the focus back to what opened it. Coming back to a page, the
  focus is where it was.
- What takes a control's place takes its focus. After a row is removed, the
  focus is on the next one.
- Escape undoes one thing at a time, the last one first. A toast goes before anything
  on the page does.
- Shortcuts do nothing to the page behind an open dialog.
- A page with more than one part marks each as a section (`focus_section`), such as a
  group of cards or a row of tabs, so Tab goes from one to the next.
- A page opens with the focus on what it's for, such as Play, not on Back.
- Down from a card goes to the button at its foot, and Up goes back to the card. Right
  from a row goes to its buttons, and Left back to the row.
- From something as wide as its page, Up and Down take each row in turn, the button at
  the end of a heading included.
- Up and Down leave a slider. Only Left and Right change it.
- An arrow goes to what is level with the item it leaves, even past something
  nearer. Right from a sidebar's header goes on along the page's header. Left
  from a file goes to the place beside that file, and Right goes back to it.
- At phone width, Down goes from the page to the tabs and Up goes back into the
  page, which stays where it was scrolled.
- Left and Right go along a header bar to its far end before leaving it. Going
  straight back returns to the control just left.
- The arrows move along tabs, toggle groups and radio buttons without choosing any.
  Enter or Space chooses one, and each tab keeps its place.
- An arrow scrolls a page when only text is left that way, so nothing is out of
  reach. In a sidebar it never scrolls the page beside it.
- Keep the arrow over every clickable control, including links and thumbnails.
  Use the standard text, resize and drag cursors for those actions.
- On a touchscreen, controls grow to the touch sizes above.
- A finger that holds an item for 300 ms can drag it. At 500 ms the item's menu
  opens, and moving still drags the item and closes the menu. A finger that moves
  sooner scrolls.
- Text is selected by touch without handles. Holding a word or tapping it twice selects
  it, and a finger pulls either end from anywhere within 28 points of it, or the caret.
  A thin accent line marks each end. While it's held, the few letters there grow by up to
  two fifths, on their own line and without moving any other. Cut, Copy and Paste come up
  over the text when the finger lifts, or Select all and Paste after holding the caret. This is built in.
- A finger on the visible scroll thumb can drag it at once near the edge.
  Holding near the thumb gives it a wider reach. The shared
  [scroll bar](widgets.md#scrolledwindow-and-scrollbar) handles both.
- What zooms does so with a pinch, on a touchpad or a touchscreen, about the point
  between the fingers or under the pointer.
- A swipe or a pinch is never the only way to do something. Give it a button too.

### The focus ring

- The ring is a 2.5-point accent line with a clear gap of 3 points between it and
  its item. It follows the item's corners.
- The item also shows its hover state.
- A search field shows its caret and no ring. Every other control has the ring.
- Give a dialog keyboard focus immediately. Paint the ring inside the moving
  surface so it scales, moves and fades with the focused control from the first frame.
- In a toggle group, the ring lies in the track's edge, close round its toggle.
- On a card, the ring goes round the whole row that lights, following the card's
  corners at its ends.
- The ring shows only while the keyboard is in use. It hides after 3 seconds with
  no key pressed, and at a press of the pointer, fading over 250 ms. The focus stays
  where it was, and the next key shows the ring again. Escape doesn't bring it back, nor
  does typing or moving the caret in a field.
- It doesn't travel. It is on the new item at once, at full strength, and its gap
  opens from the side it came in by over 150 ms. The old one fades in 70 ms.
- A long jump starts with a thicker line, up to 4.5 points. A key held down makes
  all of it smaller and quicker.
- An arrow with nowhere to go moves the ring 5 points that way and back, on every
  control. What takes the arrows itself calls `Window::stop_focus` at its end. The item
  stays still.
- With animations off, it moves at once, with no bump.
- It stays on its item as the page scrolls, and goes out of sight with it at the
  page's edge, never over a header.
- Leave at least 6 points clear round an item, so the ring isn't cut off.

[Set up the focus ring](widgets.md#the-focus-ring) once for each window.

## Accessibility

- Build from widgets. Each one tells screen readers its role, name and state.
- Give each element an id that stays the same from frame to frame.
- Give a button with only an icon a name, and a control that shows only its value
  the name of what it sets.
- Announce what changes by itself, such as an error or a finished download.
- Never say something by colour alone. Dots, tags and presence have words too.
- Respect the desktop's settings for animations, large text and high contrast.
- Test what screen readers hear and the keyboard paths
  ([Testing](widgets.md#testing)).

## Checklist for a new app

Design:

- [ ] Changes to the interface start as mockups, and one option is chosen.
- [ ] Every control uses Skaera. App tests and documented exceptions cover custom drawing.
- [ ] Every page, pane and dialog is a `ToolbarView`.
- [ ] Colours, corners, spacing and type come from the tables on this page.

Window and pages:

- [ ] The sidebar is flush and full height.
- [ ] The main menu ends with Keyboard shortcuts, About, then Settings.
- [ ] Pages slide, or grow out of a picture, through `NavigationView`.
- [ ] Everything works at 360 points wide, with dialogs as sheets.

Controls:

- [ ] A page or dialog has one accent button. Reserve action capsules for Play or Launch, at most one per view.
- [ ] Every icon-only button has a label, a tooltip and its keys.
- [ ] Ticks fill in place, and a toggle group's fill slides.
- [ ] A quick form shows only what is needed, and nothing typed is lost by
      closing it.
- [ ] In a calendar, today is red and the chosen day is filled.

Keyboard and access:

- [ ] Tab moves between sections, the arrows reach every control, and Escape
      goes back.
- [ ] Closing a dialog, a menu or a page puts the focus back where it was.
- [ ] No action needs an F key.
- [ ] Every control but a search field shows the focus ring.
- [ ] The shortcuts dialog matches the menus.
- [ ] Nothing is said by colour alone.

Look and words:

- [ ] Light, dark, high contrast and large text all work.
- [ ] Motion stops when the desktop's animations are off.
- [ ] Frosted surfaces use the shared blur and stay legible over busy content.
- [ ] Text is in sentence case and plain words, with no middle dots.
- [ ] About has release notes, system details and credits.
