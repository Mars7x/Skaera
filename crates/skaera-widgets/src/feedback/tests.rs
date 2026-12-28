//! The feedback and identity widgets' tests: layout, callbacks, keys, what
//! screen readers hear, motion, and a phone's width.

use super::*;
use crate::a11y_tests::{all, find, focused};
use crate::style::Style;
use crate::{Button, ButtonSize, PreferencesGroup};
use skaera::prelude::*;
use skaera::{
    Bounds, Pixels, ScaledPixels,
    Context, Modifiers, Render, Role, TestAppContext, VisualTestContext, Window, div, point, px,
    size,
};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

fn style(cx: &mut TestAppContext, animations: bool) {
    cx.update(|cx| {
        cx.set_global(Style::for_scheme(
            "Inter".into(),
            false,
            crate::style::DEFAULT_ACCENT,
        ));
        cx.set_animations_enabled(animations);
    });
}

/// A window `width` points wide holding `view`.
fn open<V: Render + 'static>(
    cx: &mut TestAppContext,
    width: f32,
    view: impl FnOnce(&mut Window, &mut Context<V>) -> V,
) -> (skaera::Entity<V>, &mut VisualTestContext) {
    style(cx, false);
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

/// A counter a callback adds to.
#[derive(Clone, Default)]
struct Count(Rc<Cell<usize>>);

impl Count {
    fn add(&self) {
        self.0.set(self.0.get() + 1);
    }

    fn get(&self) -> usize {
        self.0.get()
    }
}

// StatusPage.

struct Empty {
    retried: Count,
    compact: bool,
}

impl Render for Empty {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        let retried = self.retried.clone();
        div().size_full().child(
            StatusPage::new("store-error", "Can't reach the store")
                .icon("dialog-warning")
                .description("Check your connection. Installed games still start.")
                .compact(self.compact)
                .child(
                    Button::new("try-again")
                        .primary()
                        .label("Try Again")
                        .on_click(move |_, _, _| retried.add())
                        .build(&style)
                        .debug_selector(|| "try-again".into()),
                )
                .build(&style),
        )
    }
}

#[skaera::test]
fn a_status_page_is_centred_and_named_by_its_title(cx: &mut TestAppContext) {
    let retried = Count::default();
    let (_, window) = open(cx, 800., |_, _| Empty {
        retried: retried.clone(),
        compact: false,
    });
    let nodes = window.a11y_tree();
    let page = find(&nodes, Role::Group, "Can't reach the store");
    assert_eq!(
        page.description(),
        Some("Check your connection. Installed games still start.")
    );
    let heading = find(&nodes, Role::Heading, "Can't reach the store");
    assert_eq!(heading.level(), Some(1));

    // It fills the window, its content centred both ways.
    let whole = window.debug_bounds("store-error").unwrap();
    assert_eq!(whole.size.width, px(800.));
    let button = window.debug_bounds("try-again").unwrap();
    assert!(
        (f32::from(button.center().x) - 400.).abs() < 1.,
        "{button:?}"
    );
    assert!(button.center().y > px(350.) && button.center().y < px(500.));

    // Its button is the app's: a click, or Enter from the keyboard.
    click(window, "try-again");
    assert_eq!(retried.get(), 1);
    focus_on(window, Role::Button, "Try Again");
    window.simulate_keystrokes("enter");
    assert_eq!(retried.get(), 2);
}

#[skaera::test]
fn a_compact_status_page_is_only_as_tall_as_it_needs(cx: &mut TestAppContext) {
    let (_, window) = open(cx, 360., |_, _| Empty {
        retried: Count::default(),
        compact: true,
    });
    let page = window.debug_bounds("store-error").unwrap();
    assert!(page.size.height < px(300.), "{page:?}");
    // At a phone's width it keeps inside the window.
    assert!(page.size.width <= px(360.));
}

// Banner.

struct News {
    revealed: bool,
    kind: BannerKind,
    narrow: bool,
    retried: Count,
    dismissed: Count,
}

impl News {
    fn new(retried: &Count, dismissed: &Count) -> Self {
        News {
            revealed: true,
            kind: BannerKind::Info,
            narrow: false,
            retried: retried.clone(),
            dismissed: dismissed.clone(),
        }
    }
}

impl Render for News {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (retried, dismissed) = (self.retried.clone(), self.dismissed.clone());
        let view = cx.entity().downgrade();
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(div().h(px(48.)).w_full().flex_none())
            .child(
                Banner::new(
                    "offline",
                    "Steam is offline. Games still start; friends and achievements sync later.",
                )
                .kind(self.kind)
                .revealed(self.revealed)
                .narrow(self.narrow)
                .button("Retry", move |_, _, _| retried.add())
                .on_dismiss(move |_, _, cx| {
                    dismissed.add();
                    view.update(cx, |news, cx| {
                        news.revealed = false;
                        cx.notify();
                    })
                    .ok();
                }),
            )
            .child(
                div()
                    .id("below")
                    .debug_selector(|| "below".into())
                    .h(px(40.))
                    .w_full()
                    .flex_none(),
            )
    }
}

#[skaera::test]
fn a_banner_is_a_status_with_a_button_and_dismiss(cx: &mut TestAppContext) {
    let (retried, dismissed) = (Count::default(), Count::default());
    let (view, window) = open(cx, 800., |_, _| News::new(&retried, &dismissed));
    let nodes = window.a11y_tree();
    let banner = find(
        &nodes,
        Role::Status,
        "Steam is offline. Games still start; friends and achievements sync later.",
    );
    assert_eq!(banner.live(), Some(skaera::Live::Polite));
    find(&nodes, Role::Button, "Retry");
    find(&nodes, Role::Button, "Dismiss");

    // A floating pill, inset from the page's edges, under the header.
    let pill = window.debug_bounds("offline").unwrap();
    assert_eq!(pill.origin.y, px(48.));
    let retry = window.debug_bounds("offline-button").unwrap();
    assert!(retry.right() < px(800. - banner::INSET));

    click(window, "offline-button");
    assert_eq!(retried.get(), 1);
    // Dismiss from the keyboard: it closes, and what's below moves up.
    let below = window.debug_bounds("below").unwrap().origin.y;
    focus_on(window, Role::Button, "Dismiss");
    window.simulate_keystrokes("enter");
    assert_eq!(dismissed.get(), 1);
    assert!(!view.read_with(window, |news, _| news.revealed));
    let nodes = window.a11y_tree();
    assert!(all(&nodes, Role::Status).is_empty());
    assert!(window.debug_bounds("below").unwrap().origin.y < below);

    // An error is an alert, said at once.
    view.update(window, |news, cx| {
        news.revealed = true;
        news.kind = BannerKind::Error;
        cx.notify();
    });
    let nodes = window.a11y_tree();
    let alert = all(&nodes, Role::Alert);
    assert_eq!(alert.len(), 1);
    assert_eq!(alert[0].live(), Some(skaera::Live::Assertive));
}

#[skaera::test]
fn at_a_phones_width_a_banners_buttons_go_under_its_words(cx: &mut TestAppContext) {
    let (retried, dismissed) = (Count::default(), Count::default());
    let (view, window) = open(cx, 360., |_, _| {
        let mut news = News::new(&retried, &dismissed);
        news.narrow = true;
        news
    });
    let pill = window.debug_bounds("offline").unwrap();
    let retry = window.debug_bounds("offline-button").unwrap();
    // The words take the first lines; the buttons a line of their own.
    assert!(
        retry.origin.y > pill.origin.y + px(40.),
        "{retry:?} {pill:?}"
    );
    assert!(pill.right() <= px(360.));
    // Wide, they sit beside the words.
    view.update(window, |news, cx| {
        news.narrow = false;
        cx.notify();
    });
    window.simulate_resize(size(px(800.), px(700.)));
    window.run_until_parked();
    let pill = window.debug_bounds("offline").unwrap();
    let retry = window.debug_bounds("offline-button").unwrap();
    assert!(
        retry.origin.y < pill.origin.y + px(30.),
        "{retry:?} {pill:?}"
    );
}

#[skaera::test]
fn a_banner_grows_in_with_motion_and_at_once_without(cx: &mut TestAppContext) {
    let (retried, dismissed) = (Count::default(), Count::default());
    let (view, window) = open(cx, 800., |_, _| {
        let mut news = News::new(&retried, &dismissed);
        news.revealed = false;
        news
    });
    let start = std::time::Instant::now();
    crate::motion::freeze_clock(Some(start));
    window.update(|_, cx| cx.set_animations_enabled(true));
    let below = window.debug_bounds("below").unwrap().origin.y;
    assert_eq!(below, px(48.));
    view.update(window, |news, cx| {
        news.revealed = true;
        cx.notify();
    });
    window.run_until_parked();
    // Part way in, it has part of its height.
    crate::motion::advance(Duration::from_secs_f32(crate::motion::ENTER / 2.));
    window.update(|window, _| window.refresh());
    window.run_until_parked();
    let midway = window.debug_bounds("below").unwrap().origin.y;
    assert!(midway > below, "{midway:?}");
    crate::motion::advance(Duration::from_secs(1));
    window.update(|window, _| window.refresh());
    window.run_until_parked();
    let open_at = window.debug_bounds("below").unwrap().origin.y;
    assert!(open_at > midway, "{open_at:?} {midway:?}");
    crate::motion::freeze_clock(None);

    // With animations off it closes at once.
    window.update(|_, cx| cx.set_animations_enabled(false));
    view.update(window, |news, cx| {
        news.revealed = false;
        cx.notify();
    });
    window.run_until_parked();
    assert_eq!(window.debug_bounds("below").unwrap().origin.y, px(48.));
}

// Tooltip.

struct Toolbar {
    searched: Count,
}

impl Render for Toolbar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        let searched = self.searched.clone();
        div()
            .size_full()
            .p(px(200.))
            .flex()
            .gap(px(8.))
            .child(
                Button::new("search")
                    .flat()
                    .size(ButtonSize::Icon)
                    .icon("view-more")
                    .label("Search")
                    .shortcut("ctrl-f")
                    .on_click(move |_, _, _| searched.add())
                    .build(&style)
                    .debug_selector(|| "search".into()),
            )
            .child(
                Button::new("hidden")
                    .flat()
                    .size(ButtonSize::Icon)
                    .icon("view-more")
                    .label("Show Hidden Files")
                    .build(&style)
                    .debug_selector(|| "hidden".into()),
            )
    }
}

/// The tooltips showing, by what they say.
fn tooltips(window: &mut VisualTestContext) -> Vec<String> {
    window
        .a11y_tree()
        .into_iter()
        .filter(|node| node.role() == Role::Tooltip && !node.is_hidden())
        .map(|node| node.label().unwrap_or_default().to_owned())
        .collect()
}

fn hover(window: &mut VisualTestContext, selector: &'static str) {
    let at = window.debug_bounds(selector).unwrap().center();
    window.simulate_mouse_move(at, None, Modifiers::default());
    window.run_until_parked();
}

fn wait(window: &mut VisualTestContext, time: Duration) {
    window.executor().advance_clock(time);
    window.run_until_parked();
}

#[skaera::test]
fn a_tooltip_shows_after_a_rest_and_describes_its_button(cx: &mut TestAppContext) {
    let (_, window) = open(cx, 600., |_, _| Toolbar {
        searched: Count::default(),
    });
    assert!(tooltips(window).is_empty());
    hover(window, "search");
    // Not at once: after the pointer rests for the delay.
    wait(window, tooltip::DELAY / 2);
    assert!(tooltips(window).is_empty());
    wait(window, tooltip::DELAY);
    assert_eq!(tooltips(window), ["Search, Ctrl+F"]);

    // The button is described by it while it shows.
    let nodes = window.a11y_tree_with_ids();
    let (tip_id, _) = nodes
        .iter()
        .find(|(_, node)| node.role() == Role::Tooltip)
        .unwrap();
    let (_, button) = nodes
        .iter()
        .find(|(_, node)| node.role() == Role::Button && node.label() == Some("Search"))
        .unwrap();
    assert_eq!(button.described_by(), [*tip_id]);

    // Just below the button, centred on it, never over the pointer.
    let button = window.debug_bounds("search").unwrap();
    let tip = window.debug_bounds("tooltip").unwrap();
    assert_eq!(tip.origin.y, button.bottom() + px(tooltip::GAP));
    assert!(
        (f32::from(tip.center().x) - f32::from(button.center().x)).abs() < 1.,
        "{tip:?} {button:?}"
    );
    assert!(!tip.contains(&button.center()));

    // Moving straight on to the next button, its tooltip shows at once.
    hover(window, "hidden");
    assert_eq!(tooltips(window), ["Show Hidden Files"]);
    // Off them both, it goes; and the button is described by nothing.
    window.simulate_mouse_move(point(px(500.), px(600.)), None, Modifiers::default());
    window.run_until_parked();
    assert!(tooltips(window).is_empty());
    let nodes = window.a11y_tree();
    let button = find(&nodes, Role::Button, "Search");
    assert!(button.described_by().is_empty());
}

#[skaera::test]
fn coming_back_to_a_button_its_tooltip_waits_again(cx: &mut TestAppContext) {
    let (_, window) = open(cx, 600., |_, _| Toolbar {
        searched: Count::default(),
    });
    let away = |window: &mut VisualTestContext| {
        window.simulate_mouse_move(point(px(500.), px(600.)), None, Modifiers::default());
        window.run_until_parked();
    };
    hover(window, "search");
    wait(window, tooltip::DELAY * 2);
    assert_eq!(tooltips(window).len(), 1);
    // Off it and straight back.
    away(window);
    hover(window, "search");
    assert!(tooltips(window).is_empty(), "at once");
    wait(window, tooltip::DELAY / 2);
    assert!(tooltips(window).is_empty());
    wait(window, tooltip::DELAY);
    assert_eq!(tooltips(window), ["Search, Ctrl+F"]);
    // Another button, but not straight on to it.
    away(window);
    wait(window, tooltip::BROWSE * 2);
    hover(window, "hidden");
    assert!(tooltips(window).is_empty());
}

#[skaera::test]
fn a_tooltip_fades_out_where_it_was_shown(cx: &mut TestAppContext) {
    let (_, window) = open(cx, 600., |_, _| Toolbar {
        searched: Count::default(),
    });
    window.update(|_, cx| cx.set_animations_enabled(true));
    hover(window, "search");
    wait(window, tooltip::DELAY * 2);
    crate::motion::advance(Duration::from_secs(1));
    window.update(|window, _| window.refresh());
    window.run_until_parked();
    let shown = window.debug_bounds("tooltip").unwrap();
    // Held mid-fade, the pointer leaves the button downwards, onto the
    // tooltip: it fades out where it was, not above the button.
    crate::motion::freeze_clock(Some(crate::motion::now()));
    window.simulate_mouse_move(shown.center(), None, Modifiers::default());
    window.run_until_parked();
    assert!(tooltips(window).is_empty(), "it's going");
    assert_eq!(window.debug_bounds("tooltip"), Some(shown));
    crate::motion::freeze_clock(None);
}

#[skaera::test]
fn a_press_or_escape_hides_a_tooltip_and_keyboard_focus_brings_none(cx: &mut TestAppContext) {
    let searched = Count::default();
    let (_, window) = open(cx, 600., |_, _| Toolbar {
        searched: searched.clone(),
    });
    hover(window, "search");
    wait(window, tooltip::DELAY * 2);
    assert_eq!(tooltips(window).len(), 1);
    // A press hides it, and the press still does what it does.
    let at = window.debug_bounds("search").unwrap().center();
    window.simulate_click(at, Modifiers::default());
    window.run_until_parked();
    assert_eq!(searched.get(), 1);
    assert!(tooltips(window).is_empty());
    // It stays hidden while the pointer rests there.
    wait(window, tooltip::DELAY * 2);
    assert!(tooltips(window).is_empty());

    // Away from it, the keyboard's focus brings none, however long it's there.
    window.simulate_mouse_move(point(px(500.), px(600.)), None, Modifiers::default());
    window.update(|window, _| window.blur());
    wait(window, tooltip::BROWSE * 2);
    window.simulate_keystrokes("tab");
    focus_on(window, Role::Button, "Show Hidden Files");
    window.update(|window, _| window.refresh());
    wait(window, tooltip::DELAY * 2);
    assert!(tooltips(window).is_empty());
    // The pointer still does, on the button with the focus.
    hover(window, "hidden");
    wait(window, tooltip::DELAY * 2);
    assert_eq!(tooltips(window), ["Show Hidden Files"]);
    // Escape hides it; the focus stays on the button.
    window.simulate_keystrokes("escape");
    assert!(tooltips(window).is_empty());
    assert_eq!(
        focused(window),
        Some((Role::Button, "Show Hidden Files".to_owned()))
    );
}

/// A button whose menu the test opens and closes.
struct Opener(bool);

impl Render for Opener {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        div().size_full().p(px(40.)).child(
            crate::Button::new("menu")
                .size(crate::ButtonSize::Icon)
                .icon("menu")
                .label("Menu")
                .popup(skaera::HasPopup::Menu, self.0)
                .build(&style)
                .debug_selector(|| "menu".into()),
        )
    }
}

/// While its menu is open a button's tooltip stays away, however often the
/// pointer comes back to it; afterwards it shows as ever.
#[skaera::test]
fn a_tooltip_stays_away_while_its_buttons_menu_is_open(cx: &mut TestAppContext) {
    let (view, window) = open(cx, 600., |_, _| Opener(false));
    let set = |window: &mut VisualTestContext, open| {
        view.update(window, |view, cx| {
            view.0 = open;
            cx.notify();
        });
        window.run_until_parked();
    };
    let leave = |window: &mut VisualTestContext| {
        window.simulate_mouse_move(point(px(500.), px(500.)), None, Modifiers::default());
        wait(window, tooltip::BROWSE * 2);
    };
    hover(window, "menu");
    wait(window, tooltip::DELAY * 2);
    assert_eq!(tooltips(window), ["Menu"]);
    set(window, true);
    assert!(tooltips(window).is_empty());
    for _ in 0..2 {
        leave(window);
        hover(window, "menu");
        wait(window, tooltip::DELAY * 2);
        assert!(tooltips(window).is_empty());
    }
    // Closed under the pointer, it waits for the pointer to leave.
    set(window, false);
    wait(window, tooltip::DELAY * 2);
    assert!(tooltips(window).is_empty());
    leave(window);
    hover(window, "menu");
    wait(window, tooltip::DELAY * 2);
    assert_eq!(tooltips(window), ["Menu"]);
    // Closed with the pointer elsewhere, the next hover shows it.
    set(window, true);
    leave(window);
    set(window, false);
    hover(window, "menu");
    wait(window, tooltip::DELAY * 2);
    assert_eq!(tooltips(window), ["Menu"]);
}

// Avatar.

struct People;

impl Render for People {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        div()
            .flex()
            .gap(px(16.))
            .child(
                Avatar::new("juno", "juno", 44.)
                    .presence(Presence::InGame)
                    .build(&style)
                    .debug_selector(|| "juno".into()),
            )
            .child(
                Avatar::new("harbour", "Harbour Light", 64.)
                    .presence(Presence::Online)
                    .build(&style),
            )
            .child(
                Avatar::new("rook", "rook", 28.)
                    .presence(Presence::Offline)
                    .build(&style),
            )
            .child(Avatar::new("kit", "Kit", 24.).decorative().build(&style))
    }
}

#[skaera::test]
fn an_avatar_says_who_and_how_they_are_in_words(cx: &mut TestAppContext) {
    let (_, window) = open(cx, 600., |_, _| People);
    let nodes = window.a11y_tree();
    find(&nodes, Role::Image, "juno, in game");
    find(&nodes, Role::Image, "Harbour Light, online");
    find(&nodes, Role::Image, "rook, offline");
    // A decorative one isn't heard; none take the keyboard.
    let images = all(&nodes, Role::Image);
    assert_eq!(images.len(), 3);
    assert!(
        images
            .iter()
            .all(|node| !node.supports_action(skaera::AccessibleAction::Focus))
    );
    let juno = window.debug_bounds("juno").unwrap();
    assert_eq!(juno.size, size(px(44.), px(44.)));
}

#[test]
fn initials_and_their_colour_come_from_the_name() {
    assert_eq!(avatar::initials("Harbour Light").as_ref(), "HL");
    assert_eq!(avatar::initials("juno").as_ref(), "J");
    assert_eq!(avatar::initials("  mara_vale ").as_ref(), "MV");
    assert_eq!(avatar::initials("").as_ref(), "");
    // The same name, the same colour; one of the muted accents.
    assert_eq!(avatar::colour_for("juno"), avatar::colour_for("juno"));
    let accents: Vec<skaera::Hsla> = crate::style::ACCENTS
        .iter()
        .map(|family| skaera::rgb(family.dark).into())
        .collect();
    for name in ["juno", "Harbour Light", "rook", "Kit", "x"] {
        assert!(accents.contains(&avatar::colour_for(name)));
    }
    // Spread over more than one.
    let colours: std::collections::HashSet<_> = ["a", "b", "c", "d", "e", "f"]
        .iter()
        .map(|name| format!("{:?}", avatar::colour_for(name)))
        .collect();
    assert!(colours.len() > 1);
}

// Badges and tags.

struct Marks;

impl Render for Marks {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        div()
            .flex()
            .gap(px(8.))
            .child(Badge::new(3).id("waiting").label("3 waiting").build(&style))
            .child(Badge::new(250).id("lots").build(&style))
            .child(Badge::new(7).build(&style))
            .child(Tag::sale("-40%").id("sale").build(&style))
            .child(Tag::file_type("pdf").id("type").build(&style))
            .child(
                Tag::new("Installed")
                    .tone(TagTone::Success)
                    .icon("object-select")
                    .build(&style),
            )
            .child(Tag::new("Open").indicator(style.success).build(&style))
    }
}

#[skaera::test]
fn badges_and_tags_are_heard_only_with_an_id(cx: &mut TestAppContext) {
    let (_, window) = open(cx, 600., |_, _| Marks);
    let nodes = window.a11y_tree();
    let labels = all(&nodes, Role::Label);
    assert_eq!(labels.len(), 4, "{labels:?}");
    // The dot before a tag's words is as tall as any, in the middle of it.
    let dot = window.debug_bounds("Open-indicator").unwrap();
    assert_eq!(dot.size.height, px(super::status_indicator::DOT));
    find(&nodes, Role::Label, "3 waiting");
    find(&nodes, Role::Label, "99+");
    find(&nodes, Role::Label, "40% off");
    find(&nodes, Role::Label, "PDF");
}

#[test]
fn tags_sort_by_what_they_say() {
    assert_eq!(Badge::text(5).as_ref(), "5");
    assert_eq!(Badge::text(100).as_ref(), "99+");
    assert_eq!(TagTone::for_extension("PDF"), TagTone::Error);
    assert_eq!(TagTone::for_extension("jpg"), TagTone::Accent);
    assert_eq!(TagTone::for_extension("zip"), TagTone::Warning);
    assert_eq!(TagTone::for_extension("txt"), TagTone::Neutral);
    let style = Style::for_scheme("Inter".into(), true, crate::style::DEFAULT_ACCENT);
    // Each tone's words differ from its fill.
    for tone in [
        TagTone::Neutral,
        TagTone::Accent,
        TagTone::Success,
        TagTone::Warning,
        TagTone::Error,
    ] {
        let (fill, ink) = tone.colours(&style);
        assert_ne!(fill, ink);
    }
}

#[test]
fn a_tag_over_a_moving_picture_keeps_its_place_and_a_whole_width() {
    use skaera::Bounds;
    // Mid-press, at a fractional place, with words of a fractional width.
    let at = |x: f32| Bounds::new(point(px(x), px(110.3)), size(px(47.6), px(22.)));
    let mut widths = Vec::new();
    for x in [16.0, 16.2, 16.45, 16.7, 16.95] {
        let moving = badge::picture_bounds(at(x), 1.);
        // It moves exactly as the press moves it.
        assert_eq!(f32::from(moving.origin.x), x + 1.);
        widths.push(f32::from(moving.size.width));
    }
    // Its width never flickers between pixels.
    assert!(
        widths.iter().all(|w| *w == widths[0] && w.fract() == 0.),
        "{widths:?}"
    );
}

#[test]
fn a_tag_over_a_picture_reads_on_the_lightest_one() {
    fn linear(c: f32) -> f32 {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }
    fn luminance(c: skaera::Rgba) -> f32 {
        0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b)
    }
    // Over white, the brightest picture there is, in the brightest colours.
    for colour in [0xffffff, 0xffff00, 0x00ffff, 0x00ff00, 0xff8800] {
        let fill = skaera::Rgba::from(badge::picture_fill(skaera::rgb(colour)));
        let over_white = skaera::Rgba {
            r: fill.r * fill.a + 1. - fill.a,
            g: fill.g * fill.a + 1. - fill.a,
            b: fill.b * fill.a + 1. - fill.a,
            a: 1.,
        };
        let text = luminance(skaera::rgb(badge::PICTURE_TEXT));
        assert!(
            (text + 0.05) / (luminance(over_white) + 0.05) >= 4.5,
            "{colour:06x}"
        );
    }
}

// ProgressRow.

struct Downloads {
    narrow: bool,
    paused: Count,
    opened: Count,
}

impl Render for Downloads {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        let (paused, opened) = (self.paused.clone(), self.opened.clone());
        let narrow = self.narrow;
        div().w_full().child(
            PreferencesGroup::new()
                .heading("Downloads")
                .row(
                    ProgressRow::new("starfall", "Starfall Drift")
                        .detail("4.2 GB of 11.8 GB, 28 MB/s, about 5 minutes left")
                        .state(ProgressState::Running(0.36))
                        .narrow(narrow)
                        .icon_action("pause-starfall", "view-more", "Pause", move |_, _, _| {
                            paused.add()
                        })
                        .on_activate(move |_, _, _| opened.add())
                        .build(&style, cx),
                )
                .row(
                    ProgressRow::new("orchard", "Hollow Orchard")
                        .detail("Paused at 1.9 GB of 3.4 GB")
                        .state(ProgressState::Paused(0.56))
                        .build(&style, cx),
                )
                .row(
                    ProgressRow::new("tidebreaker", "Tidebreaker")
                        .detail("Verifying files")
                        .state(ProgressState::Indeterminate)
                        .build(&style, cx),
                )
                .row(
                    ProgressRow::new("ironvale", "Ironvale")
                        .detail("Stopped: the games drive is full")
                        .state(ProgressState::Failed(0.72))
                        .build(&style, cx),
                )
                .row(
                    ProgressRow::new("lanterns", "Lanterns of Vell")
                        .detail("Installed, 22.6 GB")
                        .state(ProgressState::Done)
                        .build(&style, cx),
                )
                .build(&style),
        )
    }
}

#[skaera::test]
fn progress_rows_say_how_far_and_how_it_stands(cx: &mut TestAppContext) {
    let (paused, opened) = (Count::default(), Count::default());
    let (_, window) = open(cx, 800., |_, _| Downloads {
        narrow: false,
        paused: paused.clone(),
        opened: opened.clone(),
    });
    let nodes = window.a11y_tree();
    let row = find(&nodes, Role::Button, "Starfall Drift");
    assert_eq!(
        row.description(),
        Some("4.2 GB of 11.8 GB, 28 MB/s, about 5 minutes left")
    );
    let running = find(&nodes, Role::ProgressIndicator, "Starfall Drift");
    assert_eq!(running.numeric_value(), Some(36.));
    let paused_bar = find(&nodes, Role::ProgressIndicator, "Hollow Orchard");
    assert_eq!(paused_bar.numeric_value(), Some(56.));
    assert_eq!(paused_bar.description(), Some("Paused"));
    let sweeping = find(&nodes, Role::ProgressIndicator, "Tidebreaker");
    assert!(sweeping.is_busy());
    assert_eq!(sweeping.numeric_value(), None);
    let failed = find(&nodes, Role::ProgressIndicator, "Ironvale");
    assert_eq!(failed.description(), Some("Failed"));
    // Done, there's no bar, only the row.
    find(&nodes, Role::ListItem, "Lanterns of Vell");
    assert_eq!(all(&nodes, Role::ProgressIndicator).len(), 4);

    // Its icon action, by the pointer or the keyboard; the row itself too.
    click(window, "pause-starfall");
    assert_eq!(paused.get(), 1);
    focus_on(window, Role::Button, "Pause");
    window.simulate_keystrokes("space");
    assert_eq!(paused.get(), 2);
    let before = opened.get();
    focus_on(window, Role::Button, "Starfall Drift");
    window.simulate_keystrokes("enter");
    assert_eq!(opened.get(), before + 1);
}

#[skaera::test]
fn at_a_phones_width_a_rows_detail_goes_under_its_title(cx: &mut TestAppContext) {
    let (view, window) = open(cx, 800., |_, _| Downloads {
        narrow: false,
        paused: Count::default(),
        opened: Count::default(),
    });
    let wide = window.debug_bounds("starfall").unwrap().size.height;
    view.update(window, |downloads, cx| {
        downloads.narrow = true;
        cx.notify();
    });
    window.simulate_resize(size(px(360.), px(700.)));
    window.run_until_parked();
    let narrow = window.debug_bounds("starfall").unwrap();
    assert!(narrow.size.height > wide, "{narrow:?} {wide:?}");
    assert!(narrow.right() <= px(360.));
    let pause = window.debug_bounds("pause-starfall").unwrap();
    assert!(pause.right() <= px(360.));
}

#[skaera::test]
fn an_icon_action_has_its_label_as_a_tooltip(cx: &mut TestAppContext) {
    let (_, window) = open(cx, 800., |_, _| Downloads {
        narrow: false,
        paused: Count::default(),
        opened: Count::default(),
    });
    hover(window, "pause-starfall");
    wait(window, tooltip::DELAY * 2);
    assert_eq!(tooltips(window), ["Pause"]);
}

#[skaera::test]
fn a_tooltip_goes_on_a_press_elsewhere_a_scroll_or_the_pointer_leaving(cx: &mut TestAppContext) {
    use skaera::{MouseExitEvent, ScrollDelta, ScrollWheelEvent};
    let (_, window) = open(cx, 600., |_, _| Toolbar {
        searched: Count::default(),
    });
    let shown = |window: &mut VisualTestContext| {
        hover(window, "search");
        wait(window, tooltip::DELAY * 2);
        assert_eq!(tooltips(window).len(), 1);
    };
    // A press somewhere else.
    shown(window);
    window.simulate_click(point(px(20.), px(20.)), Modifiers::default());
    window.run_until_parked();
    assert!(tooltips(window).is_empty(), "a press elsewhere");
    // A scroll, the pointer still on the button.
    window.simulate_mouse_move(point(px(500.), px(600.)), None, Modifiers::default());
    wait(window, tooltip::BROWSE * 2);
    shown(window);
    let at = window.debug_bounds("search").unwrap().center();
    window.simulate_event(ScrollWheelEvent {
        position: at,
        delta: ScrollDelta::Pixels(point(px(0.), px(-20.))),
        ..Default::default()
    });
    window.run_until_parked();
    assert!(tooltips(window).is_empty(), "a scroll");
    // The pointer leaving the window.
    window.simulate_mouse_move(point(px(500.), px(600.)), None, Modifiers::default());
    wait(window, tooltip::BROWSE * 2);
    shown(window);
    window.simulate_event(MouseExitEvent {
        position: at,
        ..Default::default()
    });
    window.run_until_parked();
    assert!(tooltips(window).is_empty(), "the pointer leaving the window");
}

// Every icon-only button's tooltip.

struct Icons;

impl Render for Icons {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        div()
            .size_full()
            .p(px(200.))
            .flex()
            .gap(px(8.))
            .child(
                crate::MenuButton::new("menu")
                    .icon("open-menu")
                    .label("Menu")
                    .menu(crate::Menu::new()),
            )
            .child(
                Button::new("sidebar")
                    .size(ButtonSize::Icon)
                    .icon("view-more")
                    .label("Sidebar")
                    .tooltip("Hide sidebar")
                    .shortcut("ctrl-b")
                    .build(&style)
                    .debug_selector(|| "sidebar".into()),
            )
            .child(
                Button::new("save")
                    .label("Save")
                    .tooltip("Save")
                    .shortcut("ctrl-s")
                    .build(&style)
                    .debug_selector(|| "save".into()),
            )
    }
}

#[skaera::test]
fn every_icon_alone_has_a_tooltip_with_its_keys(cx: &mut TestAppContext) {
    let (_, window) = open(cx, 800., |_, _| Icons);
    hover(window, "menu");
    wait(window, tooltip::DELAY * 2);
    assert_eq!(tooltips(window), ["Menu"]);
    hover(window, "sidebar");
    assert_eq!(tooltips(window), ["Hide sidebar, Ctrl+B"]);
    // Its words show: nothing more to say.
    hover(window, "save");
    wait(window, tooltip::DELAY * 2);
    assert!(tooltips(window).is_empty());
}

// What the chosen item is.

struct Files {
    about: Option<(&'static str, Option<&'static str>)>,
    at: Bounds<Pixels>,
}

impl Render for Files {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let mut status = crate::ItemStatus::new("status").clear_of(self.at);
        if let Some((name, detail)) = self.about {
            status = status.about(name);
            status = match detail {
                Some(detail) => status.detail(detail),
                None => status.detail_coming(),
            };
        }
        div().relative().size_full().child(status)
    }
}

#[skaera::test]
fn the_chosen_item_is_said_at_the_pages_foot(cx: &mut TestAppContext) {
    use super::item_status::{INSET, LINGER};
    let tile = |x: f32, y: f32| Bounds::new(skaera::point(px(x), px(y)), skaera::size(px(90.), px(90.)));
    let (files, window) = open(cx, 600., |_, _| Files {
        about: None,
        at: tile(20., 20.),
    });
    let say = |window: &mut VisualTestContext, about| {
        files.update(window, |files, cx| {
            files.about = about;
            cx.notify();
        });
        window.run_until_parked();
    };
    let page = window.update(|window, _| window.viewport_size());
    let foot = f32::from(page.height) - 95.;
    let at = |window: &mut VisualTestContext, x: f32, y: f32| {
        files.update(window, |files, cx| {
            files.at = tile(x, y);
            cx.notify();
        });
        window.run_until_parked();
    };
    let pill = |window: &mut VisualTestContext| window.debug_bounds("status");
    say(window, Some(("Beach.jpg", None)));
    assert!(pill(window).is_none(), "after a rest");
    // Its size, come meanwhile, doesn't start the wait again.
    wait(window, tooltip::DELAY / 2);
    say(window, Some(("Beach.jpg", Some("131.7 kB"))));
    wait(window, tooltip::DELAY / 2);
    let beach = pill(window).expect("it shows");
    assert_eq!(beach.right(), page.width - px(INSET));
    assert_eq!(beach.bottom(), page.height - px(INSET));
    // Onto the next over a gap: it stays, and follows at once.
    say(window, None);
    wait(window, LINGER / 2);
    say(window, Some(("A much longer name than that.jpg", Some("2 MB"))));
    wait(window, LINGER * 2);
    let longer = pill(window).expect("still there");
    assert!(longer.size.width > beach.size.width);
    // One whose size is on its way: the last stays until it's come.
    say(window, Some(("Beach.jpg", None)));
    assert_eq!(pill(window), Some(longer));
    say(window, Some(("Beach.jpg", Some("131.7 kB"))));
    assert_eq!(pill(window), Some(beach));
    // Clear of the item it's about.
    at(window, 500., foot);
    assert_eq!(pill(window).unwrap().left(), px(INSET));
    at(window, 20., foot);
    assert_eq!(pill(window).unwrap().right(), page.width - px(INSET));
    // One longer than half the page is whole. In the middle, there's no side
    // of the item to go to.
    say(
        window,
        Some(("956580199_18654853801047082_8060.jpg", Some("131.7 kB"))),
    );
    at(window, 255., foot);
    let whole = pill(window).unwrap();
    assert!(whole.size.width > page.width / 2.);
    assert_eq!(whole.bottom(), px(foot - INSET));
    // The longest leaves its size room.
    at(window, 20., 20.);
    say(
        window,
        Some((
            "A name so long that it could never fit in a window as narrow as this one is, however it was drawn.jpg",
            Some("2 MB"),
        )),
    );
    assert_eq!(pill(window).unwrap().size.width, page.width - px(2. * INSET));
    say(window, None);
    wait(window, LINGER * 2);
    assert!(pill(window).is_none(), "it goes");
}

#[skaera::test]
fn the_pill_glides_to_the_next_name(cx: &mut TestAppContext) {
    let (files, window) = open(cx, 600., |_, _| Files {
        about: Some(("Beach.jpg", Some("2 MB"))),
        at: Bounds::default(),
    });
    let refresh = |window: &mut VisualTestContext| {
        window.update(|window, _| window.refresh());
        window.run_until_parked();
    };
    crate::motion::freeze_clock(Some(crate::motion::now()));
    window.update(|_, cx| cx.set_animations_enabled(true));
    window.executor().advance_clock(tooltip::DELAY * 2);
    // Drawn first a moment after it was told to show: whole already.
    crate::motion::advance(Duration::from_millis(20));
    window.run_until_parked();
    crate::motion::advance(Duration::from_millis(20));
    refresh(window);
    let growing = window.debug_bounds("status").unwrap();
    crate::motion::advance(Duration::from_secs(1));
    refresh(window);
    let short = window.debug_bounds("status").unwrap();
    assert_eq!(growing, short);
    // As it's drawn, whatever it's laid out as.
    let drawn = |window: &mut VisualTestContext| {
        window.update(|window, cx| {
            let scale = window.scale_factor();
            let fill = cx.global::<Style>().menu().surface;
            let mut fills = window.rendered_scene().fills();
            let (bounds, _) = fills.find(|(_, colour)| *colour == fill).expect("the pill");
            bounds.map(|v| v / scale)
        })
    };
    files.update(window, |files, cx| {
        files.about = Some(("A longer name than that.jpg", Some("2 MB")));
        cx.notify();
    });
    window.run_until_parked();
    // It sets off from the length it had, its end staying put.
    let short = short.map(|v| ScaledPixels::from(f32::from(v)));
    assert_eq!(drawn(window), short);
    crate::motion::advance(Duration::from_secs_f32(crate::motion::MOVE / 4.));
    refresh(window);
    let midway = drawn(window);
    crate::motion::advance(Duration::from_secs(1));
    refresh(window);
    let long = drawn(window);
    assert_eq!(long.size.width.0, f32::from(window.debug_bounds("status").unwrap().size.width));
    assert!(short.size.width < midway.size.width && midway.size.width < long.size.width);
    assert_eq!(midway.right(), long.right());
    assert_eq!(short.size.height, midway.size.height);
    // As long as it glided to: no jump as it settles.
    files.update(window, |_, cx| cx.notify());
    refresh(window);
    assert_eq!(drawn(window), long);
    crate::motion::freeze_clock(None);
}
