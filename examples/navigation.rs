//! Widget group a, structure and navigation: a window built from a
//! navigation split view, a sidebar, view switchers, a toolbar view, a
//! navigation view, a clamp and a path bar, as Skiff and Jellyfiche are.
//!
//! Narrow the window past 600 points and the sidebar becomes a page of its
//! own, with what it opens pushed over it; past 550 the view switcher moves
//! to the window's foot. Tab and the arrows go everywhere, with the focus
//! ring; Escape and Alt+Left go back.
//!
//! `cargo run -p skaera-examples --example navigation`

use skaera::widgets::navigation::{breakpoints, path_bar};
use skaera::widgets::{
    Clamp, InlineViewSwitcher, NavigationPage, NavigationSplitView, NavigationView, PathBar,
    PathSegment, Sidebar, SidebarItem, SidebarSection, Style, TextInput, ViewSwitcher,
    ViewSwitcherBar, ViewSwitcherItem, focus::Ring,
};
use skaera::{
    App, Application, Bounds, Context, Entity, Focusable, FontWeight, ScrollHandle, SharedString,
    Window, WindowBounds, WindowOptions, div, prelude::*, px, size,
};

const PLACES: [(&str, &str, &str); 4] = [
    ("games", "Games", "input-gaming"),
    ("recent", "Recent", "document-open-recent"),
    ("friends", "Friends", "system-users"),
    ("copies", "Copies", "edit-copy"),
];
const VIEWS: [(&str, &str, &str); 3] = [
    ("overview", "Overview", "help-about"),
    ("pages", "Pages", "go-next"),
    ("scrolling", "Scrolling", "view-refresh"),
];
const FOLDERS: [&str; 4] = ["Home", "Pictures", "2026", "Lofoten trip"];

struct Gallery {
    place: usize,
    show_content: bool,
    view: usize,
    filter: usize,
    depth: usize,
    path: usize,
    location: Option<Entity<TextInput>>,
    scroll: ScrollHandle,
    ring: Ring,
    keyboard: bool,
}

impl Gallery {
    fn sidebar(&self, cx: &mut Context<Self>) -> Sidebar {
        let row = |index: usize, cx: &mut Context<Self>| {
            let (id, title, icon) = PLACES[index];
            let row = SidebarItem::new(id, title)
                .icon(icon)
                .selected(self.place == index)
                .on_activate(cx.listener(move |this, _, _, cx| {
                    cx.notify();
                    this.place = index;
                    this.show_content = true;
                }));
            if index == 2 {
                row.suffix("3 online")
            } else {
                row
            }
        };
        Sidebar::new("places")
            .label("Places")
            .section(SidebarSection::new().item(row(0, cx)).item(row(1, cx)))
            .section(
                SidebarSection::titled("You").item(row(2, cx)).item(
                    SidebarItem::new("network", "Network")
                        .icon("view-refresh")
                        .suffix("Offline")
                        .disabled(true),
                ),
            )
            .footer_section(SidebarSection::new().item(row(3, cx)))
    }

    fn switcher_items() -> impl Iterator<Item = ViewSwitcherItem> {
        VIEWS
            .into_iter()
            .map(|(name, label, icon)| ViewSwitcherItem::new(name, label).icon(icon))
    }

    fn overview(&self, style: &Style, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let path = FOLDERS
            .iter()
            .take(self.path + 1)
            .enumerate()
            .fold(PathBar::new("path"), |bar, (index, name)| {
                bar.segment(if index == 0 {
                    PathSegment::new(*name).icon("go-previous")
                } else {
                    PathSegment::new(*name)
                })
            })
            .editing(self.location.clone())
            .on_activate(cx.listener(|this, index: &usize, _, cx| {
                this.path = *index;
                cx.notify();
            }))
            .on_edit({
                let view = cx.entity().downgrade();
                move |window, cx| {
                    view.update(cx, |this, cx| this.edit_location(window, cx))
                        .ok();
                }
            })
            .build_with(style, |index, segment| {
                segment.debug_selector(move || format!("path-{index}"))
            });
        let filter = ["All", "Installed", "Favourites"]
            .into_iter()
            .enumerate()
            .fold(
                InlineViewSwitcher::new("filter").label("Show"),
                |s, (i, name)| {
                    s.item(ViewSwitcherItem::new(
                        SharedString::from(format!("filter-{i}")),
                        name,
                    ))
                },
            )
            .active(self.filter)
            .on_activate(cx.listener(|this, index: &usize, _, cx| {
                this.filter = *index;
                cx.notify();
            }))
            .build(style);
        Clamp::new().child(
            div()
                .p(px(24.))
                .flex()
                .flex_col()
                .gap(px(18.))
                .child(heading("PathBar"))
                .child(div().flex().child(path))
                .child(muted(
                    "A folder on the way opens it. The last, the track beside it, or Ctrl+L, turns it into a location field; Enter or Escape turns it back.",
                    style,
                ))
                .child(heading("InlineViewSwitcher"))
                .child(div().flex().child(filter))
                .child(heading("Clamp"))
                .child(muted(
                    "This column is a Clamp: at most 600 points wide, centred, so its text never runs from edge to edge of a wide window.",
                    style,
                )),
        )
    }

    fn pages(&self, style: &Style, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let titles = ["Accounts", "Steam", "Family sharing"];
        let deeper = (self.depth + 1 < titles.len()).then(|| {
            skaera::widgets::Button::new("deeper")
                .label(format!("Open {}", titles[self.depth + 1]))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.depth += 1;
                    cx.notify();
                }))
                .build(style)
        });
        let page = NavigationPage::new(titles[self.depth], titles[self.depth]).content(
            div()
                .p(px(18.))
                .flex()
                .flex_col()
                .items_start()
                .gap(px(12.))
                .child(muted(
                    "Back, Escape, Alt+Left and the mouse's back button go back.",
                    style,
                ))
                .children(deeper),
        );
        div().p(px(24.)).child(
            div()
                .w(px(360.))
                .h(px(320.))
                .rounded(px(16.))
                .overflow_hidden()
                .bg(style.main)
                .border_1()
                .border_color(style.divider)
                .child(
                    NavigationView::new("pages")
                        .page(page)
                        .depth(self.depth)
                        .window_buttons(false, false)
                        .focus_ring(&self.ring)
                        .on_pop(update(cx, |this| this.depth = this.depth.saturating_sub(1))),
                ),
        )
    }

    fn edit_location(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = FOLDERS[..=self.path].join("/");
        let field = cx.new(|cx| TextInput::new(text, "", cx).label("Location"));
        cx.subscribe(
            &field,
            |this, _, event: &skaera::widgets::TextInputEvent, cx| {
                if matches!(
                    event,
                    skaera::widgets::TextInputEvent::Submitted
                        | skaera::widgets::TextInputEvent::Cancelled
                ) {
                    this.location = None;
                    cx.notify();
                }
            },
        )
        .detach();
        window.focus(&field.read(cx).focus_handle(cx));
        self.location = Some(field);
        cx.notify();
    }
}

/// A callback that changes the gallery with `change` and draws it again.
fn update(
    cx: &mut Context<Gallery>,
    change: impl Fn(&mut Gallery) + 'static,
) -> impl Fn(&mut Window, &mut App) + 'static {
    let view = cx.entity().downgrade();
    move |_, cx| {
        view.update(cx, |this, cx| {
            change(this);
            cx.notify();
        })
        .ok();
    }
}

fn heading(text: &'static str) -> impl IntoElement {
    div().font_weight(FontWeight::SEMIBOLD).child(text)
}

fn muted(text: &'static str, style: &Style) -> impl IntoElement {
    div()
        .text_color(style.muted)
        .font_weight(FontWeight::NORMAL)
        .child(text)
}

impl Render for Gallery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.ring.begin();
        let style = cx.global::<Style>().clone();
        let width = breakpoints::available_width(window);
        let layout = breakpoints::Layout::of(width);
        let at_foot = breakpoints::switcher_at_foot(width);
        let ring = self.ring.clone();
        let sidebar = self
            .sidebar(cx)
            .build_with(&style, |id, row| ring.control(row, id.clone(), 9999., cx));
        let sidebar = NavigationPage::new("gallery", "Gallery").content(
            div()
                .id("sidebar-scroll")
                .size_full()
                .overflow_y_scroll()
                .px(px(8.))
                .pb(px(8.))
                .flex()
                .flex_col()
                .child(sidebar),
        );
        let switcher = Self::switcher_items()
            .fold(ViewSwitcher::new("views").label("Views"), |s, item| {
                s.item(item)
            })
            .active(self.view)
            .on_activate(cx.listener(|this, index: &usize, _, cx| {
                this.view = *index;
                cx.notify();
            }))
            .build(&style);
        let bar = Self::switcher_items()
            .fold(
                ViewSwitcherBar::new("views-bar").label("Views"),
                |s, item| s.item(item),
            )
            .active(self.view)
            .reveal(at_foot)
            .on_activate(cx.listener(|this, index: &usize, _, cx| {
                this.view = *index;
                cx.notify();
            }))
            .build(&style);
        let body = match self.view {
            0 => self.overview(&style, cx).into_any_element(),
            1 => self.pages(&style, cx).into_any_element(),
            _ => div()
                .p(px(24.))
                .flex()
                .flex_col()
                .gap(px(10.))
                .children((1..=60).map(|n| muted_line(n, &style)))
                .into_any_element(),
        };
        let mut content = NavigationPage::new(PLACES[self.place].0, PLACES[self.place].1);
        if !at_foot {
            content = content.end(switcher);
        }
        let content = content
            .scroll(&self.scroll)
            .content(
                div()
                    .id("content-scroll")
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .child(body),
            )
            .bottom_bar(bar);
        div()
            .id("gallery")
            .key_context("Gallery")
            .size_full()
            .bg(style.main)
            .text_color(style.text)
            .font_family(style.font.clone())
            .text_size(px(14.))
            .font_weight(FontWeight::MEDIUM)
            .on_action(cx.listener(|this, _: &path_bar::EditLocation, window, cx| {
                this.view = 0;
                this.edit_location(window, cx)
            }))
            .child(
                NavigationSplitView::new("split")
                    .sidebar(sidebar)
                    .content(content)
                    .collapsed(layout.collapsed())
                    .show_content(self.show_content)
                    .focus_ring(&self.ring)
                    .on_show_sidebar(update(cx, |this| this.show_content = false)),
            )
            .on_key_down(
                cx.listener(|this, event: &skaera::KeyDownEvent, window, cx| {
                    let stroke = &event.keystroke;
                    if stroke.key == "tab" && !stroke.modifiers.control && !stroke.modifiers.alt {
                        if stroke.modifiers.shift {
                            window.focus_prev();
                        } else {
                            window.focus_next();
                        }
                    }
                    if !this.keyboard {
                        this.keyboard = true;
                        cx.notify();
                    }
                }),
            )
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

fn muted_line(n: usize, style: &Style) -> impl IntoElement {
    div()
        .h(px(36.))
        .px(px(12.))
        .flex()
        .items_center()
        .rounded(px(10.))
        .bg(style.sidebar)
        .child(format!("Row {n}: scrolled, the header casts a soft shadow"))
}

fn main() {
    skaera::sandbox::dispatch();
    Application::new()
        .with_assets(skaera::widgets::icons::Assets)
        .run(|cx: &mut App| {
            skaera::widgets::init(cx, skaera::widgets::Desktop::read());
            path_bar::bind_keys(cx, "Gallery");
            let bounds = Bounds::centered(None, size(px(980.), px(680.)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_min_size: Some(size(px(360.), px(480.))),
                    ..Default::default()
                },
                |window, cx| {
                    cx.new(|cx| {
                        cx.observe_window_appearance(window, |_, window, cx| {
                            Style::follow_window(window, cx);
                        })
                        .detach();
                        Gallery {
                            place: 0,
                            show_content: false,
                            view: 0,
                            filter: 0,
                            depth: 0,
                            path: 3,
                            location: None,
                            scroll: ScrollHandle::new(),
                            ring: Ring::default(),
                            keyboard: false,
                        }
                    })
                },
            )
            .unwrap();
        });
}
