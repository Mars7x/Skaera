//! The smallest Skaera app: a window with a count and a button that adds
//! to it. The README shows this file.
//!
//! `cargo run -p skaera-examples --example hello`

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
