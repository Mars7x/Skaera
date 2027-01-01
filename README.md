<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/logo/skaera-dark.svg">
    <img src="docs/logo/skaera.svg" width="128" height="128" alt="">
  </picture>
</p>

<h1 align="center">Skaera</h1>

<p align="center">A toolkit for building Linux and iOS apps in Rust.</p>

Skaera draws an app's windows, buttons, menus and everything else you see. It
comes with a full set of ready-made widgets that fit a desktop, a laptop or a
phone.

Skaera is written in Rust. It runs on Linux with Wayland and on iOS, from the same code
and with the same look. These apps are built with it:

- [Jellyfiche](https://github.com/Mars7x/Jellyfiche), a file manager
- [Cubby](https://github.com/Mars7x/Cubby), a game launcher
- [Henday](https://github.com/Mars7x/Henday), a calendar, on Linux and iPhones
- [Frogspawn](https://github.com/Mars7x/Frogspawn), a Minecraft launcher

## Features

- Widgets for a whole app: header bars, sidebars, tabs, buttons, text fields, menus,
  dialogs, lists, grids, calendars, settings pages and more
- Layouts that change from desktop to phone size on their own
- Light and dark styles that follow the system, with the desktop's accent colour
- Touch, with text selection, swipes and sheets, haptics on iPhones, and iOS's own keyboard
  and file picker
- Full keyboard use, and names and roles for screen readers
- Text in every language, including right-to-left scripts and colour emoji
- Pictures in PNG, JPEG, WebP, GIF, SVG, ICO and JPEG XL, with harmful files kept
  away from the app
- HDR pictures on HDR displays, on Linux
- An icon set of its own, Skaera Icons

## Install

You need:

- [Rust](https://rustup.rs) 1.98 or later
- for Linux, a Wayland desktop, a graphics card with a Vulkan driver, `pkg-config` and the
  XKB keyboard data, which most desktops have
- for iOS, an iPhone with iOS 15 or later, and a Mac to build on. GitHub's are free for
  public projects ([Building without a Mac](docs/ios.md#building-without-a-mac))

Add the [latest release](https://github.com/Mars7x/Skaera/releases/latest) to your
app's `Cargo.toml`:

```toml
[dependencies]
skaera = { git = "https://github.com/Mars7x/Skaera", tag = "v0.2.40" }
```

While a release's number starts with 0, the middle number goes up when your app may have
to change, and the last one when it doesn't. Your app stays on the one you name until you
change it. What changed in each is in [CHANGELOG.md](CHANGELOG.md).

To try your own changes to Skaera in an app, add this to the end of the app's
`Cargo.toml`, with Skaera checked out beside it:

```toml
[patch."https://github.com/Mars7x/Skaera"]
skaera = { path = "../skaera/crates/skaera" }
```

## Your first app

This opens a window with a button that counts its clicks. It's
[examples/hello.rs](examples/hello.rs).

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

What the parts do:

- `skaera::sandbox::dispatch()` comes first in `main`. It lets Skaera open
  pictures in separate, locked-down processes.
- `with_assets` gives the app the widgets' icons.
- `skaera::widgets::init` reads the system's style and keeps following it.
- `Counter` is a view: something that knows how to draw itself. Its `render`
  returns what the window shows.
- `cx.notify()` says the view changed, so the window is drawn again.

## Examples

Each example opens one window. To run one on Linux:

```sh
git clone https://github.com/Mars7x/Skaera
cd Skaera
cargo run -p skaera-examples --example hello
```

`hello`, `text_input` and `calendar` are built for iPhones too, by
[a workflow](.github/workflows/ios.yml) you can copy for your own app.

| Example | Shows |
| --- | --- |
| `hello` | The smallest app, shown above |
| `controls` | Buttons, the switch, the spinner, a progress bar and a toggle group, with the focus ring |
| `inputs` | Entries, search, checks and radios, a link, spin buttons, a slider, an expander row |
| `navigation` | A split view with its sidebar, view switchers, pages, a clamp and a path bar, narrowing to a phone's width |
| `tabs` | Reorder tabs by dragging or throwing them, or pull a tab out into its own window |
| `header_bar` | The window frame and header bar |
| `menus` | Menu buttons, a split button, a popover card and context menus |
| `dialogs` | Toasts, a form dialog, alerts, a file conflict and the shortcuts dialog |
| `preferences` | Settings rows, a page and a preferences dialog |
| `about` | An About dialog |
| `collections` | 800 files as a grid, a list and a table, a page of covers, and drag and drop |
| `calendar` | A whole calendar of sample events: month, week and agenda, adding and changing events, narrowing to a phone's width |
| `feedback` | A banner, tooltips, avatars, badges and tags, progress rows and a status page |
| `text_input` | A page of text fields: a line, a password, and several lines |
| `game` | What a game's window needs: the pointer held, the screen kept on, files of one type and faces in a menu |
| `backdrop_blur` | Frosted glass over busy art |
| `window_shadow` | A window that draws its own frame and shadow |
| `hdr` | HDR pictures beside the normal interface, to check on an HDR display |
| `image_grid` | A benchmark: 400 pictures through `img()` |
| `scroll_bench` | A benchmark: frame times while scrolling 600 covers and 50,000 files |

## Good to know

- On [iOS](docs/ios.md) Skaera is new. It's for apps you install on your own devices, not
  for the App Store so far, and VoiceOver can't read them yet.
- There's no X11, macOS, Windows or Android version.
- A new release may change how something is called. The [changelog](CHANGELOG.md)
  says what's different.
- Skaera started from [GPUI](https://github.com/zed-industries/zed/tree/main/crates/gpui)
  0.2.2, the toolkit of the Zed editor. [Changes from GPUI](docs/fork-changes.md)
  lists what's different.

## Documentation

- [Widgets](docs/widgets.md): every widget and how to use it
- [Design guidelines](docs/hig.md): how to lay out an app
- [Architecture](docs/architecture.md): how Skaera works, and how to build, test
  and change it
- [Pictures](docs/images.md), [HDR](docs/hdr.md) and
  [sandboxing](docs/sandboxing.md)
- [iOS](docs/ios.md): how it works there, and how to build an app without a Mac
- [Roadmap](ROADMAP.md): what's missing
- [Changelog](CHANGELOG.md): what changed, newest first

## Licence

MIT or Apache 2.0, at your choice. See [LICENSE-MIT](LICENSE-MIT) and
[LICENSE-APACHE](LICENSE-APACHE). Parts that came from other projects
keep their own licences, listed in [Licensing](docs/licensing.md).
