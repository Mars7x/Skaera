//! A benchmark: what a frame costs while scrolling, in a library of 600
//! game covers that scrolls as a page (as Cubby's) and a folder of 50,000
//! files in a list (as Jellyfiche's).
//!
//! Each view scrolls a mouse-wheel notch (40 points) a frame from the top,
//! to the bottom or for 600 frames, whichever comes first, then the window
//! stays still for a second. It prints, for each
//! view, how long building, laying out and painting a frame took (the
//! median, the 90th percentile and the slowest; with `SKAERA_MEASUREMENTS=1`
//! Skaera also prints each whole frame, the renderer's part included), how
//! many frames were drawn while still (none, if nothing asks for frames
//! once settled), and the process's memory, and quits.
//!
//! `cargo run --release -p skaera-examples --example scroll_bench`

use skaera::widgets::{
    GridLayout, GridView, Item, LazyRows, ListView, ScrollBar, ScrolledWindow, SelectionMode,
    Style, Windowing, collections::press_in,
};
use skaera::{
    App, Application, Bounds, Context, FocusHandle, ScrollHandle, SharedString,
    UniformListScrollHandle, Window, WindowBounds, WindowOptions, canvas, div, hsla, point,
    prelude::*, px, size,
};
use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

const COVERS: usize = 600;
const FILES: usize = 50_000;
/// A mouse-wheel notch.
const NOTCH: f32 = 40.;
/// The most frames each view scrolls for: about ten seconds at 60 Hz. The
/// 50,000 files would take ten minutes a notch a frame; this many frames
/// is plenty to time.
const MOST_FRAMES: usize = 600;
/// How long the window stays still after each view, counting frames.
const STILL: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, PartialEq)]
enum Shown {
    Library,
    Files,
}

enum Phase {
    /// Scrolling down a notch a frame.
    Scrolling,
    /// Left still since then, counting the frames drawn.
    Still(Instant, u32),
}

struct Bench {
    shown: Shown,
    phase: Phase,
    page: ScrollHandle,
    page_bar: ScrollBar,
    lazy: LazyRows,
    list: UniformListScrollHandle,
    list_bar: ScrollBar,
    focus: FocusHandle,
    names: Rc<Vec<SharedString>>,
    /// How long each frame took to build, lay out and paint.
    frames: Rc<RefCell<Vec<Duration>>>,
}

impl Bench {
    fn report(&self, still_frames: u32) {
        let mut frames = self.frames.borrow_mut();
        frames.sort();
        let at = |fraction: f64| {
            frames[((frames.len() - 1) as f64 * fraction) as usize].as_secs_f64() * 1000.
        };
        println!(
            "{}: {} frames scrolling, median {:.2} ms, p90 {:.2} ms, slowest {:.2} ms; {} drawn while still; resident {:.0} MB",
            match self.shown {
                Shown::Library => "library of 600 covers",
                Shown::Files => "list of 50,000 files",
            },
            frames.len(),
            at(0.5),
            at(0.9),
            at(1.),
            still_frames,
            resident_megabytes(),
        );
        frames.clear();
    }

    /// The handle scrolling the view shown.
    fn scroll(&self) -> ScrollHandle {
        match self.shown {
            Shown::Library => self.page.clone(),
            Shown::Files => self.list.0.borrow().base_handle.clone(),
        }
    }

    fn library(&self, style: &Style, window: &mut Window, cx: &mut App) -> skaera::AnyElement {
        let width = window.viewport_size().width.as_f32();
        let layout = GridLayout::spread_gaps(width - 48., 150., 230., 20., 24.);
        let covers = GridView::new(
            "library",
            Windowing::in_page(&self.lazy, &self.page),
            COVERS,
            layout,
            move |index, _, _| {
                let title: SharedString = format!("Game {index}").into();
                Item::new(
                    title.clone(),
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(10.))
                        .child(press_in(
                            ("press-in", index),
                            div().w(px(150.)).h(px(200.)).rounded(px(14.)).bg(hsla(
                                (index as f32 * 0.071) % 1.,
                                0.5,
                                0.45,
                                1.,
                            )),
                        ))
                        .child(div().truncate().child(title)),
                )
            },
        )
        .label("Library")
        .mode(SelectionMode::None)
        .single_click_activate(true)
        .fill(None)
        .build(style, window, cx);
        ScrolledWindow::new("library-page", &self.page, &self.page_bar)
            .child(
                div()
                    .px(px(24.))
                    .pt(px(20.))
                    .pb(px(40.))
                    .flex()
                    .flex_col()
                    .gap(px(20.))
                    .child(div().text_size(px(22.)).child("Library"))
                    .child(covers),
            )
            .build(style)
            .into_any_element()
    }

    fn files(&self, style: &Style, window: &mut Window, cx: &mut App) -> skaera::AnyElement {
        let names = self.names.clone();
        let base = self.list.0.borrow().base_handle.clone();
        let list = ListView::new("files", &self.list, FILES, 44., {
            let names = names.clone();
            move |index, _, _| {
                let name = names[index].clone();
                Item::new(
                    name.clone(),
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .px(px(12.))
                        .child(
                            div()
                                .size(px(28.))
                                .rounded(px(6.))
                                .bg(hsla(0.6, 0.4, 0.5, 1.)),
                        )
                        .child(div().flex_1().min_w_0().truncate().child(name))
                        .child(div().text_size(px(13.)).child("12 kB")),
                )
            }
        })
        .label("Files")
        .mode(SelectionMode::Multiple)
        .focus(&self.focus)
        .names(move |at| names[at].clone())
        .padding(6., 8., 24.)
        .build(style, window, cx);
        ScrolledWindow::new("area", &base, &self.list_bar)
            .list(list)
            .build(style)
            .into_any_element()
    }
}

impl Render for Bench {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let started = Instant::now();
        match &mut self.phase {
            Phase::Scrolling => {
                let scroll = self.scroll();
                let offset = scroll.offset();
                let bottom = -scroll.max_offset().height;
                let timed = self.frames.borrow().len();
                if (offset.y <= bottom && timed > 0) || timed >= MOST_FRAMES {
                    self.phase = Phase::Still(Instant::now(), 0);
                } else {
                    scroll.set_offset(point(offset.x, (offset.y - px(NOTCH)).max(bottom)));
                }
                window.request_animation_frame();
            }
            Phase::Still(_, frames) => {
                *frames += 1;
            }
        }

        let style = cx.global::<Style>().clone();
        let view = match self.shown {
            Shown::Library => self.library(&style, window, cx),
            Shown::Files => self.files(&style, window, cx),
        };
        let frames = self.frames.clone();
        let scrolling = matches!(self.phase, Phase::Scrolling);
        div()
            .size_full()
            .bg(style.pane)
            .text_color(style.text)
            .child(view)
            // Painted last: the frame's work is done by then.
            .child(
                canvas(
                    |_, _, _| {},
                    move |_, _, _, _| {
                        if scrolling {
                            frames.borrow_mut().push(started.elapsed());
                        }
                    },
                )
                .absolute()
                .size_0(),
            )
    }
}

fn resident_megabytes() -> f64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|status| {
            status
                .lines()
                .find_map(|line| line.strip_prefix("VmRSS:"))
                .and_then(|value| value.trim().trim_end_matches(" kB").trim().parse().ok())
        })
        .map_or(0., |kilobytes: f64| kilobytes / 1024.)
}

fn main() {
    skaera::sandbox::dispatch();
    env_logger::init();
    Application::new()
        .with_assets(skaera::widgets::icons::Assets)
        .run(|cx: &mut App| {
            skaera::widgets::init(cx, skaera::widgets::Desktop::read());
            let bounds = Bounds::centered(None, size(px(1280.), px(800.)), cx);
            let bench = cx
                .open_window(
                    WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(bounds)),
                        ..Default::default()
                    },
                    |_, cx| {
                        cx.new(|cx| Bench {
                            shown: Shown::Library,
                            phase: Phase::Scrolling,
                            page: ScrollHandle::new(),
                            page_bar: ScrollBar::default(),
                            lazy: LazyRows::default(),
                            list: UniformListScrollHandle::default(),
                            list_bar: ScrollBar::default(),
                            focus: cx.focus_handle(),
                            names: Rc::new(
                                (0..FILES)
                                    .map(|at| format!("photo-{at:05}.jpg").into())
                                    .collect(),
                            ),
                            frames: Rc::default(),
                        })
                    },
                )
                .unwrap();
            // Moves on from a view once it has been still for a while, and
            // gives up after two minutes (the compositor sends no frames
            // while the screen is locked).
            let started = Instant::now();
            cx.spawn(async move |cx| {
                loop {
                    if started.elapsed() > Duration::from_secs(120) {
                        eprintln!("gave up after 120 s");
                        cx.update(|cx| cx.quit()).ok();
                        break;
                    }
                    cx.background_executor()
                        .timer(Duration::from_millis(100))
                        .await;
                    let done = bench
                        .update(cx, |bench, _, cx| {
                            let Phase::Still(since, frames) = bench.phase else {
                                return false;
                            };
                            if since.elapsed() < STILL {
                                return false;
                            }
                            bench.report(frames);
                            match bench.shown {
                                Shown::Library => {
                                    bench.shown = Shown::Files;
                                    bench.phase = Phase::Scrolling;
                                    cx.notify();
                                    false
                                }
                                Shown::Files => true,
                            }
                        })
                        .unwrap_or(true);
                    if done {
                        cx.update(|cx| cx.quit()).ok();
                        break;
                    }
                }
            })
            .detach();
        });
}
