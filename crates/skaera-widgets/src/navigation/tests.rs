//! The structure and navigation widgets' tests: layout, callbacks, keys,
//! what screen readers hear, and collapsing at a phone's width.

use super::*;
use crate::a11y_tests::{all, find, focused};
use crate::collections::{ScrollBar, ScrolledWindow};
use crate::motion;
use crate::style::Style;
use skaera::prelude::*;
use skaera::{
    Context, Entity, Modifiers, MouseButton, Render, Role, ScrollHandle, SharedString, TestAppContext,
    VisualTestContext, Window, div, point, px, size,
};
use std::time::Duration;

fn style(cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.set_global(Style::for_scheme(
            "Inter".into(),
            false,
            crate::style::DEFAULT_ACCENT,
        ));
        // Pages change at once unless a test says otherwise.
        cx.set_animations_enabled(false);
    });
}

/// Moves the keyboard focus on, Tab by Tab, to the node with `role` called
/// `label`.
fn focus_on(window: &mut VisualTestContext, role: Role, label: &str) {
    for _ in 0..30 {
        if focused(window) == Some((role, label.to_owned())) {
            return;
        }
        window.update(|window, _| window.focus_next());
        window.run_until_parked();
    }
    panic!("no {role:?} called {label:?} to focus");
}

/// A window `width` points wide holding `view`.
fn open<V: Render + 'static>(
    cx: &mut TestAppContext,
    width: f32,
    view: impl FnOnce(&mut Window, &mut Context<V>) -> V,
) -> (skaera::Entity<V>, &mut VisualTestContext) {
    style(cx);
    let (view, window) = cx.add_window_view(view);
    window.simulate_resize(size(px(width), px(700.)));
    window.run_until_parked();
    (view, window)
}

fn click(window: &mut VisualTestContext, selector: &'static str) {
    let at = window
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("no {selector}"))
        .center();
    window.simulate_click(at, Modifiers::default());
    window.run_until_parked();
}

// The sidebar.

type Choose = std::rc::Rc<dyn Fn(usize, &mut Window, &mut skaera::App)>;

const PLACES: [(&str, &str, &str); 4] = [
    ("home", "Home", "user-home"),
    ("recent", "Recent", "document-open-recent"),
    ("starred", "Starred", "starred"),
    ("trash", "Trash", "user-trash"),
];

/// The places' sidebar, `chosen` selected, `choose` called with a row's
/// index as it's chosen.
fn places(chosen: usize, choose: Choose) -> Sidebar {
    let item = |index: usize| {
        let (id, title, icon) = PLACES[index];
        let choose = choose.clone();
        let item = SidebarItem::new(id, title)
            .icon(icon)
            .selected(chosen == index)
            .on_activate(move |_, window, cx| choose(index, window, cx));
        if index == 2 { item.suffix("4") } else { item }
    };
    Sidebar::new("places")
        .label("Places")
        .section(
            SidebarSection::new()
                .item(item(0))
                .item(item(1))
                .item(item(2)),
        )
        .section(
            SidebarSection::titled("Devices").item(
                SidebarItem::new("network", "Network")
                    .suffix("Offline")
                    .disabled(true),
            ),
        )
        .footer_section(SidebarSection::new().item(item(3)))
}

fn choose_with<V: 'static>(cx: &mut Context<V>, then: impl Fn(&mut V, usize) + 'static) -> Choose {
    let view = cx.entity().downgrade();
    let then = std::rc::Rc::new(then);
    std::rc::Rc::new(move |index, _, cx| {
        let then = then.clone();
        view.update(cx, |view, cx| {
            then(view, index);
            cx.notify();
        })
        .ok();
    })
}

fn rows(style: &Style, sidebar: Sidebar) -> skaera::Stateful<skaera::Div> {
    sidebar.build_with(style, |id, row| {
        let selector = format!("row-{id}");
        row.debug_selector(move || selector)
    })
}

struct Places {
    chosen: usize,
}

impl Render for Places {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        let choose = choose_with(cx, |places: &mut Places, index| places.chosen = index);
        div()
            .w(px(224.))
            .h(px(600.))
            .flex()
            .flex_col()
            .child(rows(&style, places(self.chosen, choose)))
    }
}

#[skaera::test]
fn a_sidebar_row_chosen_by_click_is_selected(cx: &mut TestAppContext) {
    let (view, window) = open(cx, 800., |_, _| Places { chosen: 0 });
    click(window, "row-recent");
    view.read_with(window, |places, _| assert_eq!(places.chosen, 1));
    // The disabled row takes no click.
    click(window, "row-network");
    view.read_with(window, |places, _| assert_eq!(places.chosen, 1));
    // Rows are full width, pills one above another.
    let home = window.debug_bounds("row-home").unwrap();
    let recent = window.debug_bounds("row-recent").unwrap();
    assert_eq!(home.size.width, px(224.));
    assert!(recent.top() >= home.bottom());
}

/// Part way through a swipe a row's fill is the swipe's, over all of it.
#[skaera::test]
fn a_swipe_fills_a_sidebar_row_as_far_as_it_is(cx: &mut TestAppContext) {
    struct Swiped(Option<f32>);
    impl Render for Swiped {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let style = cx.global::<Style>().clone();
            let row = SidebarItem::new("home", "Home").swiped(self.0);
            let sidebar = Sidebar::new("places").section(SidebarSection::new().item(row));
            div().w(px(224.)).h(px(600.)).child(rows(&style, sidebar))
        }
    }
    let (view, window) = open(cx, 800., |_, _| Swiped(Some(0.4)));
    let row = window.debug_bounds("row-home").unwrap();
    assert_eq!(window.debug_bounds("home-swiped"), Some(row));
    view.update(window, |view, cx| {
        view.0 = None;
        cx.notify();
    });
    window.run_until_parked();
    assert!(window.debug_bounds("home-swiped").is_none());
}

/// Landed, the row swiped to stays as filled as the swipe left it: it once
/// went back to where it was before, and faded in again.
#[skaera::test]
fn a_swipe_leaves_a_sidebar_row_filled(cx: &mut TestAppContext) {
    struct Landing(bool, Option<f32>);
    impl Render for Landing {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let style = cx.global::<Style>().clone();
            let row = SidebarItem::new("home", "Home")
                .selected(self.0)
                .swiped(self.1);
            let sidebar = Sidebar::new("places").section(SidebarSection::new().item(row));
            div().w(px(224.)).h(px(600.)).child(rows(&style, sidebar))
        }
    }
    let start = motion::now();
    motion::freeze_clock(Some(start));
    let (view, window) = open(cx, 800., |_, _| Landing(false, None));
    // Off the row, which the pointer would light.
    window.simulate_mouse_move(point(px(400.), px(500.)), None, Modifiers::default());
    window.update(|_, cx| cx.set_animations_enabled(true));
    let row = window.debug_bounds("row-home").unwrap();
    let full = window.update(|_, cx| cx.global::<Style>().selected.a);
    let mut filled = |selected, swiped, at| {
        motion::freeze_clock(Some(start + Duration::from_millis(at)));
        view.update(window, |view, cx| {
            *view = Landing(selected, swiped);
            cx.notify();
        });
        window.run_until_parked();
        window.update(|window, _| {
            let scale = window.scale_factor();
            window
                .rendered_scene()
                .fills()
                .filter(|(bounds, _)| *bounds == row.scale(scale))
                .fold(0., |most: f32, (_, colour)| most.max(colour.a / full))
        })
    };
    assert_eq!(filled(false, None, 0), 0.);
    // It keeps close behind the fingers, and never goes at a jump.
    let first = filled(false, Some(0.5), 16);
    assert!((0.1..0.4).contains(&first), "{first}");
    for frame in 2..12 {
        filled(false, Some(0.5), 16 * frame);
    }
    assert!((filled(false, Some(0.5), 192) - 0.5).abs() < 0.01);
    for frame in 13..30 {
        filled(false, Some(1.), 16 * frame);
    }
    assert!(filled(false, Some(1.), 480) > 0.99);
    for at in [481, 496, 512, 800] {
        assert!(filled(true, None, at) > 0.99, "dimmed after {at} ms");
    }
    // Left behind by the next swipe, it stays unfilled too.
    for frame in 0..20 {
        filled(true, Some(0.), 900 + 16 * frame);
    }
    assert_eq!(filled(true, Some(0.), 1220), 0.);
    assert_eq!(filled(false, None, 1236), 0.);
    motion::freeze_clock(None);
}

#[skaera::test]
fn a_sidebars_footer_section_keeps_to_its_foot(cx: &mut TestAppContext) {
    let (_, window) = open(cx, 800., |_, _| Places { chosen: 0 });
    let trash = window.debug_bounds("row-trash").unwrap();
    assert!(trash.bottom() > px(560.), "{trash:?}");
}

#[skaera::test]
fn screen_readers_hear_a_sidebars_places(cx: &mut TestAppContext) {
    let (_, window) = open(cx, 800., |_, _| Places { chosen: 0 });
    let nodes = window.a11y_tree();
    find(&nodes, Role::Navigation, "Places");
    find(&nodes, Role::List, "Devices");
    find(&nodes, Role::Heading, "Devices");
    let home = find(&nodes, Role::ListItem, "Home");
    assert_eq!(home.is_selected(), Some(true));
    assert_eq!(
        (home.position_in_set(), home.size_of_set()),
        (Some(1), Some(3))
    );
    let starred = find(&nodes, Role::ListItem, "Starred");
    assert_eq!(starred.is_selected(), Some(false));
    assert_eq!(starred.description(), Some("4"));
    let network = find(&nodes, Role::ListItem, "Network");
    assert!(network.is_disabled());
    assert_eq!(all(&nodes, Role::ListItem).len(), 5);
}

#[skaera::test]
fn arrows_move_between_a_sidebars_rows(cx: &mut TestAppContext) {
    let (view, window) = open(cx, 800., |_, _| Places { chosen: 0 });
    focus_on(window, Role::ListItem, "Home");
    window.simulate_keystrokes("down");
    assert_eq!(focused(window), Some((Role::ListItem, "Recent".into())));
    // The disabled row is passed over.
    window.simulate_keystrokes("down down");
    assert_eq!(focused(window), Some((Role::ListItem, "Trash".into())));
    window.simulate_keystrokes("home");
    assert_eq!(focused(window), Some((Role::ListItem, "Home".into())));
    window.simulate_keystrokes("end");
    assert_eq!(focused(window), Some((Role::ListItem, "Trash".into())));
    window.simulate_keystrokes("enter");
    view.read_with(window, |places, _| assert_eq!(places.chosen, 3));
    window.simulate_keystrokes("up");
    window.simulate_keystrokes("space");
    view.read_with(window, |places, _| assert_eq!(places.chosen, 2));
}

// The split views.

struct Browser {
    width: f32,
    overlay: bool,
    show_content: bool,
    show_sidebar: bool,
    chosen: usize,
}

impl Browser {
    fn new(width: f32, overlay: bool) -> Self {
        Browser {
            width,
            overlay,
            show_content: false,
            show_sidebar: true,
            chosen: 0,
        }
    }
}

impl Render for Browser {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        let choose = choose_with(cx, |browser: &mut Browser, index| {
            browser.chosen = index;
            browser.show_content = true;
        });
        let collapsed = breakpoints::Layout::of(self.width).collapsed();
        let sidebar = NavigationPage::new("places", "Files")
            .content(rows(&style, places(self.chosen, choose)));
        let content = NavigationPage::new("folder", PLACES[self.chosen].1)
            .content(div().debug_selector(|| "folder".into()).size_full());
        let view = cx.entity().downgrade();
        let back = move |_: &mut Window, cx: &mut skaera::App| {
            view.update(cx, |browser, cx| {
                browser.show_content = false;
                browser.show_sidebar = false;
                cx.notify();
            })
            .ok();
        };
        let split = if self.overlay {
            OverlaySplitView::new("split")
                .sidebar(sidebar)
                .content(content)
                .collapsed(collapsed)
                .show_sidebar(self.show_sidebar)
                .on_close_sidebar(back)
                .into_any_element()
        } else {
            NavigationSplitView::new("split")
                .sidebar(sidebar)
                .content(content)
                .collapsed(collapsed)
                .show_content(self.show_content)
                .on_show_sidebar(back)
                .into_any_element()
        };
        div().size_full().child(split)
    }
}

#[skaera::test]
fn a_wide_split_view_has_its_sidebar_full_height_beside_the_content(cx: &mut TestAppContext) {
    let (_, window) = open(cx, 900., |_, _| Browser::new(900., false));
    let sidebar = window.debug_bounds("split-sidebar").unwrap();
    let content = window.debug_bounds("split-content").unwrap();
    assert_eq!(sidebar.size.width, px(split_view::SIDEBAR_WIDTH));
    assert_eq!(sidebar.top(), px(0.));
    assert_eq!(sidebar.size.height, px(700.));
    assert_eq!(content.left(), sidebar.right());
    assert_eq!(content.right(), px(900.));
    // Each pane has its header; neither has Back.
    assert!(window.debug_bounds("split-places-header").is_some());
    assert!(window.debug_bounds("split-folder-header").is_some());
    assert!(window.debug_bounds("split-back").is_none());
}

#[skaera::test]
fn a_collapsed_split_view_pushes_the_content_over_its_sidebar(cx: &mut TestAppContext) {
    let (view, window) = open(cx, 380., |_, _| Browser::new(380., false));
    // The sidebar fills the window; the content isn't drawn.
    let page = window.debug_bounds("split-page").unwrap();
    assert_eq!(page.size.width, px(380.));
    assert!(window.debug_bounds("row-home").is_some());
    assert!(window.debug_bounds("folder").is_none());
    assert!(window.debug_bounds("split-back").is_none());
    click(window, "row-starred");
    window.run_until_parked();
    // The content, full screen, with Back.
    view.read_with(window, |browser, _| assert!(browser.show_content));
    let folder = window.debug_bounds("folder").unwrap();
    assert_eq!(folder.size.width, px(380.));
    assert!(window.debug_bounds("row-home").is_none());
    let nodes = window.a11y_tree();
    find(&nodes, Role::Button, "Back");
    find(&nodes, Role::Heading, "Starred");
    click(window, "split-back");
    view.read_with(window, |browser, _| assert!(!browser.show_content));
    assert!(window.debug_bounds("row-home").is_some());
}

#[skaera::test]
fn escape_and_alt_left_go_back_to_a_collapsed_sidebar(cx: &mut TestAppContext) {
    let (view, window) = open(cx, 380., |_, _| Browser::new(380., false));
    focus_on(window, Role::ListItem, "Home");
    window.simulate_keystrokes("enter");
    view.read_with(window, |browser, _| assert!(browser.show_content));
    focus_on(window, Role::Button, "Back");
    window.simulate_keystrokes("escape");
    view.read_with(window, |browser, _| assert!(!browser.show_content));
    view.update(window, |browser, cx| {
        browser.show_content = true;
        cx.notify();
    });
    window.run_until_parked();
    focus_on(window, Role::Button, "Back");
    window.simulate_keystrokes("alt-left");
    view.read_with(window, |browser, _| assert!(!browser.show_content));
}

/// A page that goes back, with a menu on it.
struct WithMenu {
    back: std::rc::Rc<std::cell::Cell<usize>>,
}

impl Render for WithMenu {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let back = self.back.clone();
        let pop: navigation_view::Handler =
            std::rc::Rc::new(move |_: &mut Window, _: &mut skaera::App| back.set(back.get() + 1));
        let menu = crate::Menu::new().item(crate::MenuItem::new("one", "One"));
        navigation_view::navigation_keys(div().id("page").size_full(), Some(pop), None, true)
            .child(crate::MenuButton::new("more").label("More").menu(menu))
    }
}

#[skaera::test]
fn an_open_menu_keeps_back_from_the_page(cx: &mut TestAppContext) {
    let back = std::rc::Rc::new(std::cell::Cell::new(0));
    let kept = back.clone();
    let (_, window) = open(cx, 600., move |_, _| WithMenu { back: kept });
    focus_on(window, Role::Button, "More");
    window.simulate_keystrokes("enter");
    window.run_until_parked();
    window.simulate_keystrokes("alt-left");
    assert_eq!(back.get(), 0);
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    assert_eq!(back.get(), 0);
    window.simulate_keystrokes("alt-left");
    assert_eq!(back.get(), 1);
}

#[skaera::test]
fn an_overlay_split_views_sidebar_hides_and_collapses_to_a_page(cx: &mut TestAppContext) {
    let (view, window) = open(cx, 900., |_, _| Browser::new(900., true));
    assert!(window.debug_bounds("split-sidebar").is_some());
    view.update(window, |browser, cx| {
        browser.show_sidebar = false;
        cx.notify();
    });
    window.run_until_parked();
    // Hidden, the content takes the whole width.
    assert!(window.debug_bounds("split-sidebar").is_none());
    assert_eq!(
        window.debug_bounds("split-content").unwrap().size.width,
        px(900.)
    );
    // Collapsed and shown, the sidebar is a full-screen page with Back:
    // never a panel over the content on a scrim.
    let (view, window) = open(cx, 380., |_, _| Browser::new(380., true));
    assert_eq!(
        window.debug_bounds("split-page").unwrap().size.width,
        px(380.)
    );
    assert!(window.debug_bounds("row-home").is_some());
    assert!(window.debug_bounds("folder").is_none());
    click(window, "split-back");
    view.read_with(window, |browser, _| assert!(!browser.show_sidebar));
    assert!(window.debug_bounds("folder").is_some());
}

/// The split view drawn `milliseconds` on.
fn later(window: &mut skaera::VisualTestContext, milliseconds: u64) {
    crate::motion::advance(std::time::Duration::from_millis(milliseconds));
    window.update(|window, _| window.refresh());
    window.run_until_parked();
}

/// Neither page comes or goes at once as the window is narrowed.
#[skaera::test]
fn a_split_view_grows_and_shrinks_as_it_collapses(cx: &mut TestAppContext) {
    // Down to the sidebar, and to the content.
    for show_content in [false, true] {
        let (view, window) = open(cx, 900., |_, _| Browser::new(900., false));
        window.update(|_, cx| cx.set_animations_enabled(true));
        crate::motion::freeze_clock(Some(std::time::Instant::now()));
        let narrow = |window: &mut skaera::VisualTestContext, width: f32| {
            view.update(window, |browser, cx| {
                (browser.width, browser.show_content) = (width, show_content);
                cx.notify();
            });
            window.run_until_parked();
        };
        let widths = |window: &mut skaera::VisualTestContext| {
            let folder = window.debug_bounds("split-content").unwrap();
            (f32::from(folder.left()), f32::from(folder.size.width))
        };
        assert_eq!(widths(window), (224., 676.));
        narrow(window, 380.);
        assert_eq!(widths(window), (224., 676.), "where it was, as it begins");
        later(window, 80);
        let (left, wide) = widths(window);
        assert!((left + wide - 900.).abs() < 1., "no gap: {left} {wide}");
        if show_content {
            assert!(left > 0. && left < 224., "{left}");
        } else {
            assert!(left > 224. && left < 900., "{left}");
        }
        // The one on its way out takes no press.
        if show_content {
            let chosen = view.read_with(window, |browser, _| browser.chosen);
            click(window, "row-starred");
            view.read_with(window, |browser, _| assert_eq!(browser.chosen, chosen));
        }
        later(window, 2_000);
        assert!(window.debug_bounds("split-content").is_none());
        let page = window.debug_bounds("split-page").unwrap();
        assert_eq!((page.left(), page.size.width), (px(0.), px(900.)));
        narrow(window, 900.);
        later(window, 2_000);
        assert_eq!(widths(window), (224., 676.));
        crate::motion::freeze_clock(None);
    }
}

#[skaera::test]
fn a_collapsed_split_view_slides_the_content_in(cx: &mut TestAppContext) {
    let (view, window) = open(cx, 380., |_, _| Browser::new(380., false));
    window.update(|_, cx| cx.set_animations_enabled(true));
    crate::motion::freeze_clock(Some(std::time::Instant::now()));
    view.update(window, |browser, cx| {
        browser.show_content = true;
        cx.notify();
    });
    window.run_until_parked();
    crate::motion::advance(std::time::Duration::from_millis(60));
    window.update(|window, _| window.refresh());
    window.run_until_parked();
    // Part way: the content coming in from the end, the sidebar under it.
    let page = window.debug_bounds("split-coming").unwrap();
    let leaving = window.debug_bounds("split-leaving").unwrap();
    assert!(page.left() > px(0.) && page.left() < px(380.), "{page:?}");
    assert_eq!(leaving.left(), px(0.));
    crate::motion::advance(std::time::Duration::from_secs_f32(crate::motion::PAGE));
    window.update(|window, _| window.refresh());
    window.run_until_parked();
    assert_eq!(window.debug_bounds("split-page").unwrap().left(), px(0.));
    assert!(window.debug_bounds("split-coming").is_none());
    assert!(window.debug_bounds("split-leaving").is_none());
    crate::motion::freeze_clock(None);
}

// The navigation view.

struct Pages {
    depth: usize,
    popped: usize,
    forward: usize,
}

impl Render for Pages {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.entity().downgrade();
        let forward = view.clone();
        let titles = ["Accounts", "Steam", "Family"];
        let page = NavigationPage::new(titles[self.depth], titles[self.depth]).content(
            div()
                .id("body")
                .debug_selector(|| "body".into())
                .tab_index(0)
                .size_full(),
        );
        div().size_full().child(
            NavigationView::new("nav")
                .page(page)
                .depth(self.depth)
                .on_pop(move |_, cx| {
                    view.update(cx, |pages, cx| {
                        pages.depth -= 1;
                        pages.popped += 1;
                        cx.notify();
                    })
                    .ok();
                })
                .on_forward(move |_, cx| {
                    forward
                        .update(cx, |pages, cx| {
                            pages.forward += 1;
                            cx.notify();
                        })
                        .ok();
                }),
        )
    }
}

/// A page that grows out of a card's picture on the one before.
struct Growing {
    open: bool,
    card: PictureSpot,
    page: PictureSpot,
}

impl Render for Growing {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let shown = |open: bool| {
            let (name, spot, size) = match open {
                true => ("World", &self.page, size(px(500.), px(200.))),
                false => ("Home", &self.card, size(px(160.), px(90.))),
            };
            let picture = div().w(size.width).h(size.height);
            let picture = picture.bg(skaera::red()).debug_selector(|| "held".into());
            NavigationPage::new(name, name).content(spot.holds(picture))
        };
        let left = NavigationView::new("left").page(shown(!self.open));
        div().size_full().child(
            NavigationView::new("nav")
                .page(shown(self.open))
                .depth(self.open as usize)
                .leaving(left)
                .grows(
                    GrowEnd::new(&self.card, div().size_full()).corners(px(12.)),
                    GrowEnd::new(&self.page, div().size_full()).corners(px(20.)),
                ),
        )
    }
}

#[skaera::test]
fn a_page_grows_out_of_a_picture_and_back(cx: &mut TestAppContext) {
    let (view, window) = open(cx, 600., |_, _| Growing {
        open: false,
        card: PictureSpot::default(),
        page: PictureSpot::default(),
    });
    window.update(|_, cx| cx.set_animations_enabled(true));
    crate::motion::freeze_clock(Some(std::time::Instant::now()));
    for opens in [true, false] {
        view.update(window, |pages, cx| {
            pages.open = opens;
            cx.notify();
        });
        window.run_until_parked();
        crate::motion::advance(std::time::Duration::from_millis(60));
        window.update(|window, _| window.refresh());
        window.run_until_parked();
        // Neither page slides: both are in place while the picture moves.
        let coming = window.debug_bounds("nav-coming").unwrap();
        assert_eq!((coming.left(), coming.size.width), (px(0.), px(600.)));
        assert!(window.debug_bounds("nav-leaving").is_some());
        // Neither page has its picture meanwhile, whatever that lies on.
        assert_eq!(pictures(window), 0);
        view.read_with(window, |pages, _| {
            assert_eq!(pages.card.bounds().unwrap().size.width, px(160.));
            assert_eq!(pages.page.bounds().unwrap().size.width, px(500.));
        });
        if !opens {
            window.simulate_event(skaera::ScrollWheelEvent {
                position: coming.center(),
                delta: skaera::ScrollDelta::Pixels(skaera::point(px(0.), px(-50.))),
                touch_phase: skaera::TouchPhase::Moved,
                ..Default::default()
            });
            window.run_until_parked();
            assert!(window.debug_bounds("nav-coming").is_none());
            assert_eq!(pictures(window), 1);
        }
        crate::motion::advance(std::time::Duration::from_secs_f32(crate::motion::PAGE));
        window.update(|window, _| window.refresh());
        window.run_until_parked();
        assert!(window.debug_bounds("nav-page").is_some());
        assert!(window.debug_bounds("nav-coming").is_none());
        assert_eq!(pictures(window), 1);
    }
    crate::motion::freeze_clock(None);
}

/// How many of the [`Growing`] pages' own pictures are drawn.
fn pictures(window: &mut VisualTestContext) -> usize {
    window.update(|window, _| {
        let scene = window.rendered_scene();
        scene.fills().filter(|(_, colour)| *colour == skaera::red()).count()
    })
}

/// Pages a swipe goes forward through, each drawn before it's gone to.
struct Following {
    at: usize,
    swipe: SwipeState,
}

impl Render for Following {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.entity().downgrade();
        let page = |at: usize| NavigationPage::new(["one", "two"][at], ["One", "Two"][at]);
        div().size_full().child(
            NavigationView::new("nav")
                .page(page(self.at))
                .swipe(&self.swipe)
                .forward_follows(true)
                .when(self.at == 0, |nav| {
                    nav.on_forward(move |_, cx| {
                        view.update(cx, |pages, cx| {
                            pages.at = 1;
                            cx.notify();
                        })
                        .ok();
                    })
                })
                .when(self.swipe.covered() > 0., |nav| nav.over(page(1))),
        )
    }
}

/// The page forward comes in with the fingers over the one shown, which
/// stays; past half way it's gone to, and is where it was drawn.
#[skaera::test]
fn a_swipe_forward_brings_its_page_with_the_fingers(cx: &mut TestAppContext) {
    let (view, window) = open(cx, 600., |_, _| Following {
        at: 0,
        swipe: SwipeState::default(),
    });
    let moved = |window: &mut VisualTestContext, by: f32, touch_phase| {
        window.simulate_event(skaera::ScrollWheelEvent {
            position: skaera::point(px(300.), px(300.)),
            delta: skaera::ScrollDelta::Pixels(skaera::point(px(by), px(0.))),
            touch_phase,
            ..Default::default()
        });
        window.run_until_parked();
    };
    crate::motion::freeze_clock(Some(std::time::Instant::now()));
    for (swiped, at) in [(-150., 0), (-450., 1)] {
        moved(window, swiped, skaera::TouchPhase::Moved);
        let over = window.debug_bounds("nav-over").unwrap();
        assert_eq!((over.left(), over.size.width), (px(600. + swiped), px(600.)));
        // The line is on its own edge, not on the page it covers.
        let line = window.debug_bounds("page-edge-line").unwrap();
        assert_eq!((line.left(), line.size.width), (over.left(), px(1.)));
        let page = window.debug_bounds("nav-page").unwrap();
        assert_eq!(page.left(), px(0.));
        assert!((f32::from(page.size.width) - 600.).abs() < 1., "{page:?}");
        crate::motion::advance(std::time::Duration::from_millis(300));
        moved(window, 0., skaera::TouchPhase::Ended);
        assert!(window.debug_bounds("nav-over").is_none());
        assert!(window.debug_bounds("page-edge-line").is_none());
        assert_eq!(window.debug_bounds("nav-page").unwrap().left(), px(0.));
        view.read_with(window, |pages, _| assert_eq!(pages.at, at));
    }
    crate::motion::freeze_clock(None);
}

#[skaera::test]
fn a_quick_tap_on_the_uncovered_page_after_a_back_flick_registers(cx: &mut TestAppContext) {
    #[derive(Default)]
    struct Stack {
        swipe: SwipeState,
        back: bool,
        taps: usize,
    }
    impl Render for Stack {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let root = NavigationPage::new("home", "Home").content(
                div().id("card").size_full().on_click(cx.listener(|stack, _, _, _| stack.taps += 1)),
            );
            let nav = NavigationView::new("nav").swipe(&self.swipe);
            if self.back {
                nav.page(root)
            } else {
                let view = cx.entity();
                nav.page(NavigationPage::new("detail", "Detail"))
                    .depth(1).under(root)
                    .on_pop(move |_, cx| view.update(cx, |stack, cx| {
                        stack.back = true;
                        cx.notify();
                    }))
            }
        }
    }
    let (view, window) = open(cx, 390., |_, _| Stack::default());
    motion::freeze_clock(Some(std::time::Instant::now()));
    window.update(|window, cx| {
        cx.set_animations_enabled(true);
        window.refresh();
    });
    window.run_until_parked();
    let position = point(px(30.), px(200.));
    let touch = |window: &mut VisualTestContext, phase, dx| {
        let event = skaera::ScrollWheelEvent {
            position,
            delta: skaera::ScrollDelta::Pixels(point(px(dx), px(0.))),
            touch_phase: phase,
            ..Default::default()
        };
        let result = window.update(|w, cx| w.dispatch_event(skaera::PlatformInput::ScrollWheel(event), cx));
        window.run_until_parked();
        result.default_prevented
    };
    use skaera::TouchPhase::*;
    touch(window, Started, 0.);
    for _ in 0..5 {
        motion::advance(Duration::from_millis(16));
        touch(window, Moved, 60.);
    }
    touch(window, Ended, 0.);
    assert!(window.debug_bounds("nav-under").unwrap().contains(&position));
    assert!(!touch(window, Started, 0.), "iOS must still send the tap");
    window.simulate_click(position, Modifiers::default());
    view.read_with(window, |stack, _| assert!(stack.back && stack.taps == 1));
    motion::freeze_clock(None);
}

#[skaera::test]
fn a_pushed_page_has_back_and_its_title_centred(cx: &mut TestAppContext) {
    let (view, window) = open(cx, 600., |_, _| Pages {
        depth: 0,
        popped: 0,
        forward: 0,
    });
    // The first page has no Back.
    assert!(window.debug_bounds("nav-back").is_none());
    view.update(window, |pages, cx| {
        pages.depth = 1;
        cx.notify();
    });
    window.run_until_parked();
    let back = window.debug_bounds("nav-back").unwrap();
    // Back is an icon alone: as wide as it's tall.
    assert_eq!(back.size.width, back.size.height);
    let title = window.debug_bounds("nav-Steam-title").unwrap();
    let header = window.debug_bounds("nav-Steam-header").unwrap();
    assert!(title.left() > back.right() - px(1.));
    let nodes = window.a11y_tree();
    find(&nodes, Role::Heading, "Steam");
    find(&nodes, Role::Button, "Back");
    assert!(header.size.width == px(600.));
    click(window, "nav-back");
    view.read_with(window, |pages, _| {
        assert_eq!((pages.depth, pages.popped), (0, 1))
    });
}

#[skaera::test]
fn back_keys_and_the_mouses_buttons_go_back_and_forward(cx: &mut TestAppContext) {
    let (view, window) = open(cx, 600., |_, _| Pages {
        depth: 2,
        popped: 0,
        forward: 0,
    });
    let body = window.debug_bounds("body").unwrap().center();
    window.simulate_mouse_move(body, None, Modifiers::default());
    window.simulate_mouse_down(
        body,
        MouseButton::Navigate(skaera::NavigationDirection::Back),
        Modifiers::default(),
    );
    window.run_until_parked();
    view.read_with(window, |pages, _| assert_eq!(pages.depth, 1));
    window.simulate_mouse_down(
        body,
        MouseButton::Navigate(skaera::NavigationDirection::Forward),
        Modifiers::default(),
    );
    window.run_until_parked();
    view.read_with(window, |pages, _| assert_eq!(pages.forward, 1));
    // With the keyboard inside the view.
    click(window, "body");
    window.simulate_keystrokes("alt-right");
    view.read_with(window, |pages, _| assert_eq!(pages.forward, 2));
    window.simulate_keystrokes("alt-left");
    view.read_with(window, |pages, _| assert_eq!(pages.depth, 0));
    // The first page has nowhere back to go.
    window.simulate_keystrokes("escape");
    view.read_with(window, |pages, _| assert_eq!(pages.popped, 2));
}

#[test]
fn back_and_forward_keys_are_alt_and_an_arrow() {
    let key = |text: &str| skaera::Keystroke::parse(text).unwrap();
    assert!(is_back_key(&key("alt-left")));
    assert!(!is_back_key(&key("left")));
    assert!(!is_back_key(&key("ctrl-alt-left")));
    assert!(is_forward_key(&key("alt-right")));
}

// The view switchers.

struct Tabs {
    active: usize,
    width: f32,
}

impl Render for Tabs {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        let view = cx.entity().downgrade();
        let items = [
            ViewSwitcherItem::new("library", "Library").icon("library"),
            ViewSwitcherItem::new("store", "Store").icon("store"),
            ViewSwitcherItem::new("shelf", "Shelf").disabled(true),
            ViewSwitcherItem::new("friends", "Friends")
                .icon("people")
                .badge(3),
        ];
        let activate = move |index: &usize, _: &mut Window, cx: &mut skaera::App| {
            let index = *index;
            view.update(cx, |tabs, cx| {
                tabs.active = index;
                cx.notify();
            })
            .ok();
        };
        let at_foot = breakpoints::switcher_at_foot(self.width);
        let debug = |prefix: &'static str| {
            move |index: usize, tab: skaera::Stateful<skaera::Div>| {
                tab.debug_selector(move || format!("{prefix}-{index}"))
            }
        };
        let header = items
            .iter()
            .cloned()
            .fold(
                ViewSwitcher::new("header-switcher").label("Views"),
                |s, item| s.item(item),
            )
            .active(self.active)
            .on_activate(activate.clone());
        let bar = items
            .iter()
            .cloned()
            .fold(
                ViewSwitcherBar::new("bar-switcher").label("Views"),
                |s, item| s.item(item),
            )
            .active(self.active)
            .on_activate(activate.clone());
        let inline = items
            .iter()
            .cloned()
            .fold(
                InlineViewSwitcher::new("inline-switcher").label("Shown"),
                |s, item| s.item(item),
            )
            .active(self.active)
            .on_activate(activate);
        ToolbarView::new("tabs-view")
            .when(!at_foot, |view| {
                view.top_bar(header.build_with(&style, debug("header")))
            })
            .content(div().child(inline.build_with(&style, debug("inline"))))
            .when(at_foot, |view| {
                view.floating_bar(bar.build_with(&style, debug("bar")))
            })
            .build(&style)
    }
}

/// Tabs that have icons and a count while there's room.
struct Roomy(bool);

impl Render for Roomy {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        let item = ViewSwitcherItem::new("mods", "Mods");
        let item = match self.0 {
            true => item.icon("library").badge(12),
            false => item,
        };
        let tabs = InlineViewSwitcher::new("roomy").item(item);
        let debug = |_, tab: skaera::Stateful<skaera::Div>| tab.debug_selector(|| "roomy-tab".into());
        div().flex().child(tabs.build_with(&style, debug))
    }
}

/// They used to vanish at once, and what's after them jump.
#[skaera::test]
fn a_tabs_icon_and_count_shrink_away_and_grow_back(cx: &mut TestAppContext) {
    let (view, window) = open(cx, 700., |_, _| Roomy(false));
    window.update(|_, cx| cx.set_animations_enabled(true));
    motion::freeze_clock(Some(motion::now()));
    let wide = |window: &mut VisualTestContext| {
        f32::from(window.debug_bounds("roomy-tab").unwrap().size.width)
    };
    let set = |roomy, window: &mut VisualTestContext| {
        view.update(window, |view, cx| {
            view.0 = roomy;
            cx.notify();
        });
        window.run_until_parked();
    };
    let bare = wide(window);
    set(true, window);
    assert!((wide(window) - bare).abs() < 1., "it starts from nothing");
    later(window, 100);
    let part = wide(window);
    later(window, 2_000);
    let whole = wide(window);
    // An icon and its gap, a count and its own. Neither leaves one behind.
    assert_eq!((bare, whole), (28. + 32., bare + 2. * (16. + 8.)));
    assert!(bare < part && part < whole, "{bare} {part} {whole}");
    set(false, window);
    assert!((wide(window) - whole).abs() < 1.);
    later(window, 100);
    assert!(wide(window) > bare && wide(window) < whole);
    later(window, 2_000);
    assert_eq!(wide(window), bare);
    motion::freeze_clock(None);
}

/// A count used to take all the height a label under its icon had.
#[skaera::test]
fn at_the_foot_a_tab_with_a_count_keeps_its_label(cx: &mut TestAppContext) {
    let (_, window) = open(cx, 360., |_, _| Tabs {
        active: 0,
        width: 360.,
    });
    let plain = window.debug_bounds("store-under").unwrap();
    let counted = window.debug_bounds("friends-under").unwrap();
    assert_eq!(
        (counted.top(), counted.size.height),
        (plain.top(), plain.size.height)
    );
    // And there's room under it, inside the tab's fill.
    let tab = window.debug_bounds("bar-3").unwrap();
    assert!(tab.bottom() - counted.bottom() >= px(4.), "{tab:?} {counted:?}");
}

#[skaera::test]
fn docked_tab_highlights_keep_their_corners(cx: &mut TestAppContext) {
    let (_, window) = open(cx, 900., |_, _| Tabs { active: 0, width: 900. });
    for id in ["header-0", "inline-0"] {
        let bounds = window.debug_bounds(id).unwrap();
        window.update(|w, _| {
            let scale = w.scale_factor();
            let tab = w.rendered_scene().quads().iter().find(|q| {
                q.bounds == bounds.scale(scale) && q.corner_radii.top_left.0 > 0.
            }).expect("selected tab fill");
            assert_eq!(tab.corner_radii.top_left.0 / scale, 12., "{id}");
        });
    }
}

#[skaera::test]
fn a_view_switchers_tabs_fill_in_place_as_theyre_chosen(cx: &mut TestAppContext) {
    let (view, window) = open(cx, 900., |_, _| Tabs {
        active: 0,
        width: 900.,
    });
    let library = window.debug_bounds("header-0").unwrap();
    let store = window.debug_bounds("header-1").unwrap();
    assert!(store.left() >= library.right());
    click(window, "header-1");
    view.read_with(window, |tabs, _| assert_eq!(tabs.active, 1));
    // Nothing moved: the choice filled where it is.
    assert_eq!(window.debug_bounds("header-1").unwrap(), store);
    // A disabled tab takes no click.
    click(window, "header-2");
    view.read_with(window, |tabs, _| assert_eq!(tabs.active, 1));
    click(window, "inline-3");
    view.read_with(window, |tabs, _| assert_eq!(tabs.active, 3));
    // Wide, the bar at the foot isn't shown.
    assert!(window.debug_bounds("bar-0").is_none());
}

#[skaera::test]
fn a_narrow_window_has_its_switcher_along_the_foot(cx: &mut TestAppContext) {
    let (view, window) = open(cx, 380., |_, _| Tabs {
        active: 0,
        width: 380.,
    });
    assert!(window.debug_bounds("header-0").is_none());
    let first = window.debug_bounds("bar-0").unwrap();
    let last = window.debug_bounds("bar-3").unwrap();
    // The tabs share the bar's width, at the window's foot.
    assert_eq!(first.size.width, last.size.width);
    assert!(first.bottom() > px(640.), "{first:?}");
    assert!(last.right() <= px(380.));
    click(window, "bar-1");
    view.read_with(window, |tabs, _| assert_eq!(tabs.active, 1));
}

#[skaera::test]
fn screen_readers_hear_a_view_switchers_tabs(cx: &mut TestAppContext) {
    let (_, window) = open(cx, 900., |_, _| Tabs {
        active: 1,
        width: 900.,
    });
    let nodes = window.a11y_tree();
    let lists = all(&nodes, Role::TabList);
    assert_eq!(lists.len(), 2);
    find(&nodes, Role::TabList, "Views");
    find(&nodes, Role::TabList, "Shown");
    let tabs: Vec<_> = all(&nodes, Role::Tab)
        .into_iter()
        .filter(|tab| tab.label() == Some("Store"))
        .collect();
    assert!(tabs.iter().all(|tab| tab.is_selected() == Some(true)));
    let friends = find(&nodes, Role::Tab, "Friends");
    assert_eq!(friends.description(), Some("3"));
    assert_eq!(
        (friends.position_in_set(), friends.size_of_set()),
        (Some(4), Some(4))
    );
    assert!(find(&nodes, Role::Tab, "Shelf").is_disabled());
}

#[skaera::test]
fn arrows_move_along_a_view_switcher_passing_disabled_tabs(cx: &mut TestAppContext) {
    let (view, window) = open(cx, 900., |_, _| Tabs {
        active: 0,
        width: 900.,
    });
    let active = |window: &mut VisualTestContext| view.read_with(window, |tabs, _| tabs.active);
    window.update(|window, _| window.focus_next());
    assert_eq!(focused(window), Some((Role::Tab, "Library".into())));
    window.simulate_keystrokes("right right");
    assert_eq!(focused(window), Some((Role::Tab, "Friends".into())));
    // None of those passed was opened, until Enter says so.
    assert_eq!(active(window), 0);
    window.simulate_keystrokes("enter");
    assert_eq!(active(window), 3);
    // Past the last, the arrow isn't the tabs': nothing is beside them.
    window.simulate_keystrokes("right");
    assert_eq!(focused(window), Some((Role::Tab, "Friends".into())));
    window.simulate_keystrokes("home");
    assert_eq!(focused(window), Some((Role::Tab, "Library".into())));
    assert_eq!(active(window), 3);
    window.simulate_keystrokes("end home enter");
    assert_eq!(active(window), 0);
    window.update(|window, _| window.focus_next());
    window.simulate_keystrokes("space");
    assert_eq!(active(window), 1);
}

/// The middle of the tab called `selector`.
fn middle(window: &mut VisualTestContext, selector: &'static str) -> skaera::Point<skaera::Pixels> {
    window.debug_bounds(selector).unwrap().center()
}

#[skaera::test]
fn a_view_switchers_highlight_slides_to_the_tab_its_let_go_on(cx: &mut TestAppContext) {
    let (view, window) = open(cx, 900., |_, _| Tabs {
        active: 0,
        width: 900.,
    });
    let active = |window: &mut VisualTestContext| view.read_with(window, |tabs, _| tabs.active);
    let none = Modifiers::default();
    let left = MouseButton::Left;
    let [first, second, last] = ["header-0", "header-1", "header-3"].map(|it| middle(window, it));
    window.simulate_mouse_down(first, left, none);
    for to in [first + point(px(20.), px(0.)), second, last] {
        window.simulate_mouse_move(to, left, none);
        window.run_until_parked();
        assert_eq!(active(window), 0, "nothing is shown on the way");
    }
    std::thread::sleep(std::time::Duration::from_millis(80));
    window.simulate_mouse_up(last, left, none);
    window.run_until_parked();
    assert_eq!(active(window), 3);
    // Slid from one tab and let go on it again, that one isn't clicked: the
    // highlight goes there.
    window.simulate_mouse_down(second, left, none);
    window.simulate_mouse_move(first, left, none);
    window.run_until_parked();
    window.simulate_keystrokes("escape");
    window.simulate_mouse_move(second, left, none);
    window.simulate_mouse_up(second, left, none);
    window.run_until_parked();
    assert_eq!(active(window), 3, "Escape put it back");
    // The next click is one.
    window.simulate_click(second, none);
    window.run_until_parked();
    assert_eq!(active(window), 1);
}

#[skaera::test]
fn slide_ownership_stays_in_its_window(cx: &mut TestAppContext) {
    use skaera::{ScrollWheelEvent, TouchPhase};
    let (_, window) = open(cx, 380., |_, _| Tabs { active: 0, width: 380. });
    let first = middle(window, "bar-0");
    window.simulate_event(ScrollWheelEvent {
        position: first,
        touch_phase: TouchPhase::Started,
        ..Default::default()
    });
    assert!(window.update(|w, _| w.handles_slide(first)));
    let other = cx.add_empty_window();
    assert!(!other.update(|w, _| w.handles_slide(first)));
}

/// A finger that moves at once comes as a scroll. One going down the page is
/// the page's.
#[skaera::test]
fn a_finger_slides_a_view_switchers_highlight(cx: &mut TestAppContext) {
    use skaera::{ScrollDelta, ScrollWheelEvent, TouchPhase};
    let (view, window) = open(cx, 380., |_, _| Tabs {
        active: 0,
        width: 380.,
    });
    let active = |window: &mut VisualTestContext| view.read_with(window, |tabs, _| tabs.active);
    let [first, second] = ["bar-0", "bar-1"].map(|it| middle(window, it));
    let finger = |window: &mut VisualTestContext, touch_phase, x, y| {
        window.simulate_event(ScrollWheelEvent {
            position: first,
            delta: ScrollDelta::Pixels(point(x, y)),
            modifiers: Modifiers::default(),
            touch_phase,
        });
        window.run_until_parked();
    };
    let far = second.x - first.x;
    for (across, to) in [(false, 0), (true, 1)] {
        finger(window, TouchPhase::Started, px(0.), px(0.));
        for _ in 0..4 {
            let by = far / 4.;
            let (x, y) = if across { (by, px(0.)) } else { (px(0.), by) };
            finger(window, TouchPhase::Moved, x, y);
            assert_eq!(window.update(|w, _| w.handles_slide(first)), across);
            assert_eq!(active(window), 0);
        }
        std::thread::sleep(std::time::Duration::from_millis(80));
        finger(window, TouchPhase::Ended, px(0.), px(0.));
        assert_eq!(active(window), to);
        assert!(!window.update(|w, _| w.handles_slide(first)));
    }
}

/// Held still and then lifted, a finger isn't heard to lift.
#[skaera::test]
fn a_finger_held_on_a_tab_lets_go_of_it(cx: &mut TestAppContext) {
    use skaera::{ScrollWheelEvent, TouchPhase};
    let (_, window) = open(cx, 380., |_, _| Tabs {
        active: 0,
        width: 380.,
    });
    let first = middle(window, "bar-0");
    window.simulate_event(ScrollWheelEvent {
        position: first,
        touch_phase: TouchPhase::Started,
        ..ScrollWheelEvent::default()
    });
    assert!(window.update(|w, _| w.handles_slide(first)));
    let away = point(px(-10000.), px(-10000.));
    window.simulate_mouse_move(away, None, Modifiers::default());
    assert!(!window.update(|w, _| w.handles_slide(first)));
}

/// However long it's held: a finger still for half a second asks for a menu, and the highlight
/// sprang back as if it had lifted, though there was none.
#[skaera::test]
fn a_finger_holds_a_tab_until_it_lifts(cx: &mut TestAppContext) {
    use skaera::platform::touch::{Gesture, give};
    use skaera::{ScrollWheelEvent, TouchHold, TouchHoldEvent, TouchPhase};
    use std::cell::RefCell;
    let (view, window) = open(cx, 380., |_, _| Tabs {
        active: 0,
        width: 380.,
    });
    let first = middle(window, "bar-0");
    window.simulate_event(ScrollWheelEvent {
        position: first,
        touch_phase: TouchPhase::Started,
        ..ScrollWheelEvent::default()
    });
    let act = |window: &mut VisualTestContext, gesture| {
        let taken = window.update(|window, cx| {
            let (window, cx) = (RefCell::new(window), RefCell::new(cx));
            give(gesture, Modifiers::default(), |input| {
                window.borrow_mut().dispatch_event(input, *cx.borrow_mut())
            })
        });
        window.run_until_parked();
        taken
    };
    act(window, Gesture::Touch { position: first });
    act(window, Gesture::Rest { position: first });
    assert!(act(window, Gesture::Hold { position: first }));
    assert!(!act(window, Gesture::ContextMenu { position: first }), "there's no menu");
    assert!(window.update(|w, _| w.handles_slide(first)), "it's still held");
    // Lifted, it's a click, and has hold of nothing.
    act(window, Gesture::Click { position: first, count: 1 });
    assert!(!window.update(|w, _| w.handles_slide(first)));
    assert_eq!(view.read_with(window, |tabs, _| tabs.active), 0);
    // A menu that does open takes the finger.
    window.simulate_event(ScrollWheelEvent {
        position: first,
        touch_phase: TouchPhase::Started,
        ..ScrollWheelEvent::default()
    });
    assert!(window.update(|w, _| w.handles_slide(first)));
    window.simulate_event(TouchHoldEvent { position: first, phase: TouchHold::Opened });
    assert!(!window.update(|w, _| w.handles_slide(first)));
}

struct Headed;

impl Render for Headed {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        let tabs = ViewSwitcher::new("headed")
            .item(ViewSwitcherItem::new("one", "One"))
            .item(ViewSwitcherItem::new("two", "Two"))
            .on_activate(|_, _, _| {})
            .build_with(&style, |index, tab| {
                tab.debug_selector(move || format!("headed-{index}"))
            });
        div().size_full().child(crate::HeaderBar::new("header").end(tabs))
    }
}

#[skaera::test]
fn sliding_a_tab_in_a_header_leaves_the_window_where_it_is(cx: &mut TestAppContext) {
    use crate::window::{WindowAction, record_actions, recorded_actions};
    let (_, window) = open(cx, 700., |_, _| Headed);
    window.update(|_, cx| record_actions(cx));
    let one = middle(window, "headed-0");
    for (by, moved) in [(point(px(40.), px(2.)), false), (point(px(2.), px(20.)), true)] {
        window.simulate_mouse_down(one, MouseButton::Left, Modifiers::default());
        for part in [0.1, 0.5, 1.] {
            let to = one + by.map(|by| by * part);
            window.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
        }
        window.simulate_mouse_up(one + by, MouseButton::Left, Modifiers::default());
        window.run_until_parked();
        let actions = window.update(|_, cx| recorded_actions(cx));
        assert_eq!(actions.contains(&WindowAction::Move), moved, "{by:?}");
    }
    // Nor does one put back with Escape, moved on.
    window.update(|_, cx| record_actions(cx));
    window.simulate_mouse_down(one, MouseButton::Left, Modifiers::default());
    for (by, key) in [(10., true), (40., false), (60., false)] {
        let to = one + point(px(by), px(0.));
        window.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
        if key {
            window.simulate_keystrokes("escape");
        }
    }
    window.simulate_mouse_up(one, MouseButton::Left, Modifiers::default());
    assert!(window.update(|_, cx| recorded_actions(cx)).is_empty());
}

// The toolbar view.

struct Scrolled {
    scroll: ScrollHandle,
    frosted: bool,
}

impl Render for Scrolled {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        ToolbarView::new("view")
            .top_bar(div().debug_selector(|| "top".into()).h(px(56.)))
            .bottom_bar(div().debug_selector(|| "bottom".into()).h(px(56.)))
            .scroll(&self.scroll)
            .frosted(self.frosted)
            .content(
                div()
                    .id("scrolled")
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .child(div().debug_selector(|| "long".into()).h(px(2000.))),
            )
            .build(&style)
    }
}

#[skaera::test]
fn a_toolbar_views_bars_frame_its_content(cx: &mut TestAppContext) {
    let (_, window) = open(cx, 600., |_, _| Scrolled {
        scroll: ScrollHandle::new(),
        frosted: false,
    });
    let top = window.debug_bounds("top").unwrap();
    let content = window.debug_bounds("view-content").unwrap();
    let bottom = window.debug_bounds("bottom").unwrap();
    assert_eq!(top.top(), px(0.));
    assert_eq!(content.top(), top.bottom());
    assert_eq!(bottom.top(), content.bottom());
    assert_eq!(bottom.bottom(), px(700.));
}

#[skaera::test]
fn a_frosted_toolbar_views_content_runs_under_its_top_bar(cx: &mut TestAppContext) {
    let (_, window) = open(cx, 600., |_, _| Scrolled {
        scroll: ScrollHandle::new(),
        frosted: true,
    });
    let top = window.debug_bounds("top").unwrap();
    let content = window.debug_bounds("view-content").unwrap();
    assert_eq!(content.top(), px(0.));
    assert_eq!(top.top(), px(0.));
    assert_eq!(window.debug_bounds("view-top").unwrap().top(), px(0.));
}

/// A toolbar view whose shadows are the app's to set: no bars of its own,
/// under a header outside it, with column titles fixed at its top.
struct AppShadows {
    top: f32,
}

impl Render for AppShadows {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        ToolbarView::new("view")
            .top_shadow(EdgeShadow::Strength(self.top))
            .bottom_shadow(EdgeShadow::Strength(0.))
            .shadow_inset(1.)
            .content_top(30.)
            .content(div().size_full())
            .build(&style)
    }
}

#[skaera::test]
fn a_toolbar_views_shadows_can_take_the_apps_strengths(cx: &mut TestAppContext) {
    let (view, window) = open(cx, 600., |_, _| AppShadows { top: 0.5 });
    let content = window.debug_bounds("view-content").unwrap();
    let top = window.debug_bounds("view-top-shadow").unwrap();
    // Below the column titles, clear of the sides, its standard height.
    assert_eq!(top.top(), content.top() + px(30.));
    assert_eq!(top.left(), content.left() + px(1.));
    assert_eq!(top.right(), content.right() - px(1.));
    assert_eq!(top.size.height, px(toolbar_view::SHADOW_HEIGHT));
    // None is nothing drawn.
    assert!(window.debug_bounds("view-bottom-shadow").is_none());
    view.update(window, |view, cx| {
        view.top = 0.;
        cx.notify();
    });
    window.run_until_parked();
    assert!(window.debug_bounds("view-top-shadow").is_none());
}

#[skaera::test]
fn a_toolbar_views_scroll_shadows_fall_along_its_bars(cx: &mut TestAppContext) {
    let (_, window) = open(cx, 600., |_, _| Scrolled {
        scroll: ScrollHandle::new(),
        frosted: false,
    });
    let content = window.debug_bounds("view-content").unwrap();
    let top = window.debug_bounds("view-top-shadow").unwrap();
    let bottom = window.debug_bounds("view-bottom-shadow").unwrap();
    assert_eq!(top.top(), content.top());
    assert_eq!(bottom.bottom(), content.bottom());
    assert_eq!(top.size.width, content.size.width);
}

// The clamp.

#[test]
fn a_clamp_tightens_as_libadwaitas() {
    let clamp = Clamp::new();
    assert_eq!(clamp.width_in(320.), 320.);
    assert_eq!(clamp.width_in(400.), 400.);
    let between = clamp.width_in(500.);
    assert!(between > 400. && between < 500., "{between}");
    assert_eq!(clamp.width_in(1200.), 600.);
    // It never grows past its room or its maximum.
    for room in (300..1400).step_by(50) {
        let width = clamp.width_in(room as f32);
        assert!(width <= room as f32 && width <= 600.);
    }
}

struct Column;

impl Render for Column {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .w(px(1000.))
            .child(Clamp::new().child(div().debug_selector(|| "column".into()).h(px(10.))))
    }
}

#[skaera::test]
fn a_clamp_centres_its_column(cx: &mut TestAppContext) {
    let (_, window) = open(cx, 1000., |_, _| Column);
    let column = window.debug_bounds("column").unwrap();
    assert_eq!(column.size.width, px(600.));
    assert_eq!(column.left(), px(200.));
}

// The path bar.

struct Path {
    opened: Option<usize>,
    edits: usize,
    target: Option<usize>,
    field: Option<skaera::Entity<crate::TextInput>>,
}

impl Render for Path {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        let view = cx.entity().downgrade();
        let edit = view.clone();
        div()
            .id("window")
            .key_context("PathWindow")
            .on_action(cx.listener(|path, _: &path_bar::EditLocation, _, cx| {
                path.edits += 1;
                cx.notify();
            }))
            .w(px(500.))
            .flex()
            .child(
                PathBar::new("path")
                    .segment(PathSegment::new("Home").icon("user-home"))
                    .segment(PathSegment::new("Pictures"))
                    .segment(PathSegment::new("Lofoten trip"))
                    .drop_target(self.target)
                    .editing(self.field.clone())
                    .on_activate(move |&index, _, cx| {
                        view.update(cx, |path, cx| {
                            path.opened = Some(index);
                            cx.notify();
                        })
                        .ok();
                    })
                    .on_edit(move |_, cx| {
                        edit.update(cx, |path, cx| {
                            path.edits += 1;
                            cx.notify();
                        })
                        .ok();
                    })
                    .build(&style),
            )
    }
}

fn path(cx: &mut TestAppContext) -> (skaera::Entity<Path>, &mut VisualTestContext) {
    cx.update(|cx| path_bar::bind_keys(cx, "PathWindow"));
    open(cx, 800., |_, _| Path {
        opened: None,
        edits: 0,
        target: None,
        field: None,
    })
}

#[skaera::test]
fn path_bar_paints_the_same_corners_as_search(cx: &mut TestAppContext) {
    let (_, window) = path(cx);
    let bounds = window.debug_bounds("path").unwrap();
    window.update(|w, _| {
        let scale = w.scale_factor();
        let frame = bounds.scale(scale);
        assert!(w.rendered_scene().quads().iter().any(|q| {
            q.bounds == frame && (q.corner_radii.top_left.0 / scale - 12.).abs() < 0.01
        }));
    });
}

#[skaera::test]
fn a_path_bars_folders_open_and_the_last_edits_the_location(cx: &mut TestAppContext) {
    let (view, window) = path(cx);
    let home = window.debug_bounds("path-0").unwrap();
    let track = window.debug_bounds("path").unwrap();
    assert!(home.left() > track.left() && home.left() < track.left() + px(8.));
    click(window, "path-1");
    view.read_with(window, |path, _| assert_eq!(path.opened, Some(1)));
    click(window, "path-2");
    view.read_with(window, |path, _| assert_eq!(path.edits, 1));
    // So does the track beside the folders.
    window.simulate_click(
        skaera::point(track.right() - px(20.), track.center().y),
        Modifiers::default(),
    );
    window.run_until_parked();
    view.read_with(window, |path, _| assert_eq!(path.edits, 2));
}

#[skaera::test]
fn a_path_bar_is_heard_and_used_from_the_keyboard(cx: &mut TestAppContext) {
    let (view, window) = path(cx);
    let nodes = window.a11y_tree();
    find(&nodes, Role::Navigation, "Location");
    let current = find(&nodes, Role::Button, "Lofoten trip");
    assert!(current.description().is_some());
    window.update(|window, _| window.focus_next());
    assert_eq!(focused(window), Some((Role::Button, "Home".into())));
    window.simulate_keystrokes("enter");
    view.read_with(window, |path, _| assert_eq!(path.opened, Some(0)));
    // Ctrl+L, bound in the window's context, asks for the location.
    window.simulate_keystrokes("ctrl-l");
    view.read_with(window, |path, _| assert_eq!(path.edits, 1));
}

#[skaera::test]
fn a_path_bar_holds_the_location_field_while_editing(cx: &mut TestAppContext) {
    let (view, window) = path(cx);
    view.update(window, |path, cx| {
        let field =
            cx.new(|cx| crate::TextInput::new("~/Pictures/Lofoten trip", "", cx).label("Location"));
        path.field = Some(field);
        path.target = Some(1);
        cx.notify();
    });
    window.run_until_parked();
    assert!(window.debug_bounds("path-0").is_none());
    let nodes = window.a11y_tree();
    let field = find(&nodes, Role::TextInput, "Location");
    assert_eq!(field.value(), Some("~/Pictures/Lofoten trip"));
}

// The focus ring, following a window's plain Tab stops.

struct Plain {
    ring: crate::focus::Ring,
}

impl Render for Plain {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.ring.begin();
        self.ring.follow_focus(true);
        div()
            .size_full()
            .p(px(40.))
            .child(
                div()
                    .id("plain")
                    .debug_selector(|| "plain".into())
                    .tab_index(0)
                    .role(Role::Button)
                    .aria_label("Plain")
                    .w(px(120.))
                    .h(px(36.))
                    .rounded(px(18.)),
            )
            .child(self.ring.overlay(true, false))
    }
}

#[skaera::test]
fn the_ring_follows_a_plain_tab_stop_when_asked(cx: &mut TestAppContext) {
    let ring = crate::focus::Ring::default();
    let held = ring.clone();
    let (_, window) = open(cx, 600., move |_, _| Plain { ring: held });
    assert!(ring.trajectory().is_none());
    window.update(|window, _| window.focus_next());
    window.run_until_parked();
    let plain = window.debug_bounds("plain").unwrap();
    let (_, settled) = ring.trajectory().expect("a ring");
    // Just outside it, all round.
    assert_eq!(settled, plain.dilate(skaera::px(crate::focus::REACH)));
}

/// Rows on a card, lit from edge to edge.
struct Rows {
    ring: crate::focus::Ring,
}

impl Render for Rows {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        self.ring.begin();
        self.ring.follow_focus(true);
        let row = |id: &'static str| crate::ActionRow::new(id).id(id).on_click(|_, _, _| {});
        let toggle = |id: &'static str| {
            let row = crate::SwitchRow::new(id, id, true).subtitle("What it does");
            row.on_toggle(|_, _, _| {}).build(&style)
        };
        div()
            .size_full()
            .p(px(40.))
            .child(
                crate::PreferencesGroup::new()
                    .heading("Card")
                    .row(row("first").build(&style))
                    .row(row("middle").build(&style))
                    // The ring given to it, or following the focus.
                    .row(toggle("switch"))
                    .row(self.ring.card_row(toggle("ringed"), "ringed".into(), cx))
                    .row(row("last").build(&style))
                    .build(&style),
            )
            .child(self.ring.overlay(true, false))
    }
}

#[skaera::test]
fn the_ring_goes_round_the_whole_of_a_row(cx: &mut TestAppContext) {
    let ring = crate::focus::Ring::default();
    let held = ring.clone();
    let (_, window) = open(cx, 600., move |_, _| Rows { ring: held });
    let card = window.debug_bounds("group-Card").unwrap();
    for row in ["first", "middle", "switch", "ringed", "last"] {
        window.update(|window, _| match row {
            "first" => window.focus_next(),
            _ => {
                window.focus_toward(skaera::FocusDirection::Down);
            }
        });
        window.run_until_parked();
        let at = window.debug_bounds(row).unwrap();
        let (_, settled) = ring.trajectory().expect("a ring");
        let lit = settled.dilate(px(-crate::focus::REACH));
        let clear = px(6.);
        assert_eq!((lit.left(), lit.right()), (card.left() + clear, card.right() - clear), "{row}");
        assert!(lit.top() > at.top() && lit.bottom() < at.bottom(), "{row}");
    }
}

/// Seven tabs with icons along a phone's foot.
struct ManyTabs;

impl Render for ManyTabs {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        let names = [
            "Overview",
            "Settings",
            "Saves",
            "Add-ons",
            "Achievements",
            "News",
            "Workshop",
        ];
        let bar = names.iter().fold(
            ViewSwitcherBar::new("many").label("Game page"),
            |bar, name| bar.item(ViewSwitcherItem::new(*name, *name).icon("library")),
        );
        ToolbarView::new("many-view")
            .content(div())
            .floating_bar(bar.build_with(&style, |index, tab| {
                tab.debug_selector(move || format!("many-{index}"))
            }))
            .build(&style)
    }
}

#[skaera::test]
fn a_bars_tabs_with_icons_stack_them_over_their_labels_to_share_a_phone(cx: &mut TestAppContext) {
    let (_, window) = open(cx, 360., |_, _| ManyTabs);
    let first = window.debug_bounds("many-0").unwrap();
    let last = window.debug_bounds("many-6").unwrap();
    assert!(last.right() <= px(360.), "{last:?}");
    assert_eq!(first.size.width, last.size.width);
    // Icon over label: each tab is a column, about as tall as the bar.
    assert!(first.size.height >= px(32.), "{first:?}");
}

#[skaera::test]
fn a_bars_long_label_takes_more_of_its_width_than_a_short_one(cx: &mut TestAppContext) {
    // With room to spare, each tab starts from its label's width, so a
    // long label isn't cut short beside a short one.
    let (_, window) = open(cx, 640., |_, _| ManyTabs);
    let achievements = window.debug_bounds("many-4").unwrap();
    let news = window.debug_bounds("many-5").unwrap();
    assert!(achievements.size.width > news.size.width, "{achievements:?} {news:?}");
}

/// A game page's five tabs along a phone's foot.
struct FiveTabs;

impl Render for FiveTabs {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        let names = ["Overview", "Settings", "Saves", "Achievements", "News"];
        let bar = names.iter().fold(
            ViewSwitcherBar::new("five").label("Game page"),
            |bar, name| bar.item(ViewSwitcherItem::new(*name, *name).icon("library")),
        );
        ToolbarView::new("five-view")
            .content(div())
            .floating_bar(bar.build_with(&style, |index, tab| {
                tab.debug_selector(move || format!("five-{index}"))
            }))
            .build(&style)
    }
}

#[skaera::test]
fn five_tabs_words_fit_a_phones_foot_whole(cx: &mut TestAppContext) {
    // At a phone's narrowest, every tab still has room for its whole label:
    // "Achievements" as wide as it needs beside the rest.
    let (_, window) = open(cx, 330., |_, _| FiveTabs);
    let squeezed = window.debug_bounds("five-3").unwrap().size.width;
    let last = window.debug_bounds("five-4").unwrap();
    assert!(last.right() <= px(330.), "{last:?}");
    assert!(squeezed >= px(80.), "Achievements is {squeezed:?} wide");
}

/// Tapped one after another, tabs have one highlight between them: the one that slides. A
/// tab under a finger had a fill of its own, still there as the highlight set off.
#[skaera::test]
fn a_finger_on_a_tab_gives_it_no_highlight_of_its_own(cx: &mut TestAppContext) {
    use skaera::{Bounds, ScaledPixels, ScrollWheelEvent, TouchHold, TouchHoldEvent, TouchPhase};
    let (_, window) = open(cx, 400., |_, _| FiveTabs);
    let tab = window.debug_bounds("five-2").unwrap();
    let on_it = |window: &mut VisualTestContext| {
        window.update(|window, _| window.refresh());
        window.run_until_parked();
        window.update(|window, _| {
            let tab = tab.scale(window.scale_factor());
            let fills = window.rendered_scene().fills();
            let within = |at: &Bounds<ScaledPixels>| {
                tab.contains(&at.center()) && at.size.width <= tab.size.width + ScaledPixels(1.)
            };
            fills.filter(|(at, colour)| within(at) && colour.a > 0.).count()
        })
    };
    let before = on_it(window);
    let position = tab.center();
    window.simulate_event(ScrollWheelEvent {
        position,
        touch_phase: TouchPhase::Started,
        ..Default::default()
    });
    window.simulate_event(TouchHoldEvent { position, phase: TouchHold::Touched });
    window.simulate_mouse_move(position, None, Modifiers::default());
    assert_eq!(on_it(window), before);
}

/// A finger that goes along the tabs feels each it goes over, then the end; one that taps feels
/// the tab that's shown change. A mouse feels nothing.
#[skaera::test]
fn a_finger_feels_the_tabs(cx: &mut TestAppContext) {
    use skaera::{Haptic, ScrollDelta, ScrollWheelEvent, TouchHold, TouchHoldEvent, TouchPhase};
    let (view, window) = open(cx, 380., |_, _| Tabs {
        active: 1,
        width: 380.,
    });
    let [first, second, last] = ["bar-0", "bar-1", "bar-3"].map(|it| middle(window, it));
    window.simulate_click(second, Modifiers::default());
    assert_eq!(window.haptics(), [], "a mouse");
    let land = |window: &mut VisualTestContext, position| {
        window.simulate_event(ScrollWheelEvent {
            position,
            touch_phase: TouchPhase::Started,
            ..Default::default()
        });
        window.simulate_event(TouchHoldEvent { position, phase: TouchHold::Touched });
    };
    let slide = |window: &mut VisualTestContext, x| {
        // Further apart than two that would be felt as one.
        std::thread::sleep(Duration::from_millis(40));
        window.simulate_event(ScrollWheelEvent {
            position: first,
            delta: ScrollDelta::Pixels(point(x, px(0.))),
            modifiers: Modifiers::default(),
            touch_phase: TouchPhase::Moved,
        });
        window.haptics()
    };
    land(window, first);
    window.simulate_click(first, Modifiers::default());
    assert_eq!(view.read_with(window, |tabs, _| tabs.active), 0);
    assert_eq!(window.haptics(), [Haptic::Click]);
    std::thread::sleep(Duration::from_millis(40));
    land(window, first);
    assert_eq!(slide(window, px(10.)), [], "still on the first");
    assert_eq!(slide(window, second.x - first.x), [Haptic::Tick]);
    assert_eq!(slide(window, px(1.)), []);
    assert_eq!(slide(window, last.x - second.x), [Haptic::Tick]);
    assert_eq!(slide(window, px(80.)), [Haptic::Stop], "past the last");
}

/// A view with no bottom bar, asked for a shadow along its foot anyway.
struct NoFootBar {
    bar: bool,
}

impl Render for NoFootBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        let view = ToolbarView::new("foot")
            .top_bar(div().h(px(56.)))
            .content(div().size_full())
            .bottom_shadow(EdgeShadow::Strength(1.));
        if self.bar {
            view.bottom_bar(div().h(px(56.))).build(&style)
        } else {
            view.build(&style)
        }
    }
}

#[skaera::test]
fn a_shadow_falls_on_the_foot_only_under_a_bottom_bar(cx: &mut TestAppContext) {
    // Content running on past the window's foot casts none; a bottom bar over
    // it does.
    let (_, window) = open(cx, 600., |_, _| NoFootBar { bar: false });
    assert!(window.debug_bounds("foot-bottom-shadow").is_none());
    let (_, window) = open(cx, 600., |_, _| NoFootBar { bar: true });
    assert!(window.debug_bounds("foot-bottom-shadow").is_some());
}

/// Put away, an overlay split view's sidebar slides: the content takes the
/// room as it goes, and all of it once it's gone.
#[skaera::test]
fn an_overlay_split_views_sidebar_slides_away(cx: &mut TestAppContext) {
    let (view, window) = open(cx, 900., |_, _| Browser::new(900., true));
    window.update(|_, cx| cx.set_animations_enabled(true));
    let content = |window: &mut VisualTestContext| {
        window.debug_bounds("split-content").unwrap().size.width
    };
    let beside = content(window);
    view.update(window, |browser, cx| {
        browser.show_sidebar = false;
        cx.notify();
    });
    window.run_until_parked();
    crate::motion::advance(std::time::Duration::from_millis(60));
    view.update(window, |_, cx| cx.notify());
    window.run_until_parked();
    let part = content(window);
    assert!(part > beside && part < px(900.), "{part:?}");
    crate::motion::advance(std::time::Duration::from_millis(1000));
    view.update(window, |_, cx| cx.notify());
    window.run_until_parked();
    assert_eq!(content(window), px(900.));
}

/// A logo is larger than an icon, about the same centre, so the titles and
/// the icons above it stay in line.
#[skaera::test]
fn a_logo_is_larger_than_an_icon_and_centred_with_it(cx: &mut TestAppContext) {
    struct Rows;
    impl Render for Rows {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let style = cx.global::<Style>().clone();
            Sidebar::new("rows")
                .section(
                    SidebarSection::new()
                        .item(SidebarItem::new("all", "All games").icon("library"))
                        .item(SidebarItem::new("steam", "Steam").logo("steam")),
                )
                .build(&style)
        }
    }
    style(cx);
    let (_, window) = cx.add_window_view(|_, _| Rows);
    window.run_until_parked();
    let icon = window.debug_bounds("all-icon").unwrap();
    let logo = window.debug_bounds("steam-icon").unwrap();
    assert_eq!((icon.size.width, logo.size.width), (px(16.), px(20.)));
    assert_eq!(icon.center().x, logo.center().x);
}

// A strip of tabs.

/// Two strips over each other, as split view's sides have them, and what
/// was asked of them.
struct Strips {
    tabs: [Vec<&'static str>; 2],
    active: [usize; 2],
    states: [TabBarState; 2],
    width: f32,
    heard: Vec<String>,
    ring: crate::focus::Ring,
}

impl Render for Strips {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        let bar = |side: usize, cx: &mut Context<Self>| {
            let id = ["first", "second"][side];
            let mut bar = TabBar::new(id, &self.states[side], self.width)
                .active(self.active[side])
                .on_activate(cx.listener(move |s, index: &usize, _, cx| {
                    s.active[side] = *index;
                    cx.notify();
                }))
                .on_close(cx.listener(move |s, index: &usize, _, cx| {
                    let gone = s.tabs[side].remove(*index);
                    s.heard.push(format!("close {gone}"));
                    cx.notify();
                }))
                .on_move(cx.listener(move |s, (from, to): &(usize, usize), _, cx| {
                    let tab = s.tabs[side].remove(*from);
                    s.tabs[side].insert(*to, tab);
                    cx.notify();
                }))
                .on_adopt(
                    cx.listener(move |s, (tab, index): &(DraggedTab, usize), _, _| {
                        s.heard.push(format!("{} to {id} at {index}", tab.tab.label));
                    }),
                );
            let view = cx.entity().downgrade();
            bar = bar.on_detach(
                |_, _| skaera::WindowOptions::default(),
                move |tab, window, cx| {
                    let heard = format!("{} out", tab.tab.label);
                    view.update(cx, |s, _| s.heard.push(heard)).ok();
                    window.replace_root(cx, |_, _| Rows {
                        ring: Default::default(),
                    });
                },
            );
            let view = cx.entity().downgrade();
            bar = bar.on_list(move |_, cx| {
                view.update(cx, |s, _| s.heard.push("list".into())).ok();
            });
            let view = cx.entity().downgrade();
            bar = bar.on_new(move |_, cx| {
                view.update(cx, |s, _| s.heard.push("new".into())).ok();
            });
            for name in &self.tabs[side] {
                bar = bar.tab(Tab::new(*name, *name).icon("folder"));
            }
            // Each with its focus ring, as an app has them.
            let ring = &self.ring;
            bar.build_with(&style, |part, el| {
                let name = SharedString::from(format!("{id}-{part:?}"));
                ring.control(el, name.into(), 9., cx)
            })
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(40.))
            .child(bar(0, cx))
            .child(bar(1, cx))
    }
}

const MANY: [&str; 12] = [
    "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l",
];

fn strips<'a>(
    cx: &'a mut TestAppContext,
    first: &[&'static str],
) -> (skaera::Entity<Strips>, &'a mut VisualTestContext) {
    let tabs = [first.to_vec(), vec!["other", "more"]];
    open(cx, 700., |_, _| Strips {
        tabs,
        active: [0, 0],
        states: Default::default(),
        width: 500.,
        heard: Vec::new(),
        ring: Default::default(),
    })
}

#[skaera::test]
fn a_strips_tabs_share_it_and_are_chosen_and_closed(cx: &mut TestAppContext) {
    let (view, window) = strips(cx, &["one", "two", "three", "four"]);
    let at = |window: &mut VisualTestContext, name| window.debug_bounds(name).expect("a tab");
    let (one, three) = (at(window, "one"), at(window, "three"));
    assert_eq!(one.size, three.size);
    assert_eq!(one.top(), three.top(), "side by side, rings and all");
    assert!(three.right() <= at(window, "first-new").left());
    assert!(window.debug_bounds("first-list").is_none(), "they all show");
    click(window, "two");
    view.read_with(window, |s, _| assert_eq!(s.active[0], 1));
    // Its × closes it, without choosing it; so does the middle button.
    click(window, "two-close");
    let middle = at(window, "three").center();
    window.simulate_mouse_down(middle, MouseButton::Middle, Modifiers::default());
    window.simulate_mouse_up(middle, MouseButton::Middle, Modifiers::default());
    click(window, "first-new");
    view.read_with(window, |s, _| {
        assert_eq!(s.heard, ["close two", "close three", "new"]);
        assert_eq!(s.active[0], 1);
    });
    // With one left, there's no strip.
    click(window, "four-close");
    assert!(window.debug_bounds("one").is_none());
    assert_eq!(at(window, "first").size.height, px(0.));
}

#[skaera::test]
fn many_tabs_scroll_with_the_one_shown_in_sight(cx: &mut TestAppContext) {
    let (view, window) = strips(cx, &MANY);
    let track = window.debug_bounds("first").expect("the strip");
    let list = window.debug_bounds("first-list").expect("they're counted");
    let shown = |window: &mut VisualTestContext, name: &'static str| {
        let tab = window.debug_bounds(name).expect("a tab");
        tab.left() >= track.left() && tab.right() <= list.left()
    };
    assert!(shown(window, "a") && !shown(window, "l"));
    assert_eq!(
        window.debug_bounds("a").unwrap().size.width,
        px(TabBar::least(false))
    );
    view.update(window, |s, cx| {
        s.active[0] = 11;
        cx.notify();
    });
    window.run_until_parked();
    window.update(|window, _| window.refresh());
    window.run_until_parked();
    assert!(shown(window, "l") && !shown(window, "a"));
    // From the keyboard, the tab it goes to comes into sight.
    focus_on(window, Role::Tab, "l");
    window.simulate_keystrokes("home");
    window.run_until_parked();
    window.update(|window, _| window.refresh());
    window.run_until_parked();
    assert_eq!(focused(window), Some((Role::Tab, "a".to_owned())));
    assert!(shown(window, "a"));
    window.simulate_keystrokes("right delete");
    click(window, "first-list");
    view.read_with(window, |s, _| assert_eq!(s.heard, ["close b", "list"]));
}

/// The strip narrows for the count as the one opened grows, and it's still
/// scrolled to all the way.
#[skaera::test]
fn a_tab_opened_past_the_end_comes_whole_into_sight(cx: &mut TestAppContext) {
    let (view, window) = strips(cx, &["a", "b", "c", "d"]);
    assert!(window.debug_bounds("first-list").is_none(), "they all fit");
    window.update(|_, cx| cx.set_animations_enabled(true));
    crate::motion::freeze_clock(Some(crate::motion::now()));
    view.update(window, |s, cx| {
        s.tabs[0].push("e");
        s.active[0] = 4;
        cx.notify();
    });
    let mut widths = Vec::new();
    for _ in 0..90 {
        window.run_until_parked();
        widths.push(window.debug_bounds("e").expect("it's opening").size.width);
        crate::motion::advance(std::time::Duration::from_millis(16));
        window.update(|window, _| window.refresh());
    }
    crate::motion::freeze_clock(None);
    assert!(widths[1] < px(40.) && widths.is_sorted(), "{widths:?}");
    assert_eq!(widths[89], px(TabBar::least(false)));
    let (tab, list) = ("e", "first-list");
    let [tab, list] = [tab, list].map(|name| window.debug_bounds(name).expect("it's there"));
    assert!((list.left() - tab.right() - px(4. + 3.)).abs() < px(0.5), "{tab:?} {list:?}");
}

/// On by so many frames, until what moves has come to rest.
fn settle(window: &mut VisualTestContext) {
    crate::motion::freeze_clock(Some(crate::motion::now()));
    for _ in 0..60 {
        crate::motion::advance(std::time::Duration::from_millis(16));
        window.update(|window, _| window.refresh());
        window.run_until_parked();
    }
    crate::motion::freeze_clock(None);
}

/// Pulls the tab called "one" out past the window's left edge.
fn pull_out(window: &mut VisualTestContext) {
    let from = window.debug_bounds("one").expect("a tab").center();
    let left = Some(MouseButton::Left);
    window.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    for to in [from + point(px(9.), px(0.)), point(px(20.), px(300.)), point(px(-30.), px(300.))] {
        window.simulate_mouse_move(to, left, Modifiers::default());
        window.run_until_parked();
    }
}

/// Whether a tab of the first strip is off it, as an app is told.
fn is_out(view: &skaera::Entity<Strips>, window: &mut VisualTestContext) -> bool {
    window.update(|_, cx| view.read(cx).states[0].is_out(cx))
}

/// With nothing to carry it, a tab let go outside opens a window then.
#[skaera::test]
fn a_tab_let_go_outside_gets_a_window(cx: &mut TestAppContext) {
    let (view, window) = strips(cx, &["one", "two", "three"]);
    pull_out(window);
    assert_eq!(window.windows().len(), 1);
    // In the room round the window for its shadow, as good as outside.
    window.update(|window, _| window.set_client_inset(px(12.)));
    let out = point(px(5.), px(300.));
    window.simulate_mouse_up(out, MouseButton::Left, Modifiers::default());
    window.run_until_parked();
    assert_eq!(window.windows().len(), 2);
    view.read_with(window, |s, _| assert_eq!(s.heard, ["one out"]));
}

/// The window goes with the tab, and away again as that's brought back. Let go
/// outside, it's kept; given up, it isn't.
#[skaera::test]
fn a_window_goes_with_a_tab_outside(cx: &mut TestAppContext) {
    use skaera::WindowDrag;
    let (view, window) = strips(cx, &["one", "two", "three"]);
    let source = window.update(|window, _| window.window_handle());
    window.carry_windows(source);
    let dragging = |window: &mut VisualTestContext| {
        window.update(|_, cx| cx.is_dragging::<DraggedTab>())
    };
    pull_out(window);
    assert_eq!(window.windows().len(), 2);
    assert!(!is_out(&view, window), "it has a window of its own");
    for (event, windows) in [(WindowDrag::In, 1), (WindowDrag::Out, 2)] {
        assert!(window.simulate_window_drag(source, event));
        assert_eq!(is_out(&view, window), windows == 1, "{event:?}");
        assert_eq!(window.windows().len(), windows, "{event:?}");
        assert!(dragging(window));
    }
    assert!(window.simulate_window_drag(source, WindowDrag::Cancelled));
    assert_eq!(window.windows().len(), 1);
    assert!(!dragging(window));
    view.read_with(window, |s, _| assert!(s.heard.is_empty()));
    settle(window);

    pull_out(window);
    assert!(window.simulate_window_drag(source, WindowDrag::Dropped));
    assert_eq!(window.windows().len(), 2);
    assert!(!dragging(window));
    view.read_with(window, |s, _| assert_eq!(s.heard, ["one out"]));
}

#[skaera::test]
fn a_tab_is_dragged_along_its_strip_and_to_another(cx: &mut TestAppContext) {
    let (view, window) = strips(cx, &["one", "two", "three"]);
    let centre = |window: &mut VisualTestContext, name| {
        window.debug_bounds(name).expect("a tab").center()
    };
    let (from, to) = (centre(window, "one"), centre(window, "three"));
    let left = Some(MouseButton::Left);
    window.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    window.simulate_mouse_move(from + point(px(9.), px(0.)), left, Modifiers::default());
    window.run_until_parked();
    // In its strip, it's the tab itself that follows the pointer.
    let part_way = from + point(px(40.), px(0.));
    window.simulate_mouse_move(part_way, left, Modifiers::default());
    settle(window);
    // By where it was held once it was a drag, 9 along from its middle.
    let held = centre(window, "one").x + px(9.);
    assert!((held - part_way.x).abs() < px(0.5), "{held:?} {part_way:?}");
    assert!(window.debug_bounds("dragged-tab").is_none());
    window.simulate_mouse_move(to, left, Modifiers::default());
    window.run_until_parked();
    view.read_with(window, |s, _| assert_eq!(s.tabs[0], ["two", "three", "one"]));
    // It stays there under the pointer.
    window.simulate_mouse_move(to + point(px(2.), px(0.)), left, Modifiers::default());
    window.run_until_parked();
    view.read_with(window, |s, _| assert_eq!(s.tabs[0], ["two", "three", "one"]));
    let end = window.debug_bounds("other").unwrap().right() - px(8.);
    let other = point(end, centre(window, "other").y);
    // Further off first: the other strip is near enough for its own to hold it.
    for to in [other + point(px(0.), px(60.)), other] {
        window.simulate_mouse_move(to, left, Modifiers::default());
        window.run_until_parked();
    }
    assert!(window.debug_bounds("dragged-tab").is_some(), "it's out of its strip");
    assert!(is_out(&view, window));
    window.simulate_mouse_up(other, MouseButton::Left, Modifiers::default());
    assert!(!is_out(&view, window), "at once");
    window.run_until_parked();
    view.read_with(window, |s, _| {
        assert_eq!(s.heard, ["one to second at 1"]);
        assert_eq!(s.active[0], 0, "a drag isn't a click");
    });
}

/// Let go while its strip still holds it, a tab goes back: it isn't dropped on
/// what's under the pointer, nor chosen.
#[skaera::test]
fn a_tab_its_strip_still_holds_isnt_dropped(cx: &mut TestAppContext) {
    let (view, window) = strips(cx, &["one", "two", "three"]);
    assert!(!is_out(&view, window));
    let from = window.debug_bounds("two").expect("a tab").center();
    let other = point(from.x, window.debug_bounds("other").unwrap().center().y);
    let left = Some(MouseButton::Left);
    window.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    for to in [from + point(px(0.), px(9.)), other] {
        window.simulate_mouse_move(to, left, Modifiers::default());
        window.run_until_parked();
    }
    assert!(window.update(|_, cx| cx.is_dragging::<DraggedTab>()));
    assert!(window.debug_bounds("dragged-tab").is_none(), "it's held");
    assert!(!is_out(&view, window));
    window.simulate_mouse_up(other, MouseButton::Left, Modifiers::default());
    window.run_until_parked();
    assert!(!window.update(|_, cx| cx.is_dragging::<DraggedTab>()));
    view.read_with(window, |s, _| {
        assert!(s.heard.is_empty(), "{:?}", s.heard);
        assert_eq!(s.tabs[0], ["one", "two", "three"]);
        assert_eq!(s.active, [0, 0], "a drag isn't a click");
    });
}

#[skaera::test]
fn screen_readers_hear_a_strips_tabs(cx: &mut TestAppContext) {
    let (_, window) = strips(cx, &["one", "two"]);
    let tree = window.a11y_tree();
    let tab = find(&tree, Role::Tab, "one");
    assert_eq!(tab.is_selected(), Some(true));
    assert_eq!(find(&tree, Role::Tab, "two").is_selected(), Some(false));
    find(&tree, Role::Button, "New tab");
    find(&tree, Role::Button, "Close one");
    assert_eq!(all(&tree, Role::TabList).len(), 2);
}

/// A page with its tabs floating over its foot, and a toast.
struct Floats {
    toasts: Entity<crate::toast::Toasts>,
    tabs: bool,
}

impl Render for Floats {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        let bar = ViewSwitcherBar::new("bar").item(ViewSwitcherItem::new("one", "One"));
        let page = div()
            .debug_selector(|| "page".into())
            .size_full()
            .pb(px(floating_room(window)));
        let toasts = self.toasts.clone();
        div()
            .size_full()
            .child(
                ToolbarView::new("floats")
                    .content(page)
                    .when(self.tabs, |view| view.floating_bar(bar.build(&style)))
                    .build(&style),
            )
            .child(
                crate::toast::ToastOverlay::new(&toasts)
                    .live(crate::toast::Toast::new("Saved")),
            )
    }
}

#[skaera::test]
fn a_floating_bar_lies_over_the_page_and_a_toast_comes_up_over_it(cx: &mut TestAppContext) {
    let (view, window) = open(cx, 360., |_, cx| Floats {
        toasts: cx.new(|_| crate::toast::Toasts::new(Duration::from_secs(5))),
        tabs: true,
    });
    let page = window.debug_bounds("page").unwrap();
    let bar = window.debug_bounds("bar").unwrap();
    assert_eq!(bar.left() - page.left(), px(16.));
    assert_eq!(page.right() - bar.right(), px(16.));
    assert_eq!((page.bottom() - bar.bottom(), bar.size.height), (px(28.), px(50.)));
    let toast = window.debug_bounds("toast-live").unwrap();
    assert!(toast.bottom() < bar.top(), "{toast:?} {bar:?}");
    // Gone, the toast is back at the foot.
    view.update(window, |view, cx| {
        view.tabs = false;
        cx.notify();
    });
    window.run_until_parked();
    view.update(window, |_, cx| cx.notify());
    window.run_until_parked();
    let toast = window.debug_bounds("toast-live").unwrap();
    assert_eq!(page.bottom() - toast.bottom(), px(24.));
}

/// A page of one tall thing, in a scrolled area inside another, under tabs or not.
struct Scrolls {
    outer: (ScrollHandle, ScrollBar),
    inner: (ScrollHandle, ScrollBar),
    tabs: bool,
}

impl Render for Scrolls {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        let tall = |height: f32| div().flex_none().h(px(height));
        let inner = ScrolledWindow::new("inner", &self.inner.0, &self.inner.1).child(tall(300.));
        let outer = ScrolledWindow::new("outer", &self.outer.0, &self.outer.1)
            .child(tall(2000.))
            .child(tall(100.).child(inner.build(&style)));
        let bar = ViewSwitcherBar::new("bar").item(ViewSwitcherItem::new("one", "One"));
        ToolbarView::new("scrolls")
            .content(outer.build(&style))
            .when(self.tabs, |view| view.floating_bar(bar.build(&style)))
            .build(&style)
    }
}

#[skaera::test]
fn what_scrolls_under_a_floating_bar_ends_clear_of_it(cx: &mut TestAppContext) {
    crate::motion::freeze_clock(Some(std::time::Instant::now()));
    let (view, window) = open(cx, 360., |_, _| Scrolls {
        outer: Default::default(),
        inner: Default::default(),
        tabs: true,
    });
    let ranges = |window: &mut VisualTestContext| {
        view.update(window, |view, _| {
            let range = |scroll: &ScrollHandle| scroll.max_offset().height;
            (range(&view.outer.0), range(&view.inner.0))
        })
    };
    let (outer, inner) = ranges(window);
    let room = window.update(|window, _| floating_room(window));
    let bar = window.debug_bounds("bar").unwrap();
    let page = window.debug_bounds("outer").unwrap();
    let top = |window: &mut VisualTestContext| {
        let track = window.debug_bounds("outer-scrollbar").unwrap();
        let page = window.debug_bounds("outer").unwrap();
        f32::from(track.top() - page.top())
    };
    let inset = top(window);
    assert!((inset - crate::style::radius::SURFACE + 2.5).abs() <= 0.51);
    assert!(px(room) > page.bottom() - bar.top());
    assert_eq!(outer, px(2100. + room) - page.size.height);
    // Once: what scrolls inside it isn't under the bar's.
    assert_eq!(inner, px(200.));
    // The track leaves the same small inset above the bar as at a window edge.
    let feet = |window: &mut VisualTestContext| {
        view.update(window, |view, _| (px(view.outer.1.foot()), px(view.inner.1.foot())))
    };
    let (outer, inner) = feet(window);
    assert_eq!(outer, px(room - crate::style::space::L));
    assert!(outer >= page.bottom() - bar.top());
    assert!(outer - (page.bottom() - bar.top()) <= px(6.));
    assert_eq!(inner, px(0.));
    // A wheel over the bar scrolls the page under it.
    window.simulate_event(skaera::ScrollWheelEvent {
        position: bar.center(),
        delta: skaera::ScrollDelta::Lines(point(0., -3.)),
        ..Default::default()
    });
    for _ in 0..40 {
        crate::motion::advance(std::time::Duration::from_millis(16));
        window.update(|window, cx| window.run_next_frame(cx));
        window.run_until_parked();
    }
    let down = view.update(window, |view, _| view.outer.0.offset().y);
    assert!(down < px(-20.), "{down:?}");
    view.update(window, |view, cx| {
        view.tabs = false;
        cx.notify();
    });
    window.run_until_parked();
    assert_eq!(ranges(window), (px(2100.) - page.size.height, px(200.)));
    assert_eq!(feet(window).0, px(0.));
    assert_eq!(top(window), inset);
    crate::motion::freeze_clock(None);
}

/// A two-tab file browser and a calendar with an independent Today button.
struct FloatingTabs(bool);

impl Render for FloatingTabs {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>();
        let item = |name: &'static str, icon: &'static str| ViewSwitcherItem::new(name, name).icon(icon);
        let tabs = ViewSwitcherBar::new("bottom");
        let tabs = if self.0 {
            tabs.item(item("Month", "view-month"))
                .item(item("Days", "view-week"))
                .item(item("Agenda", "view-agenda"))
                .action(item("Today", "today"), |_, _| {})
        } else {
            tabs.item(item("Recent", "clock")).item(item("Browse", "folder"))
        };
        let bar = tabs.build_with(style, |i, tab| tab.debug_selector(move || format!("target-{i}")));
        ToolbarView::new("page").content(div().size_full()).floating_bar(bar).build(style)
    }
}

#[skaera::test]
fn floating_tabs_share_one_blur_and_keep_the_action_separate(cx: &mut TestAppContext) {
    for calendar in [false, true] {
        let (_, window) = open(cx, 360., |_, _| FloatingTabs(calendar));
        for (light, contrast) in [(true, false), (false, false), (false, true), (true, true)] {
            window.update(|window, cx| {
                let style = Style::for_scheme("Inter".into(), light, crate::style::DEFAULT_ACCENT);
                cx.set_global(style.with_high_contrast(contrast));
                window.refresh();
            });
            window.run_until_parked();
            let first = window.debug_bounds("target-0").unwrap();
            assert_eq!(first.size.height, px(44.));
            if calendar {
                let today = window.debug_bounds("target-3").unwrap();
                assert!(today.right() < first.left());
                assert!(window.debug_bounds("target-2").unwrap().right() <= px(360.));
            }
            window.update(|window, _| {
                let scene = window.rendered_scene();
                assert!(!scene.batches().any(|batch| matches!(batch,
                    skaera::platform::PrimitiveBatch::Shadows(_))));
                // No full-width scrim underneath either pill.
                assert!(!scene.fills().any(|(bounds, _)| {
                    bounds.size.width.0 >= 360. * window.scale_factor()
                        && bounds.size.height.0 <= 140. * window.scale_factor()
                }));
                let glass: Vec<_> = scene.batches().filter_map(|batch| match batch {
                    skaera::platform::PrimitiveBatch::Backdrops(items) => Some(items),
                    _ => None,
                }).flatten().collect();
                assert_eq!(glass.len(), if contrast { 0 } else { 1 });
                for blur in glass {
                    assert_eq!(blur.blur_radius.0, 16. * window.scale_factor());
                    assert_eq!(blur.saturation, 0.7);
                }
                if !contrast {
                    let first = first.scale(window.scale_factor());
                    assert!(scene.fills().any(|(bounds, fill)| {
                        bounds.contains(&first.center()) && fill == skaera::white().opacity(if light { 0.48 } else { 0.15 })
                    }));
                }
            });
        }
    }
}

struct GlassControls;

impl Render for GlassControls {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>();
        let panel = crate::menu::on_surface(div().size(px(48.)), style, true);
        let button = crate::Button::new("play").label("Play").glass().build(style);
        let circle = crate::Button::new("back").floating().icon("chevron-left").build(style);
        let pill = ButtonPill::new("tools").button(div().size(px(32.))).build(style);
        ToolbarView::new("glass")
            .top_bar(div().h(px(56.)).w_full())
            .frosted(true)
            .content(div().flex().gap(px(8.)).pt(px(80.)).child(panel).child(button).child(circle).child(pill))
            .build(style)
    }
}

#[skaera::test]
fn buttons_panels_and_toolbars_use_the_same_frost_as_tabs(cx: &mut TestAppContext) {
    let (_, window) = open(cx, 390., |_, _| GlassControls);
    for contrast in [false, true] {
        window.update(|window, cx| {
            cx.set_global(cx.global::<Style>().with_high_contrast(contrast));
            window.refresh();
        });
        window.run_until_parked();
        window.update(|window, _| {
            let mut count = 0;
            for batch in window.rendered_scene().batches() {
                if let skaera::platform::PrimitiveBatch::Backdrops(items) = batch {
                    for blur in items {
                        assert_eq!(blur.blur_radius.0, 16. * window.scale_factor());
                        assert_eq!(blur.saturation, 0.7);
                        count += 1;
                    }
                }
            }
            assert_eq!(count, if contrast { 0 } else { 3 });
        });
    }
}

#[skaera::test]
fn floating_tab_hover_is_translucent_and_the_separate_action_is_solid(cx: &mut TestAppContext) {
    for calendar in [false, true] {
        let (_, window) = open(cx, 360., |_, _| FloatingTabs(calendar));
        for light in [false, true] {
            let style = Style::for_scheme("Inter".into(), light, crate::style::DEFAULT_ACCENT);
            let tabs = floating::floating_palette(&style);
            window.update(|window, cx| {
                cx.set_global(style);
                window.refresh();
            });
            window.run_until_parked();
            let check = |window: &mut VisualTestContext, id, expected: skaera::Hsla| {
                let target = window.debug_bounds(id).unwrap();
                window.simulate_mouse_move(target.center(), None, Modifiers::default());
                window.run_until_parked();
                window.update(|window, _| {
                    let target = target.scale(window.scale_factor());
                    let scene = window.rendered_scene();
                    let fill = scene.fills().find(|(bounds, colour)| {
                        // The fill snaps its two edges to device pixels.
                        bounds.contains(&target.center())
                            && (bounds.size.width.0 - target.size.width.0).abs() <= 1.
                            && colour.a > 0.
                    }).unwrap_or_else(|| panic!("{id}: {target:?} in {:?}", scene.fills().collect::<Vec<_>>())).1;
                    assert_eq!(fill.a < 1., id == "target-1");
                    assert!((fill.a - expected.a).abs() < 0.001);
                });
            };
            check(window, "target-1", tabs.hover);
            if calendar {
                check(window, "target-3", tabs.menu_over_dialog);
            }
        }
    }
}
