//! What a game's window asks of the desktop: the pointer held while it's
//! played, the screen kept on, and files of one type to choose from.
//!
//! `cargo run -p skaera-examples --example game`
//!
//! A click in the window, or Enter, plays: move the mouse to look round.
//! Escape stops, with the pointer back in the middle.

use skaera::widgets::menu::{Menu, MenuButton, MenuItem};
use skaera::widgets::{Button, Style};
use skaera::{
    App, Application, Bounds, Context, FileType, FocusHandle, KeyDownEvent, MouseButton,
    PathPromptOptions, Pixels, Point, PointerLockEvent, RenderImage, Window, WindowBounds,
    WindowOptions, div, point, prelude::*, px, size,
};
use std::sync::Arc;

struct Game {
    focus: FocusHandle,
    playing: bool,
    /// How far it's looked round, by the desktop's pointer speed and raw.
    looked: Point<Pixels>,
    raw: Point<Pixels>,
    chosen: String,
    face: Arc<RenderImage>,
}

impl Game {
    fn play(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let game = cx.entity().downgrade();
        let held = window.lock_pointer(move |event, window, cx| {
            println!("{event:?}");
            game.update(cx, |game, cx| {
                match *event {
                    PointerLockEvent::Locked => game.playing = true,
                    PointerLockEvent::Moved { by, raw } => {
                        game.looked += by;
                        game.raw += raw;
                    }
                    PointerLockEvent::Unlocked => {
                        game.playing = false;
                        window.keep_screen_on(false);
                    }
                }
                cx.notify();
            })
            .ok();
        });
        let on = held && window.keep_screen_on(true);
        println!("can hold the pointer: {held}, can keep the screen on: {on}");
    }

    fn stop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let middle = window.viewport_size().center();
        window.unlock_pointer(Some(middle), cx);
        window.keep_screen_on(false);
        self.playing = false;
        println!("stopped");
        cx.notify();
    }

    fn choose(&mut self, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths_of(
            PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some("Add".into()),
            },
            [FileType::new("Mods", ["jar"]), FileType::any("All files")],
        );
        cx.spawn(async move |game, cx| {
            let chosen = format!("{:?}", chosen.await);
            println!("{chosen}");
            game.update(cx, |game, cx| {
                game.chosen = chosen;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl Render for Game {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        let game = cx.entity();
        let players = Menu::new()
            .item(MenuItem::new("alex", "Alex").picture(self.face.clone()))
            .item(MenuItem::new("sam", "Sam").picture(self.face.clone()))
            .item(MenuItem::new("add", "Add an account").icon("list-add"));
        div()
            .size_full()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|game, event: &KeyDownEvent, window, cx| {
                match event.keystroke.key.as_str() {
                    "enter" if !game.playing => game.play(window, cx),
                    "escape" if game.playing => game.stop(window, cx),
                    "o" => game.choose(cx),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|game, _, window, cx| {
                    println!("pressed");
                    if !game.playing {
                        game.play(window, cx);
                    }
                }),
            )
            .flex()
            .flex_col()
            .gap(px(12.))
            .items_center()
            .justify_center()
            .bg(style.main)
            .text_color(style.text)
            .child(if self.playing {
                "Escape stops"
            } else {
                "Click or press Enter to play"
            })
            .child(format!(
                "Looked {:.0}, {:.0} (raw {:.0}, {:.0})",
                f32::from(self.looked.x),
                f32::from(self.looked.y),
                f32::from(self.raw.x),
                f32::from(self.raw.y),
            ))
            .child(self.chosen.clone())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        MenuButton::new("players")
                            .label("Players")
                            .menu(players),
                    )
                    .child(
                        Button::new("choose")
                            .label("Choose a mod")
                            .on_click(move |_, _, cx| game.update(cx, |game, cx| game.choose(cx)))
                            .build(&style),
                    ),
            )
    }
}

/// A face, eight pixels wide: hair, skin and two eyes.
fn face() -> Arc<RenderImage> {
    let face = image::RgbaImage::from_fn(8, 8, |x, y| match (x, y) {
        // Blue, green, red, as frames are kept.
        (_, 0..=1) | (0 | 7, 2) => image::Rgba([38, 62, 96, 255]),
        (1 | 6, 4) => image::Rgba([240, 240, 240, 255]),
        (2 | 5, 4) => image::Rgba([170, 90, 60, 255]),
        (3..=4, 6) => image::Rgba([90, 100, 170, 255]),
        _ => image::Rgba([125, 165, 214, 255]),
    });
    Arc::new(RenderImage::new(vec![image::Frame::new(face)]))
}

fn main() {
    // First: pictures are decoded in sandboxed copies of this program.
    skaera::sandbox::dispatch();
    Application::new()
        .with_assets(skaera::widgets::icons::Assets)
        .run(|cx: &mut App| {
            skaera::widgets::init(cx, skaera::widgets::Desktop::read());
            let bounds = Bounds::centered(None, size(px(640.), px(420.)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    ..Default::default()
                },
                |window, cx| {
                    cx.new(|cx| {
                        let focus = cx.focus_handle();
                        window.focus(&focus);
                        Game {
                            focus,
                            playing: false,
                            looked: point(px(0.), px(0.)),
                            raw: point(px(0.), px(0.)),
                            chosen: String::new(),
                            face: face(),
                        }
                    })
                },
            )
            .unwrap();
        });
}
