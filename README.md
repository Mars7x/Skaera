<h1 align="center">Skaera</h1>

<p align="center">A UI toolkit for Linux Wayland apps, written in Rust.</p>

<p align="center">
  <a href="https://github.com/Mars7x/skaera/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/Mars7x/skaera/ci.yml?branch=main&style=flat-square&label=CI" alt="CI"></a>
  <img src="https://img.shields.io/badge/license-MIT%20or%20Apache--2.0-blue?style=flat-square" alt="License: MIT or Apache-2.0">
  <img src="https://img.shields.io/badge/written%20in-pure%20Rust-orange?style=flat-square" alt="Written in pure Rust">
</p>

Skaera is the toolkit behind [Skiff](https://github.com/Mars7x/Skiff) and
Aera. It draws on the GPU with Vulkan, talks to the compositor directly over
Wayland, and comes with a full set of widgets, so an app can be built from
ready-made pieces or draw everything itself.

## Features

- **Fast on the GPU.** Every window is drawn with Vulkan and handed to the
  compositor without copying. Only what changed is redrawn and sent, and a
  window that isn't changing uses no CPU at all.
- **Made for Wayland.** Native popups and menus, drag and drop, the
  clipboard, touch, fractional scaling, monitor hotplug, and the desktop's
  light or dark style, accent colour and reduced-motion setting.
- **A complete widget set.** Header bars, sidebars, split and navigation
  views, buttons, text fields, switches, sliders, menus and popovers,
  lists and grids, dialogs, preferences, toasts and more, all adapting from
  desktop to phone-sized windows.
- **Good-looking by default.** Frosted-glass blur, soft shadows, rounded
  corners that clip cleanly, smooth spring animations, and crisp text and
  icons at any scale.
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
0.2.2. It keeps GPUI's programming model:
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

## Use it

Add Skaera to your app's `Cargo.toml`:

```toml
[dependencies]
skaera = { git = "https://github.com/Mars7x/skaera", tag = "v0.1.0" }
```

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

Call `skaera::sandbox::dispatch()` first in `main`. Without it, a release
build won't open pictures from outside the app.

## Examples

```sh
cargo run -p skaera-examples --example hello
```

The other examples:
- **Layout and controls:** `controls`, `inputs`, `navigation`, `header_bar`
- **Menus and dialogs:** `menus`, `dialogs`, `preferences`, `about`
- **Content:** `collections`, `feedback`, `image_grid`, `text_input`
- **Effects:** `backdrop_blur`, `window_shadow`, `hdr`
- **Benchmark:** `scroll_bench`

## Build

You need Rust; `rust-toolchain.toml` picks the version (1.100). To run the
tests you also need `pkg-config`, the XKB keyboard data and a system font.
No test needs a GPU.

```sh
git clone https://github.com/Mars7x/skaera
cd skaera
cargo test --workspace
```

CI runs clippy with warnings as errors and the full test suite on every
push. Don't run `cargo fmt` over the whole tree: the code from GPUI and
`vendor/` isn't rustfmt-clean, and a blanket format would bury real
changes.

## Learn more

- [Architecture](docs/architecture.md): how the crates fit together and how
  a frame is made.
- [Design guidelines](docs/hig.md): how to design an app on Skaera.
- [Widgets](docs/widgets.md), [pictures](docs/images.md),
  [sandboxing](docs/sandboxing.md) and [HDR](docs/hdr.md).
- [Changelog](CHANGELOG.md) and [roadmap](ROADMAP.md).

## Licence

MIT or Apache 2.0, at your choice. See [LICENSE-MIT](LICENSE-MIT) and
[LICENSE-APACHE](LICENSE-APACHE). Code that came from GPUI and other
projects keeps its own licence; [docs/licensing.md](docs/licensing.md) lists
each part.
