<h1 align="center">Skaera</h1>

<p align="center">A UI toolkit for Linux Wayland apps, written in Rust.</p>

<p align="center">
  <a href="https://github.com/Mars7x/Skaera/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/Mars7x/Skaera/ci.yml?branch=main&style=flat-square&label=CI" alt="CI"></a>
  <img src="https://img.shields.io/badge/license-MIT%20or%20Apache--2.0-blue?style=flat-square" alt="License: MIT or Apache-2.0">
  <img src="https://img.shields.io/badge/written%20in-pure%20Rust-orange?style=flat-square" alt="Written in pure Rust">
</p>

Skaera is a Rust toolkit for building desktop apps that run on Linux under
Wayland, the display system GNOME and KDE use. It is the toolkit behind
[Skiff](https://github.com/Mars7x/Skiff) (a game launcher), Aera (a file
browser) and Luma (a wallpaper library).

It comes with a full set of widgets in a look of its own, for windows that
work as well at a phone's width as on a desktop. You can build an app from
these ready-made widgets, draw everything yourself, or mix the two.

Skaera is a separate project with its own design. That design takes
inspiration from GNOME and iOS, and many widgets share a name with the one in
[libadwaita](https://gnome.pages.gitlab.gnome.org/libadwaita/) that does the
same job.

## Features

- **Fast on the GPU.** Every window is drawn with Vulkan and handed to the
  compositor (the program that puts windows on screen) without copying.
  Only the parts that changed are sent, and a window that isn't changing
  uses no CPU at all.
- **Made for Wayland.** Native popups and menus, drag and drop, the
  clipboard, touch, fractional scaling, monitor hotplug, and the desktop's
  light or dark style, accent colour and reduced-motion setting.
- **A complete widget set.** Header bars, sidebars, split and navigation
  views, buttons, text fields, switches, sliders, menus and popovers,
  lists and grids, calendars, dialogs, preferences, toasts and more, all adapting from
  desktop to phone-sized windows.
- **Good-looking by default.** Frosted-glass blur, soft shadows, rounded
  corners that clip cleanly, and smooth spring animations. Boxes, text and
  icons sit on whole pixels, so edges stay crisp at any scale.
- **HDR.** HDR pictures show in HDR on an HDR display, and everything else
  stays as it should.
- **Safe with untrusted pictures.** Images from outside the app are decoded
  in locked-down helper processes. PNG, JPEG, WebP, GIF, SVG, ICO and JPEG
  XL are supported.
- **Accessible.** Screen readers can read every widget and follow the caret
  in text fields. Every control can be reached by keyboard, and the arrow keys
  move between controls by where they are on screen, ready for a game
  controller.
- **Text in every language.** Proper line breaking for every script,
  right-to-left text, colour emoji and font fallback.
- **Pure Rust.** No C libraries to install: a built app links only libc.

## Where it comes from

Skaera is derived from [GPUI](https://github.com/zed-industries/zed/tree/main/crates/gpui)
0.2.2, the UI framework of the Zed editor. It keeps GPUI's programming
model (see [Main ideas](#main-ideas)):

- state lives in entities, and views render elements
- elements are styled with a Tailwind-like builder API
- actions and key bindings drive the keyboard

Around that model it was rebuilt for one platform, Linux Wayland. Skaera
has:

- its own Wayland and Vulkan backends
- a sandboxed picture decoder
- its own text layout, accessibility, motion and focus handling
- the widget set

The first commit in this repository is the GPUI 0.2.2 source, untouched and
tagged `upstream/gpui-0.2.2`. Every change since is its own commit, and
[docs/fork-changes.md](docs/fork-changes.md) describes them in detail.

## Requirements

- Linux with a Wayland compositor. Skaera is developed and tested on
  GNOME. There is no X11, macOS or Windows support.
- A GPU with a Vulkan driver. Without one, the app exits with a message
  saying what to install.
- Rust. The crates build with Rust 1.98 or later; this repository pins
  1.100 in `rust-toolchain.toml`.

Skaera's apps ship as Flatpaks. Skaera itself needs only the Wayland
socket and the GPU (`--socket=wayland`, `--device=dri`); everything else
goes through desktop portals ([docs/sandboxing.md](docs/sandboxing.md#flatpak)).

## Add it to an app

Depend on the `skaera` crate. It includes everything, with the widgets at
`skaera::widgets`. Either use a release tag:

```toml
[dependencies]
skaera = { git = "https://github.com/Mars7x/Skaera", tag = "v2026.12.22" }
```

A release's version is the day it was made: year, month, day. A newer one may
change the API; [CHANGELOG.md](CHANGELOG.md) says what's different.

Or, as Skiff, Aera and Luma do, use a checkout beside your app:

```toml
[dependencies]
skaera = { path = "../skaera/crates/skaera" }
```

For tests, turn on the `test-support` feature (test windows, a test
platform and `#[skaera::test]`).

### The smallest app

A window with a button that counts its clicks
([examples/hello.rs](examples/hello.rs)):

```rust
use skaera::widgets::{Button, Style};
use skaera::{
    App, Application, Bounds, Context, Window, WindowBounds, WindowOptions, div, prelude::*, px,
    size,
};

struct Counter {
    count: usize,
}

impl Render for Counter {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        let counter = cx.entity();
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(12.))
            .items_center()
            .justify_center()
            .bg(style.main)
            .text_color(style.text)
            .child(format!("Clicked {} times", self.count))
            .child(
                Button::new("add")
                    .primary()
                    .label("Click me")
                    .on_click(move |_, _, cx| {
                        counter.update(cx, |counter, cx| {
                            counter.count += 1;
                            cx.notify();
                        });
                    })
                    .build(&style),
            )
    }
}

fn main() {
    // First: pictures are decoded in sandboxed copies of this program.
    skaera::sandbox::dispatch();
    Application::new()
        .with_assets(skaera::widgets::icons::Assets)
        .run(|cx: &mut App| {
            skaera::widgets::init(cx, skaera::widgets::Desktop::read());
            let bounds = Bounds::centered(None, size(px(360.), px(240.)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    ..Default::default()
                },
                |_, cx| cx.new(|_| Counter { count: 0 }),
            )
            .unwrap();
        });
}
```

What each part does:

- `skaera::sandbox::dispatch()` must be the first call in `main`. Skaera
  decodes pictures in locked-down copies of your program, and this is
  where those copies branch off. Without it, a release build won't show
  pictures from outside the app.
- `with_assets(skaera::widgets::icons::Assets)` gives the app the shared
  icons the widgets use.
- `skaera::widgets::init` reads the desktop's settings (dark or light
  style, accent colour, reduced motion, high contrast, large text) and
  keeps following them.
- `Counter` is a *view*: state that knows how to draw itself. `render`
  returns a tree of *elements*, here a `div` holding text and a `Button`.
- A widget is built with the window's palette, `.build(&style)`.
- `cx.notify()` tells Skaera the view changed, so the window draws again.

## Main ideas

Skaera keeps GPUI's programming model. These words come up everywhere:

- **Entity**: a piece of app state owned by Skaera, reached through a
  handle (`Entity<T>`). You read and change it through a context (`cx`).
- **View**: an entity that implements `Render`. Each window has a root
  view.
- **Element**: what `render` returns. `div()` is the basic box, styled
  with chained methods much like Tailwind CSS (`.flex()`, `.gap(px(12.))`,
  `.bg(colour)`). Layout is flexbox and grid.
- **Action**: a named command, such as `Quit`, bound to keys with
  `cx.bind_keys`. Key presses go to the focused element first, then out
  through its parents.
- **Style**: the widgets' palette and design tokens (colours, type sizes,
  corner radii, spacing), a global read with `cx.global::<Style>()`.
- **Focus ring**: the accent outline round whatever the keyboard is on.
  Each window keeps one `focus::Ring` and draws it last.

[docs/architecture.md](docs/architecture.md) explains these in more depth.

## The widgets

The widgets are grouped by what they are for. Each has a screen-reader
role and full keyboard use. [docs/widgets.md](docs/widgets.md) describes
each one.

| Group | Widgets |
| --- | --- |
| Window and navigation | `HeaderBar`, `ToolbarView`, `NavigationSplitView`, `OverlaySplitView`, `NavigationView`, `Sidebar`, `ViewSwitcher`, `ViewSwitcherBar`, `InlineViewSwitcher`, `PathBar`, `ActionBar`, `Pager`, `Clamp` |
| Buttons and choices | `Button`, `Switch`, `ToggleGroup`, `CheckButton`, `LinkButton`, `MenuButton`, `SplitButton` |
| Text and numbers | `TextInput`, `Entry`, `PasswordEntry`, `SearchEntry`, `SearchBar`, `SpinButton`, `Scale` |
| Settings | `PreferencesDialog`, `PreferencesPage`, `PreferencesGroup`, `ActionRow`, `SwitchRow`, `ComboRow`, `EntryRow`, `PasswordEntryRow`, `ButtonRow`, `CheckRow`, `RadioRow`, `SpinRow`, `ExpanderRow`, `ColourRow` |
| Menus and popovers | `PopoverMenu` (with `Menu` and `MenuItem`), `Popover`, `ContextMenuArea`, `ShortcutLabel`, `Tooltip` |
| Dialogs | `Dialog`, `AlertDialog`, `ShortcutsDialog`, `AboutDialog` |
| Lists and grids | `ScrolledWindow`, `ListView`, `GridView`, `ColumnView`, `LazyRows`, drag and drop (`DragIcon`, `DropZone`) |
| Calendars | `Calendar` (a date picker), `MonthView`, `WeekView` |
| Feedback | `Toast`, `Banner`, `StatusPage`, `Spinner`, `ProgressBar`, `ProgressRow`, `LevelBar`, `StatusIndicator`, `Avatar`, `Badge`, `Tag` |
| Pictures | `img()` for files and assets, `SurfaceView` for another program's live frames |

[docs/hig.md](docs/hig.md) is the design guide: how to lay out an app so
it fits beside Skiff, Aera and Luma.

## Examples

Each example is one window. Run one with:

```sh
cargo run -p skaera-examples --example hello
```

| Example | Shows |
| --- | --- |
| `hello` | The smallest app, shown above |
| `controls` | Buttons, the switch, the spinner, a progress bar and a toggle group, with the focus ring |
| `inputs` | Entries, search, checks and radios, a link, spin buttons, a slider, an expander row |
| `navigation` | A split view with its sidebar, view switchers, pages, a clamp and a path bar, narrowing to a phone's width |
| `header_bar` | The window frame and header bar |
| `menus` | Menu buttons, a split button, a popover card and context menus |
| `dialogs` | Toasts, a form dialog, alerts, a file conflict and the shortcuts dialog |
| `preferences` | Settings rows, a page and a preferences dialog |
| `about` | An About dialog |
| `collections` | 800 files as a grid, a list and a table, a page of covers, and drag and drop |
| `calendar` | A whole calendar of sample events: month, week and agenda, adding and changing events, narrowing to a phone's width |
| `feedback` | A banner, tooltips, avatars, badges and tags, progress rows and a status page |
| `text_input` | Two bare text fields, plain and password |
| `backdrop_blur` | Frosted glass over busy art |
| `window_shadow` | A window that draws its own frame and shadow |
| `hdr` | HDR pictures beside the normal interface, to check on an HDR display |
| `image_grid` | A benchmark: 400 pictures through `img()` |
| `scroll_bench` | A benchmark: frame times while scrolling 600 covers and 50,000 files |

## Build and test

Building needs Rust, `pkg-config` and the XKB keyboard data (for the
keyboard crate's build script). The tests also need a system font. No test
needs a GPU or a running desktop.

```sh
git clone https://github.com/Mars7x/Skaera
cd Skaera
cargo test --workspace
```

CI runs clippy with warnings as errors, and the whole test suite, on every
push.

## Contributing

- **Format only what you change.** Run `cargo fmt` on your own files, never
  over the whole tree (`cargo fmt --all`): the code from GPUI and `vendor/`
  isn't rustfmt-clean, and a blanket format would bury real changes.
- **Comment every workaround** with why it is there and when it can go.
- **Changes to vendored crates** (`vendor/`) are listed in that crate's
  `PATCHES.md`.
- **One change per commit**, with a message that says what changed and why.
- **Interface changes start as mockups.** A change to how widgets look or
  behave is drawn as a few options first, and one is chosen before it is
  built ([docs/hig.md](docs/hig.md#principles)).
- **New widgets** are named plainly for what they are, have a picture and
  a screen-reader role and keys, and are listed in
  [docs/widgets.md](docs/widgets.md).

## Learn more

- [Architecture](docs/architecture.md): the crates, how a frame is drawn,
  views, keys and accessibility.
- [Widgets](docs/widgets.md): every widget, with what screen readers hear
  and which keys it takes.
- [Design guidelines](docs/hig.md): how to design an app on Skaera.
- [Pictures](docs/images.md), [sandboxing](docs/sandboxing.md) and
  [HDR](docs/hdr.md).
- [Changes from GPUI](docs/fork-changes.md), the [changelog](CHANGELOG.md)
  and the [roadmap](ROADMAP.md).

## Licence

MIT or Apache 2.0, at your choice. See [LICENSE-MIT](LICENSE-MIT) and
[LICENSE-APACHE](LICENSE-APACHE). Code that came from GPUI and other
projects keeps its own licence; [docs/licensing.md](docs/licensing.md) lists
each part.
