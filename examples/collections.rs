//! Widget group e, collections: 800 files as a grid, a list or a column
//! view, each in a scrolled window with its overlay scrollbar and edge
//! shadows; 300 game covers in a page that scrolls as a whole, lifting
//! under the pointer; and drag and drop.
//!
//! Choose in the files with presses (Ctrl adds or takes away, Shift
//! extends) and with a rubber band drawn on empty space; move with the
//! arrows, Home, End and the page keys (Shift extends, Ctrl moves alone,
//! Ctrl+Space toggles), type a name's first letters, Ctrl+A for all and
//! Escape for none; Enter or a double click opens. "Select" turns on the
//! checks over the pictures. Drag files onto a folder: the folder rings
//! in the accent, and the drag shows how many go and where. The Empty
//! folder tab shows a whole view as a drop target.
//!
//! Only the rows in view are built: scroll the 800 quickly, or narrow the
//! window to a phone's width, where the grid holds fewer across and the
//! column view keeps only its name and type.
//!
//! `cargo run -p skaera-examples --example collections`

use skaera::widgets::navigation::breakpoints::{self, Layout};
use skaera::widgets::{
    Column, ColumnView, DragIcon, DropZone, GridLayout, GridView, Item, LazyRows, ListView,
    ScrollBar, ScrolledWindow, Selection, SelectionChange, SelectionMode, SortOrder, Style, Toggle,
    ToggleGroup, Windowing, collections::lift, focus::Ring,
};
use skaera::{
    App, Application, Bounds, Context, DragMoveEvent, FocusHandle, FontWeight, Hsla, Render,
    ScrollHandle, SharedString, UniformListScrollHandle, Window, WindowBounds, WindowOptions, div,
    hsla, prelude::*, px, size,
};
use std::rc::Rc;

const FILES: usize = 800;
const GAMES: usize = 300;

/// One file: its name, whether it's a folder, its size, and its colour.
#[derive(Clone)]
struct File {
    name: SharedString,
    folder: bool,
    size: u64,
    hue: f32,
}

/// What's dragged: the files, and where they came from.
#[derive(Clone)]
struct Dragged {
    files: Vec<usize>,
}

/// What follows the pointer.
struct DragPreview {
    count: usize,
    hues: Vec<f32>,
    target: Option<SharedString>,
}

impl Render for DragPreview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        let card = |hue: f32| div().size_full().bg(picture(hue));
        let label = match &self.target {
            Some(folder) => format!("Move to {folder}"),
            None => format!("{} files", self.count),
        };
        DragIcon::new(card(self.hues[0]), (52., 64.))
            .behind(self.hues.iter().skip(1).map(|hue| card(*hue)))
            .count(self.count)
            .label(label)
            .build(&style)
    }
}

fn picture(hue: f32) -> Hsla {
    hsla(hue, 0.45, 0.45, 1.)
}

#[derive(Clone, Copy, PartialEq)]
enum Shown {
    Grid,
    List,
    Columns,
    Library,
    Empty,
}

struct Gallery {
    files: Rc<Vec<File>>,
    keys: Vec<usize>,
    selection: Selection<usize>,
    shown: Shown,
    select_mode: bool,
    sorted: Option<(usize, SortOrder)>,
    scroll: UniformListScrollHandle,
    bar: ScrollBar,
    page: ScrollHandle,
    page_bar: ScrollBar,
    lazy: LazyRows,
    focus: FocusHandle,
    ring: Ring,
    keyboard: bool,
    drop_target: Option<usize>,
    said: SharedString,
}

impl Gallery {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus);
        let words = [
            "harbour", "aurora", "ferry", "reine", "hamnoy", "packing", "budget", "route",
            "northern", "fishing",
        ];
        let files = (0..FILES)
            .map(|at| {
                let folder = at % 9 == 0;
                File {
                    name: if folder {
                        format!("{} trip {at}", words[at % words.len()]).into()
                    } else {
                        format!("{}-{at:03}.jpg", words[at % words.len()]).into()
                    },
                    folder,
                    size: (at as u64 * 7919) % 20_000_000,
                    hue: (at as f32 * 0.137) % 1.,
                }
            })
            .collect();
        Gallery {
            files: Rc::new(files),
            keys: (0..FILES).collect(),
            selection: Selection::new(SelectionMode::Multiple),
            shown: Shown::Grid,
            select_mode: false,
            sorted: Some((0, SortOrder::Ascending)),
            scroll: UniformListScrollHandle::default(),
            bar: ScrollBar::default(),
            page: ScrollHandle::new(),
            page_bar: ScrollBar::default(),
            lazy: LazyRows::default(),
            focus,
            ring: Ring::default(),
            keyboard: false,
            drop_target: None,
            said: "Nothing yet".into(),
        }
    }

    fn sort(&mut self, column: usize) {
        self.sorted = match self.sorted {
            Some((at, SortOrder::Ascending)) if at == column => Some((at, SortOrder::Descending)),
            _ => Some((column, SortOrder::Ascending)),
        };
        let files = self.files.clone();
        let (column, order) = self.sorted.unwrap_or((0, SortOrder::Ascending));
        self.keys.sort_by(|a, b| {
            let (a, b) = (&files[*a], &files[*b]);
            let by = if column == 1 {
                a.size.cmp(&b.size)
            } else {
                a.name.cmp(&b.name)
            };
            if order == SortOrder::Descending {
                by.reverse()
            } else {
                by
            }
        });
    }

    /// File item `index` (in the order shown), as the views draw it.
    fn item(&mut self, index: usize, style: &Style, cx: &mut Context<Self>) -> Item {
        let key = self.keys[index];
        let file = self.files[key].clone();
        let selected = self.selection.is_selected(&key);
        let target = self.drop_target == Some(key);
        let size_text: SharedString = if file.folder {
            "Folder".into()
        } else {
            format!("{:.1} MB", file.size as f64 / 1e6).into()
        };
        let picture_box = |edge: f32| {
            div()
                .size(px(edge))
                .rounded(px(edge / 5.))
                .bg(if file.folder {
                    style.accent.opacity(0.22)
                } else {
                    picture(file.hue)
                })
        };
        // Dragged from any file; a folder takes a drop.
        let dragged = Dragged {
            files: if selected {
                self.keys
                    .iter()
                    .copied()
                    .filter(|key| self.selection.is_selected(key))
                    .collect()
            } else {
                vec![key]
            },
        };
        let files = self.files.clone();
        let folder_name = file.name.clone();
        let content = div()
            .id(("file", key))
            .size_full()
            .on_drag(dragged, move |dragged, _, _, cx| {
                let hues = dragged
                    .files
                    .iter()
                    .take(3)
                    .map(|at| files[*at].hue)
                    .collect();
                cx.new(|_| DragPreview {
                    count: dragged.files.len(),
                    hues,
                    target: None,
                })
            })
            .when(file.folder, |content| {
                content
                    .on_drag_move(cx.listener(
                        move |this, event: &DragMoveEvent<Dragged>, _, cx| {
                            let inside = event.bounds.contains(&event.event.position);
                            let now = if inside {
                                Some(key)
                            } else if this.drop_target == Some(key) {
                                None
                            } else {
                                return;
                            };
                            if this.drop_target != now {
                                this.drop_target = now;
                                cx.notify();
                            }
                        },
                    ))
                    .on_drop(cx.listener(move |this, dragged: &Dragged, _, cx| {
                        this.said =
                            format!("Moved {} into {folder_name}", dragged.files.len()).into();
                        this.drop_target = None;
                        cx.notify();
                    }))
            });
        let check = self.select_mode.then(|| {
            let toggle = cx.listener(move |this, _: &bool, _, cx| {
                let at = this.keys.iter().position(|k| *k == key).unwrap_or(0);
                this.selection
                    .apply(&SelectionChange::Toggle(at), &this.keys);
                cx.notify();
            });
            skaera::widgets::CheckButton::new(SharedString::from(format!("pick-{key}")), selected)
                .over_picture(true)
                .size(if self.shown == Shown::Grid { 22. } else { 18. })
                .label(format!("Select {}", file.name))
                .on_toggle(toggle)
                .build(style, cx)
        });
        let content = match self.shown {
            Shown::Grid => content
                .relative()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(8.))
                .pt(px(10.))
                .child(picture_box(64.))
                .child(
                    div()
                        .w_full()
                        .px(px(6.))
                        .text_center()
                        .text_size(px(13.))
                        .truncate()
                        .child(file.name.clone()),
                )
                .children(
                    check.map(|check| div().absolute().top(px(6.)).right(px(10.)).child(check)),
                ),
            _ => content
                .flex()
                .items_center()
                .gap(px(12.))
                .px(px(12.))
                .children(check)
                .child(picture_box(28.))
                .child(div().flex_1().min_w_0().truncate().child(file.name.clone()))
                .when(self.shown == Shown::List, |row| {
                    row.child(
                        div()
                            .text_size(px(13.))
                            .text_color(style.muted)
                            .child(size_text.clone()),
                    )
                }),
        };
        let item = if self.shown == Shown::Columns {
            Item::row(
                file.name.clone(),
                [
                    content.into_any_element(),
                    div()
                        .text_color(style.muted)
                        .child(size_text.clone())
                        .into_any_element(),
                ],
            )
        } else {
            Item::new(file.name.clone(), content)
        };
        item.selected(selected)
            .drop_target(target)
            .description(size_text)
    }
}

impl Render for Gallery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        self.ring.begin();
        let width = breakpoints::available_width(window);
        let phone = Layout::of(width) == Layout::Phone;
        let count = self.keys.len();
        let item = {
            let style = style.clone();
            cx.processor(move |this: &mut Gallery, index: usize, _, cx| {
                this.item(index, &style, cx)
            })
        };
        let names = {
            let (files, keys) = (self.files.clone(), self.keys.clone());
            move |at: usize| files[keys[at]].name.clone()
        };
        let on_select = cx.listener(|this, change: &SelectionChange, _, cx| {
            this.selection.apply(change, &this.keys);
            cx.notify();
        });
        let opened = cx.entity().downgrade();
        let on_activate = move |index: usize, _: &mut Window, cx: &mut App| {
            opened
                .update(cx, |this, cx| {
                    let key = this.keys[index];
                    this.said = format!("Opened {}", this.files[key].name).into();
                    cx.notify();
                })
                .ok();
        };
        let cursor = self.selection.cursor_index(&self.keys);
        let mode = SelectionMode::Multiple;
        let base = self.scroll.0.borrow().base_handle.clone();
        let body = match self.shown {
            Shown::Grid => {
                let layout = GridLayout::spread_lanes(width - 32., 104., 118., 4., 6.);
                let grid = GridView::new("files", &self.scroll, count, layout, item)
                    .label("Files")
                    .mode(mode)
                    .cursor(cursor)
                    .has_selection(!self.selection.is_empty())
                    .focus(&self.focus)
                    .focus_ring(&self.ring)
                    .names(names)
                    .padding(12., 16., 24.)
                    .on_select(on_select)
                    .on_activate(on_activate)
                    .build(&style, window, cx);
                ScrolledWindow::new("area", &base, &self.bar)
                    .list(grid)
                    .build(&style)
                    .into_any_element()
            }
            Shown::List => {
                let list = ListView::new("files", &self.scroll, count, 44., item)
                    .label("Files")
                    .mode(mode)
                    .cursor(cursor)
                    .has_selection(!self.selection.is_empty())
                    .focus(&self.focus)
                    .focus_ring(&self.ring)
                    .names(names)
                    .padding(6., 8., 24.)
                    .on_select(on_select)
                    .on_activate(on_activate)
                    .build(&style, window, cx);
                ScrolledWindow::new("area", &base, &self.bar)
                    .list(list)
                    .build(&style)
                    .into_any_element()
            }
            Shown::Columns => {
                let sort = cx.listener(|this, column: &usize, _, cx| {
                    this.sort(*column);
                    cx.notify();
                });
                // At a phone's width the size column narrows.
                let columns = [
                    Column::new("column-name", "Name"),
                    Column::new("column-size", "Size")
                        .width(if phone { 80. } else { 110. })
                        .end(),
                ];
                let table = ColumnView::new("files", &self.scroll, count, 40., columns, item)
                    .label("Files")
                    .mode(mode)
                    .cursor(cursor)
                    .has_selection(!self.selection.is_empty())
                    .focus(&self.focus)
                    .focus_ring(&self.ring)
                    .names(names)
                    .sorted(self.sorted)
                    .on_sort(move |column, window, cx| sort(&column, window, cx))
                    .on_select(on_select)
                    .on_activate(on_activate)
                    .build(&style, window, cx);
                ScrolledWindow::new("area", &base, &self.bar)
                    .list(table)
                    .build(&style)
                    .into_any_element()
            }
            Shown::Library => {
                let layout = GridLayout::spread_gaps(width - 48., 150., 230., 20., 24.);
                let covers = GridView::new(
                    "library",
                    Windowing::in_page(&self.lazy, &self.page),
                    GAMES,
                    layout,
                    move |index, _, _| {
                        let hue = (index as f32 * 0.071) % 1.;
                        let title: SharedString = format!("Game {index}").into();
                        Item::new(
                            title.clone(),
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(10.))
                                .child(lift(
                                    ("lift", index),
                                    div()
                                        .w(px(150.))
                                        .h(px(200.))
                                        .rounded(px(14.))
                                        .bg(picture(hue)),
                                ))
                                .child(div().truncate().child(title)),
                        )
                    },
                )
                .label("Library")
                .mode(SelectionMode::None)
                .single_click_activate(true)
                .fill(None)
                .build(&style, window, cx);
                ScrolledWindow::new("library-page", &self.page, &self.page_bar)
                    .child(
                        div()
                            .px(px(24.))
                            .pt(px(20.))
                            .pb(px(40.))
                            .flex()
                            .flex_col()
                            .gap(px(20.))
                            .child(
                                div()
                                    .text_size(px(22.))
                                    .font_weight(FontWeight::BOLD)
                                    .child("Library"),
                            )
                            .child(covers),
                    )
                    .build(&style)
                    .into_any_element()
            }
            Shown::Empty => div()
                .relative()
                .size_full()
                .child(DropZone::new("Drop to copy into Empty folder").build(&style))
                .into_any_element(),
        };
        let tabs = ToggleGroup::new("shown")
            .label("Show")
            .toggle(Toggle::new("grid", "Grid"))
            .toggle(Toggle::new("list", "List"))
            .toggle(Toggle::new("columns", "Columns"))
            .toggle(Toggle::new("library", "Library"))
            .toggle(Toggle::new("empty", "Empty folder"))
            .active(match self.shown {
                Shown::Grid => 0,
                Shown::List => 1,
                Shown::Columns => 2,
                Shown::Library => 3,
                Shown::Empty => 4,
            })
            .on_activate(cx.listener(|this, at: &usize, _, cx| {
                this.shown = [
                    Shown::Grid,
                    Shown::List,
                    Shown::Columns,
                    Shown::Library,
                    Shown::Empty,
                ][*at];
                cx.notify();
            }))
            .build(&style);
        let select = skaera::widgets::Button::new("select")
            .label(if self.select_mode { "Done" } else { "Select" })
            .chosen(self.select_mode)
            .on_click(cx.listener(|this, _, _, cx| {
                this.select_mode = !this.select_mode;
                cx.notify();
            }))
            .build(&style);
        div()
            .id("gallery")
            .size_full()
            .flex()
            .flex_col()
            .bg(style.main)
            .text_color(style.text)
            .font_family(style.font.clone())
            .text_size(px(14.))
            .font_weight(FontWeight::MEDIUM)
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.))
                    .p(px(12.))
                    .child(tabs)
                    .child(select)
                    .child(div().text_color(style.muted).child(format!(
                        "{}, {} selected",
                        self.said,
                        self.selection.len()
                    ))),
            )
            .child(div().flex_1().min_h_0().relative().child(body))
            .on_key_down(cx.listener(|this, _: &skaera::KeyDownEvent, _, cx| {
                if !this.keyboard {
                    this.keyboard = true;
                    cx.notify();
                }
            }))
            .on_mouse_down(
                skaera::MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.keyboard = false;
                    cx.notify();
                }),
            )
            .child(self.ring.overlay(self.keyboard, cx.animations_enabled()))
    }
}

fn main() {
    skaera::sandbox::dispatch();
    Application::new()
        .with_assets(skaera::widgets::icons::Assets)
        .run(|cx: &mut App| {
            skaera::widgets::init(cx, skaera::widgets::Desktop::read());
            let bounds = Bounds::centered(None, size(px(1000.), px(760.)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_min_size: Some(size(px(320.), px(420.))),
                    ..Default::default()
                },
                |window, cx| {
                    cx.new(|cx| {
                        cx.observe_window_appearance(window, |_, window, cx| {
                            Style::follow_window(window, cx);
                        })
                        .detach();
                        Gallery::new(window, cx)
                    })
                },
            )
            .unwrap();
        });
}
