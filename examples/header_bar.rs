//! A window drawn with the widgets' frame and header bar: drag the header to
//! move the window, double click it, right click it, and resize the window
//! from its edges. The window buttons follow the desktop's settings. As the
//! window narrows, the tools beside them go, the least important first.
//!
//! `cargo run -p skaera-examples --example header_bar`

use skaera::widgets::{Fitting, HeaderBar, Style, window};
use skaera::{
    App, Application, Bounds, Context, ScrollHandle, Window, WindowBackgroundAppearance,
    WindowBounds, WindowDecorations, WindowOptions, div, prelude::*, px, size,
};

struct Example {
    scroll: ScrollHandle,
}

impl Render for Example {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        let floating = window::floating(window);
        window::set_inset(floating, window);
        let tools = [
            ("search", "system-search", "Search", 4),
            ("list", "list", "Show as a list", 3),
            ("grid", "grid", "Show as a grid", 2),
            ("about", "help-about", "About", 1),
        ];
        let tools = tools.into_iter().fold(
            Fitting::new("tools", 6.).at_end(),
            |tools, (id, glyph, label, importance)| {
                let look = window::Look::default();
                let tool = window::round_button(id, glyph, label, look, &style);
                tools.item(id, importance, tool)
            },
        );
        let header = HeaderBar::new("header")
            .px(px(12.))
            .gap(px(8.))
            .start(skaera::widgets::window::round_button(
                "back",
                "view-refresh",
                "Refresh",
                window::Look::default(),
                &style,
            ))
            .end(tools)
            .title(
                div()
                    .text_size(px(15.))
                    .font_weight(skaera::FontWeight::SEMIBOLD)
                    .child("Header bar"),
            );
        let page = div()
            .flex_1()
            .min_h_0()
            .relative()
            .child(
                div()
                    .id("page")
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .p(px(16.))
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .children((1..=40).map(|row| {
                        div()
                            .h(px(44.))
                            .px(px(12.))
                            .flex()
                            .items_center()
                            .rounded(px(8.))
                            .bg(style.sidebar)
                            .child(format!("Row {row}"))
                    })),
            )
            // Drawn after the page, so it falls over what scrolls under
            // the header.
            .child(window::header_shadow("page-shadow", self.scroll.clone(), &style));
        let surface = div()
            .id("surface")
            .size_full()
            .flex()
            .flex_col()
            .bg(style.main)
            .text_color(style.text)
            .font_family(style.font.clone())
            .child(header)
            .child(page);
        window::frame(window::surface(surface, floating, &style), floating, &style)
    }
}

fn main() {
    skaera::sandbox::dispatch();
    Application::new()
        .with_assets(skaera::widgets::icons::Assets)
        .run(|cx: &mut App| {
            skaera::widgets::init(cx, skaera::widgets::Desktop::read());
            let bounds = Bounds::centered(None, size(px(640.), px(480.)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_background: WindowBackgroundAppearance::Transparent,
                    window_decorations: Some(WindowDecorations::Client),
                    ..Default::default()
                },
                |window, cx| {
                    cx.new(|cx| {
                        cx.observe_window_appearance(window, |_, window, cx| {
                            Style::follow_window(window, cx);
                        })
                        .detach();
                        Example {
                            scroll: ScrollHandle::new(),
                        }
                    })
                },
            )
            .unwrap();
        });
}
