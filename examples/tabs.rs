//! A window of tabs: drag them along the strip, throw them, or pull one out of
//! the window to give it its own.
//!
//! `cargo run -p skaera-examples --example tabs`

use skaera::widgets::focus::Ring;
use skaera::widgets::navigation::{DraggedTab, Tab, TabBar, TabBarState, TabPart};
use skaera::widgets::style::{radius, size, space};
use skaera::widgets::{HeaderBar, Style, window};
use skaera::{
    App, Application, Bounds, Context, SharedString, Window, WindowBackgroundAppearance,
    WindowBounds, WindowDecorations, WindowOptions, div, prelude::*, px,
};

struct Tabs {
    tabs: Vec<SharedString>,
    shown: usize,
    made: usize,
    bar: TabBarState,
    ring: Ring,
}

impl Tabs {
    fn new(tabs: Vec<SharedString>) -> Tabs {
        Tabs {
            tabs,
            shown: 0,
            made: 0,
            bar: TabBarState::default(),
            ring: Ring::default(),
        }
    }

    fn close(&mut self, index: usize) {
        self.tabs.remove(index);
        if index < self.shown || self.shown == self.tabs.len() {
            self.shown = self.shown.saturating_sub(1);
        }
    }
}

fn options(cx: &App) -> WindowOptions {
    let bounds = Bounds::centered(None, skaera::size(px(720.), px(460.)), cx);
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_background: WindowBackgroundAppearance::Transparent,
        window_decorations: Some(WindowDecorations::Client),
        ..Default::default()
    }
}

impl Render for Tabs {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        self.ring.begin();
        let floating = window::floating(w);
        window::set_inset(floating, w);
        let inset = if floating { 2. * size::RESIZE_INSET } else { 0. };
        let width = f32::from(w.viewport_size().width) - inset - 2. * space::M;
        let view = cx.entity().downgrade();
        let bar = self.tabs.iter().fold(
            TabBar::new("tabs", &self.bar, width).active(self.shown).below(space::S),
            |bar, name| bar.tab(Tab::new(name.clone(), name.clone()).icon("folder")),
        );
        let bar = bar
            .on_activate(cx.listener(|s, index: &usize, _, cx| {
                s.shown = *index;
                cx.notify();
            }))
            .on_close(cx.listener(|s, index: &usize, _, cx| {
                s.close(*index);
                cx.notify();
            }))
            .on_move(cx.listener(|s, (from, to): &(usize, usize), _, cx| {
                let shown = s.tabs[s.shown].clone();
                let tab = s.tabs.remove(*from);
                s.tabs.insert(*to, tab);
                s.shown = s.tabs.iter().position(|name| *name == shown).unwrap_or(0);
                cx.notify();
            }))
            .on_new({
                let view = view.clone();
                move |_, cx| {
                    let _ = view.update(cx, |s, cx| {
                        s.made += 1;
                        s.tabs.push(format!("New {}", s.made).into());
                        s.shown = s.tabs.len() - 1;
                        cx.notify();
                    });
                }
            })
            .on_detach(
                |_, cx| options(cx),
                move |tab: &DraggedTab, window, cx| {
                    let name = tab.tab.name.clone();
                    let _ = view.update(cx, |s, cx| {
                        if let Some(index) = s.tabs.iter().position(|other| *other == name) {
                            s.close(index);
                        }
                        cx.notify();
                    });
                    window.replace_root(cx, |_, _| Tabs::new(vec![name]));
                },
            )
            .build_with(&style, |part, el| {
                let (id, corners) = match part {
                    TabPart::Tab(index) => (self.tabs[index].clone(), radius::BUTTON - 3.),
                    TabPart::List => ("list".into(), radius::BUTTON),
                    TabPart::New => ("new".into(), radius::BUTTON),
                };
                self.ring.control(el, id.into(), corners, cx)
            });
        let shown = self.tabs.get(self.shown).cloned().unwrap_or_default();
        let page = div()
            .size_full()
            .flex()
            .flex_col()
            .bg(style.main)
            .text_color(style.text)
            .font_family(style.font.clone())
            .child(HeaderBar::new("header").title("Tabs"))
            .child(div().px(px(space::M)).child(bar))
            .child(div().flex_1().flex().items_center().justify_center().child(shown))
            .child(self.ring.overlay(w.focus_visible(), cx.animations_enabled()));
        window::frame(window::surface(page, floating, &style), floating, &style)
    }
}

fn main() {
    skaera::sandbox::dispatch();
    Application::new()
        .with_assets(skaera::widgets::icons::Assets)
        .run(|cx: &mut App| {
            skaera::widgets::init(cx, skaera::widgets::Desktop::read());
            let names = ["Home", "Documents", "Pictures", "Music"];
            let tabs = names.map(SharedString::from).to_vec();
            cx.open_window(options(cx), |_, cx| cx.new(|_| Tabs::new(tabs)))
                .unwrap();
        });
}
