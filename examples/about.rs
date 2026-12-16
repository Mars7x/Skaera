//! An About dialog: an app's icon, name, version and tagline, with What's
//! new read from a changelog, System details to copy, and Credits. It opens
//! again from the button behind it once closed.
//!
//! `cargo run -p skaera-examples --example about`

use skaera::widgets::about::{self, CreditGroup};
use skaera::widgets::motion::{self, Presence};
use skaera::widgets::{AboutDialog, Button, Style};
use skaera::{
    App, Application, Bounds, Context, Window, WindowBounds, WindowOptions, div, prelude::*, px,
    size,
};

/// A changelog as an app keeps one, in Keep a Changelog's shape.
const CHANGELOG: &str = "# Changelog

## [0.2.0] - 2026-12-06

### Added

- **About:** the app's version, what's new, the system it runs on and
  what it's built on, from one shared dialog.

### Fixed

- Pages slide back to where they were.

## [0.1.0] - 2026-11-01

### Added

- Everything else.
";

struct Example {
    open: bool,
    shown: Presence<()>,
}

impl Render for Example {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        if self.shown.sync(self.open.then_some(&()), motion::animate(cx)) {
            motion::next_frame(window);
        }
        let view = cx.entity().downgrade();
        let dialog = self.shown.shown().map(|(_, phase)| {
            let view = view.clone();
            AboutDialog::new("about")
                .icon_element(
                    div()
                        .size_full()
                        .rounded(px(16.))
                        .bg(style.accent),
                )
                .name("Example")
                .version("0.2.0")
                .tagline("Shows what the widgets can do")
                .release_notes(about::recent_changes(CHANGELOG, 8, 3))
                .system_details(about::system_details("Example 0.2.0", window, cx))
                .developer("The widgets' authors")
                .credits([
                    CreditGroup::new(
                        "Interface and graphics",
                        ["Skaera, started from Zed's GPUI, and blade"],
                    ),
                    CreditGroup::new("Icons and typography", ["Lucide icons and Inter"]),
                ])
                .legal("Free software under the MIT or Apache 2.0 licence.")
                .phase(phase)
                .on_close(move |_, cx| {
                    view.update(cx, |this, cx| {
                        this.open = false;
                        cx.notify();
                    })
                    .ok();
                })
        });
        div()
            .size_full()
            .bg(style.main)
            .text_color(style.text)
            .font_family(style.font.clone())
            .flex()
            .items_center()
            .justify_center()
            .child(
                Button::new("open")
                    .primary()
                    .label("About Example")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.open = true;
                        cx.notify();
                    }))
                    .build(&style),
            )
            .children(dialog)
    }
}

fn main() {
    skaera::sandbox::dispatch();
    Application::new()
        .with_assets(skaera::widgets::icons::Assets)
        .run(|cx: &mut App| {
            skaera::widgets::init(cx, skaera::widgets::Desktop::read());
            let bounds = Bounds::centered(None, size(px(720.), px(560.)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    ..Default::default()
                },
                |window, cx| {
                    cx.new(|cx| {
                        cx.observe_window_appearance(window, |_, window, cx| {
                            Style::follow_window(window, cx);
                        })
                        .detach();
                        Example {
                            open: true,
                            shown: Presence::new(),
                        }
                    })
                },
            )
            .unwrap();
        });
}
