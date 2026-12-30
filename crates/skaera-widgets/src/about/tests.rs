use super::*;
use skaera::{Context, Modifiers, Render, TestAppContext, VisualTestContext};
use std::cell::RefCell;

#[test]
fn a_changelog_of_titled_entries_is_read_entry_by_entry() {
    let changelog = "# A toolkit from a shared fork\n\
        \n\
        - The patched toolkit moved to `../skaera`.\n\
        - The window's frame is shared.\n\
        \n\
        # Neutral folder drop highlights\n\
        \n\
        - Folder drag targets use the **neutral** palette.\n";
    assert_eq!(
        parse_changelog(changelog),
        vec![
            Release {
                version: "A toolkit from a shared fork".into(),
                items: vec![
                    "The patched toolkit moved to ../skaera.".into(),
                    "The window's frame is shared.".into(),
                ],
            },
            Release {
                version: "Neutral folder drop highlights".into(),
                items: vec!["Folder drag targets use the neutral palette.".into()],
            },
        ]
    );
}

#[test]
fn a_release_in_parts_is_read_part_by_part_with_wrapped_lines_joined() {
    let changelog = "# Changelog\n\
        \n\
        Changes, newest first.\n\
        \n\
        ## Unreleased\n\
        \n\
        Nothing is released yet.\n\
        \n\
        ### Packaging\n\
        \n\
        - **Flatpak:** Cubby ships as `io.github.Mars7x.Cubby`, with\n  \
          few permissions ([decision 0022](docs/0022.md)).\n\
        - **Only the Flatpak:** nothing else.\n  \
          - A nested point, left out,\n    \
          over two lines.\n\
        \n\
        ### Steam\n\
        \n\
        * **Sign in** with a code.\n";
    let releases = parse_changelog(changelog);
    assert_eq!(
        releases,
        vec![
            Release {
                version: "Packaging".into(),
                items: vec![
                    "Flatpak: Cubby ships as io.github.Mars7x.Cubby, with few permissions (decision 0022).".into(),
                    "Only the Flatpak: nothing else.".into(),
                ],
            },
            Release {
                version: "Steam".into(),
                items: vec!["Sign in with a code.".into()],
            },
        ]
    );
    let recent = recent_changes(changelog, 1, 1);
    assert_eq!(recent.len(), 1);
    assert_eq!(recent[0].items.len(), 1);
}

#[test]
fn keep_a_changelogs_kinds_of_change_are_their_releases() {
    let changelog = "# Changelog\n\
        \n\
        ## [1.1.0] - 2026-12-01\n\
        ### Added\n\
        - A thing.\n\
        ### Fixed\n\
        - A bug.\n\
        ## [1.0.0] - 2026-11-01\n\
        ### Added\n\
        - Everything.\n\
        \n\
        [1.1.0]: https://example.org/compare/1.0.0...1.1.0\n";
    assert_eq!(
        parse_changelog(changelog),
        vec![
            Release {
                version: "1.1.0 - 2026-12-01".into(),
                items: vec!["A thing.".into(), "A bug.".into()],
            },
            Release {
                version: "1.0.0 - 2026-11-01".into(),
                items: vec!["Everything.".into()],
            },
        ]
    );
}

#[test]
fn what_a_release_needs_or_gets_wrong_isnt_whats_new() {
    let changelog = "# Changelog\n\
        \n\
        ## 2026.12.27\n\
        \n\
        Everything is calmer.\n\
        \n\
        ### Added\n\
        - A thing.\n\
        ### Moving to this release\n\
        - Do this.\n\
        ### Known problems\n\
        - This is wrong.\n\
        ## 2026.12.26\n\
        ### Fixed\n\
        - A bug.\n";
    assert_eq!(
        parse_changelog(changelog),
        vec![
            Release {
                version: "2026.12.27".into(),
                items: vec!["A thing.".into()],
            },
            Release {
                version: "2026.12.26".into(),
                items: vec!["A bug.".into()],
            },
        ]
    );
}

/// What the dialog told the app.
#[derive(Default)]
struct Heard {
    pages: Vec<Option<AboutPage>>,
    copied: Vec<SharedString>,
    closes: usize,
}

struct About {
    heard: Rc<RefCell<Heard>>,
}

fn details() -> Vec<(SharedString, SharedString)> {
    vec![
        ("Version".into(), "Example 1.0".into()),
        ("Kernel".into(), "6.12".into()),
    ]
}

impl Render for About {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let (page, copy, close) = (self.heard.clone(), self.heard.clone(), self.heard.clone());
        div().size_full().child(
            AboutDialog::new("about")
                .name("Example")
                .version("1.0")
                .tagline("An example")
                .release_notes([Release {
                    version: "1.0".into(),
                    items: vec!["Everything".into()],
                }])
                .system_details(details())
                .report_problems_at("https://example.com/problems")
                .credits([CreditGroup::new("Interface", ["Skaera"])])
                .on_page(move |shown, _, _| page.borrow_mut().pages.push(*shown))
                .on_copy(move |text, _, _| copy.borrow_mut().copied.push(text.clone()))
                .on_close(move |_, _| close.borrow_mut().closes += 1),
        )
    }
}

fn open(cx: &mut TestAppContext) -> (Rc<RefCell<Heard>>, &mut VisualTestContext) {
    cx.update(|cx| {
        cx.set_global(Style::for_scheme("Inter".into(), false, crate::style::DEFAULT_ACCENT));
        cx.set_animations_enabled(false);
    });
    let heard = Rc::new(RefCell::new(Heard::default()));
    let kept = heard.clone();
    let (_, window) = cx.add_window_view(move |_, _| About { heard: kept });
    window.run_until_parked();
    (heard, window)
}

fn click(window: &mut VisualTestContext, selector: &'static str) {
    let at = window
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} isn't drawn"))
        .center();
    window.simulate_click(at, Modifiers::default());
    window.run_until_parked();
}

#[skaera::test]
fn a_row_opens_its_page_and_back_returns(cx: &mut TestAppContext) {
    let (heard, window) = open(cx);
    assert!(window.debug_bounds("about-version").is_some());
    for (row, page) in [
        ("about-new", "about-page-What’s new"),
        ("about-details", "about-page-System details"),
        ("about-credits", "about-page-Credits"),
    ] {
        click(window, row);
        assert!(window.debug_bounds(page).is_some(), "{row} opened nothing");
        assert!(window.debug_bounds("about-main").is_none());
        click(window, "about-back");
        assert!(window.debug_bounds("about-main").is_some());
        assert!(window.debug_bounds(page).is_none());
    }
    assert_eq!(
        heard.borrow().pages,
        [
            Some(AboutPage::ReleaseNotes),
            None,
            Some(AboutPage::Details),
            None,
            Some(AboutPage::Credits),
            None,
        ]
    );
}

/// A press of the mouse's back or forward button over the dialog.
fn navigate(window: &mut VisualTestContext, direction: skaera::NavigationDirection) {
    let at = window.debug_bounds("about-close").unwrap().center();
    window.simulate_mouse_down(at, skaera::MouseButton::Navigate(direction), Modifiers::default());
    window.simulate_mouse_up(at, skaera::MouseButton::Navigate(direction), Modifiers::default());
    window.run_until_parked();
}

#[skaera::test]
fn the_mouses_back_and_forward_buttons_move_between_pages(cx: &mut TestAppContext) {
    let (_, window) = open(cx);
    click(window, "about-credits");
    // Back and the page's title are in the dialog's head.
    let back = window.debug_bounds("about-back").unwrap();
    let close = window.debug_bounds("about-close").unwrap();
    assert!((back.center().y - close.center().y).abs() < px(1.));
    navigate(window, skaera::NavigationDirection::Back);
    assert!(window.debug_bounds("about-main").is_some());
    assert!(window.debug_bounds("about-back").is_none());
    navigate(window, skaera::NavigationDirection::Forward);
    assert!(window.debug_bounds("about-page-Credits").is_some());
    // Forward returns to the page Back last left.
    click(window, "about-back");
    click(window, "about-new");
    click(window, "about-back");
    navigate(window, skaera::NavigationDirection::Forward);
    assert!(window.debug_bounds("about-page-What’s new").is_some());
}

#[skaera::test]
fn copy_puts_the_details_on_the_clipboard(cx: &mut TestAppContext) {
    let (heard, window) = open(cx);
    click(window, "about-details");
    assert!(window.debug_bounds("about-system-details").is_some());
    click(window, "about-copy");
    let expected = "Version: Example 1.0\nKernel: 6.12";
    let clipboard = window.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()));
    assert_eq!(clipboard.as_deref(), Some(expected));
    assert_eq!(heard.borrow().copied, [SharedString::from(expected)]);
}

#[skaera::test]
fn escape_and_the_close_button_close_it(cx: &mut TestAppContext) {
    let (heard, window) = open(cx);
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    assert_eq!(heard.borrow().closes, 1);
    click(window, "about-close");
    assert_eq!(heard.borrow().closes, 2);
}

#[skaera::test]
fn a_page_slides_in_over_the_first_and_away_again(cx: &mut TestAppContext) {
    let (_, window) = open(cx);
    window.update(|_, cx| cx.set_animations_enabled(true));
    motion::freeze_clock(Some(motion::now()));
    let home = window.debug_bounds("about-main").unwrap();
    let at_rest = window.debug_bounds("about-close").unwrap();
    click(window, "about-credits");
    motion::advance(std::time::Duration::from_millis(60));
    window.update(|window, _| window.refresh());
    window.run_until_parked();
    // Partway: the page comes in from the right, the first staying where it is.
    let coming = window.debug_bounds("about-page-Credits").unwrap();
    assert!(coming.left() > home.left());
    assert_eq!(window.debug_bounds("about-main").unwrap().left(), home.left());
    // Its close button comes with it; the first page keeps its own.
    let close = window.debug_bounds("about-close").unwrap();
    let apart = (close.left() - at_rest.left()) - (coming.left() - home.left());
    assert!(apart.abs() < skaera::px(1.), "{apart:?} apart");
    assert_eq!(window.debug_bounds("about-close-under"), Some(at_rest));
    motion::advance(std::time::Duration::from_millis(700));
    window.update(|window, _| window.refresh());
    window.run_until_parked();
    assert!(window.debug_bounds("about-main").is_none());
    assert_eq!(window.debug_bounds("about-page-Credits").unwrap().left(), home.left());
    assert_eq!(window.debug_bounds("about-close"), Some(at_rest));
    assert!(window.debug_bounds("about-close-under").is_none());
    motion::freeze_clock(None);
}

#[skaera::test]
fn screen_readers_hear_the_dialog_and_all_it_says(cx: &mut TestAppContext) {
    use crate::a11y_tests::find;
    use skaera::Role;
    let (_, window) = open(cx);
    let nodes = window.a11y_tree();
    assert!(find(&nodes, Role::Dialog, "About Example").is_modal());
    let said: Vec<_> = nodes
        .iter()
        .filter(|node| node.role() == Role::Label)
        .filter_map(|node| node.value())
        .collect();
    for words in ["Example", "Version 1.0", "An example"] {
        assert!(said.contains(&words), "{words:?} isn't heard in {said:?}");
    }
    for row in ["What’s new", "System details", "Credits", "Close"] {
        find(&nodes, Role::Button, row);
    }
}

#[skaera::test]
fn the_keyboard_opens_a_page_and_alt_left_comes_back(cx: &mut TestAppContext) {
    use crate::a11y_tests::focused;
    use skaera::Role;
    let (heard, window) = open(cx);
    window.simulate_keystrokes("tab");
    assert_eq!(focused(window), Some((Role::Button, "What’s new".into())));
    window.simulate_keystrokes("enter");
    assert!(window.debug_bounds("about-page-What’s new").is_some());
    // What the page says is heard.
    let nodes = window.a11y_tree();
    assert!(nodes.iter().any(|node| node.value() == Some("Everything")));
    // Tab stays in the dialog: Back, then Close.
    window.simulate_keystrokes("tab");
    assert_eq!(focused(window), Some((Role::Button, "Back".into())));
    window.simulate_keystrokes("alt-left");
    assert!(window.debug_bounds("about-main").is_some());
    assert_eq!(heard.borrow().pages, [Some(AboutPage::ReleaseNotes), None]);
    window.simulate_keystrokes("escape");
    assert_eq!(heard.borrow().closes, 1);
}

/// Two fingers moving `by` over the dialog, in `steps`, and lifting.
fn swipe(window: &mut VisualTestContext, by: f32, steps: usize, lift: bool) {
    use skaera::{ScrollDelta, ScrollWheelEvent, TouchPhase, point, px};
    let at = window.debug_bounds("about").unwrap().center();
    let mut send = |delta: f32, touch_phase| {
        window.simulate_event(ScrollWheelEvent {
            position: at,
            delta: ScrollDelta::Pixels(point(px(delta), px(0.))),
            touch_phase,
            ..Default::default()
        });
        window.run_until_parked();
    };
    for _ in 0..steps {
        send(by / steps as f32, TouchPhase::Moved);
    }
    if lift {
        send(0., TouchPhase::Ended);
    }
}

#[skaera::test]
fn fingers_take_a_page_away_and_bring_it_back(cx: &mut TestAppContext) {
    let (heard, window) = open(cx);
    let home = window.debug_bounds("about-main").unwrap();
    // Nothing's been left yet, so there's nothing to bring.
    swipe(window, -300., 10, true);
    assert!(heard.borrow().pages.is_empty());
    click(window, "about-credits");
    let page = window.debug_bounds("about-page-Credits").unwrap();
    let back = window.debug_bounds("about-back").unwrap();

    // Partway, the page and its title are where the fingers have them, the
    // first uncovered under it.
    swipe(window, 200., 10, false);
    let moved = window.debug_bounds("about-page-Credits").unwrap().left() - page.left();
    assert!(moved > skaera::px(150.), "moved {moved:?}");
    assert_eq!(window.debug_bounds("about-back").unwrap().left() - back.left(), moved);
    assert_eq!(window.debug_bounds("about-main").unwrap().left(), home.left());
    assert_eq!(heard.borrow().pages.len(), 1);
    swipe(window, 150., 5, true);
    assert_eq!(heard.borrow().pages.last(), Some(&None));
    assert_eq!(window.debug_bounds("about-main"), Some(home));
    assert!(window.debug_bounds("about-page-Credits").is_none());

    // And back again, the other way.
    swipe(window, -350., 10, true);
    assert_eq!(heard.borrow().pages.last(), Some(&Some(AboutPage::Credits)));
    assert_eq!(window.debug_bounds("about-page-Credits"), Some(page));
}

/// Fingers never go quite straight: a page they swipe away stays as high as
/// it was, however far down they drift, and one they'd pulled goes back.
#[skaera::test]
fn a_page_swiped_away_goes_straight_across(cx: &mut TestAppContext) {
    use skaera::{ScrollDelta, ScrollWheelEvent, TouchPhase, point, px};
    let (_, window) = open(cx);
    click(window, "about-credits");
    // Too short for it all, so that it scrolls.
    window.simulate_resize(skaera::size(px(480.), px(130.)));
    skaera::clock::freeze_clock(Some(std::time::Instant::now()));
    window.update(|_, cx| cx.set_animations_enabled(true));
    window.run_until_parked();
    let top = |window: &mut VisualTestContext| {
        // What's scrolled slides without being laid out again.
        window.update(|window, _| window.refresh());
        window.run_until_parked();
        window.debug_bounds("about-page-Credits").unwrap().top()
    };
    let at = window.debug_bounds("about").unwrap().center();
    let send = |window: &mut VisualTestContext, x: f32, y: f32, touch_phase| {
        window.simulate_event(ScrollWheelEvent {
            position: at,
            delta: ScrollDelta::Pixels(point(px(x), px(y))),
            touch_phase,
            ..Default::default()
        });
        window.run_until_parked();
    };
    let rest = top(window);
    // Down alone, it's pulled.
    send(window, 0., 30., TouchPhase::Moved);
    let pulled = top(window);
    assert!(pulled > rest, "{pulled:?}");
    send(window, 0., 0., TouchPhase::Ended);
    for _ in 0..60 {
        crate::motion::advance(std::time::Duration::from_millis(16));
        window.update(|window, _| window.refresh());
        window.run_until_parked();
    }
    assert_eq!(top(window), rest);

    for _ in 0..20 {
        send(window, 4., 3., TouchPhase::Moved);
        assert_eq!(top(window), rest);
    }
    skaera::clock::freeze_clock(None);
}

#[skaera::test]
fn a_problem_is_reported_from_the_system_details(cx: &mut TestAppContext) {
    let (_, window) = open(cx);
    click(window, "about-details");
    click(window, "about-report");
    assert_eq!(window.opened_url().as_deref(), Some("https://example.com/problems"));
}

#[skaera::test]
fn system_details_show_and_copy_the_linked_skaera_version(cx: &mut TestAppContext) {
    let window = cx.add_empty_window();
    let rows = window.update(|window, cx| system_details("Example 1.0", window, cx));
    let version = env!("CARGO_PKG_VERSION");
    assert_eq!(rows[0], ("Version".into(), "Example 1.0".into()));
    assert_eq!(rows[1], ("Skaera".into(), version.into()));
    let report = details_text(&rows);
    assert_eq!(report.lines().filter(|line| line.starts_with("Skaera: ")).count(), 1);
    assert!(report.contains(&format!("Skaera: {version}\n")));
}
