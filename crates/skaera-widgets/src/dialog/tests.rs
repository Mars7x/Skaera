use super::*;
use crate::a11y_tests::{all, find, focused};
use crate::button::Button;
use skaera::{
    Context, KeyDownEvent, Render, Role, TestAppContext, Toggled, VisualTestContext, size,
};
use std::cell::RefCell;

#[derive(Default)]
struct Heard {
    responses: Vec<SharedString>,
    closes: usize,
    ticked: Option<bool>,
    actions: usize,
}

type Shared = Rc<RefCell<Heard>>;

/// What a test window shows over a button behind.
#[derive(Clone, Copy, PartialEq)]
enum Showing {
    /// An alert whose action can't be taken back, with a tick box and two
    /// files compared.
    Destructive,
    /// An alert that suggests its action.
    Suggested,
    Faded,
    /// An alert with one answer.
    Told,
    /// A form dialog with Cancel and an action in its header.
    Form { enabled: bool },
    /// A form whose own field is its title.
    Untitled,
    /// A form taller than the window.
    Tall,
    /// The keyboard shortcuts.
    Shortcuts,
}

struct Asking {
    heard: Shared,
    showing: Showing,
}

fn shortcut_sections() -> Vec<ShortcutsSection> {
    vec![
        ShortcutsSection::new("Navigation")
            .item(ShortcutsItem::new("Back", "Alt+Left"))
            .item(ShortcutsItem::new("Type a location", "Ctrl+L")),
        ShortcutsSection::new("Files")
            .item(ShortcutsItem::new("New folder", "Ctrl+Shift+N"))
            .item(ShortcutsItem::new("Rename", "Ctrl+R")),
        ShortcutsSection::new("View")
            .item(ShortcutsItem::new("Search", "Ctrl+F"))
            .item(ShortcutsItem::new("Zoom in", "Ctrl+Plus").or("Ctrl+scroll up")),
    ]
}

impl Render for Asking {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let (answer, close, tick, act) = (
            self.heard.clone(),
            self.heard.clone(),
            self.heard.clone(),
            self.heard.clone(),
        );
        let dialog = match self.showing {
            Showing::Destructive => {
                AlertDialog::new("confirm", "Replace \u{201c}dawn.jpg\u{201d}?")
                    .icon("user-trash")
                    .body("A file with this name is already here.")
                    .compare(
                        ComparedFile::new("Already there", "4.1 MB", "Today, 08:14"),
                        ComparedFile::new("Pasting, newer", "4.3 MB", "Yesterday, 19:02")
                            .newer(true),
                    )
                    .choice(Choice {
                        label: "Do the same for the other 2 files".into(),
                        detail: None,
                        on: false,
                    })
                    .on_choice(move |on, _, _| tick.borrow_mut().ticked = Some(*on))
                    .response("cancel", "Cancel", ResponseAppearance::Default)
                    .response("replace", "Replace", ResponseAppearance::Destructive)
                    .default_response("replace")
                    .on_response(move |id, _, _| answer.borrow_mut().responses.push(id.clone()))
                    .on_close(move |_, _| close.borrow_mut().closes += 1)
                    .into_any_element()
            }
            Showing::Suggested => AlertDialog::new("confirm", "Start Celeste again?")
                .body("It's already running.")
                .response("cancel", "Cancel", ResponseAppearance::Default)
                .response("start", "Start", ResponseAppearance::Suggested)
                .default_response("start")
                .on_response(move |id, _, _| answer.borrow_mut().responses.push(id.clone()))
                .on_close(move |_, _| close.borrow_mut().closes += 1)
                .into_any_element(),
            Showing::Faded => AlertDialog::new("confirm", "Start Celeste?")
                .response("start", "Start", ResponseAppearance::Suggested)
                .response_enabled("start", false)
                .default_response("start")
                .on_response(move |id, _, _| answer.borrow_mut().responses.push(id.clone()))
                .into_any_element(),
            Showing::Told => AlertDialog::new("confirm", "Celeste is up to date")
                .response("close", "Close", ResponseAppearance::Default)
                .default_response("close")
                .on_response(move |id, _, _| answer.borrow_mut().responses.push(id.clone()))
                .into_any_element(),
            Showing::Form { enabled } => Dialog::new("rename")
                .title("Rename File")
                .cancel("Cancel")
                .action("rename-action", "Rename", ResponseAppearance::Suggested)
                .action_enabled(enabled)
                .on_action(move |_, _| act.borrow_mut().actions += 1)
                .on_close(move |_, _| close.borrow_mut().closes += 1)
                .child(
                    div()
                        .debug_selector(|| "form-content".into())
                        .h(px(40.))
                        .child("harbour-dawn.jpg"),
                )
                .into_any_element(),
            Showing::Untitled => Dialog::new("untitled")
                .label("New event")
                .cancel("Cancel")
                .action("untitled-action", "Add", ResponseAppearance::Suggested)
                .on_action(move |_, _| act.borrow_mut().actions += 1)
                .on_close(move |_, _| close.borrow_mut().closes += 1)
                .child(div().h(px(40.)))
                .into_any_element(),
            Showing::Tall => Dialog::new("tall")
                .title("Tall")
                .child(stop("First"))
                .on_close(move |_, _| close.borrow_mut().closes += 1)
                .child(div().h(px(1200.)).flex_none().bg(skaera::rgb(0x246853)))
                .child(stop("Last").debug_selector(|| "last".into()))
                .into_any_element(),
            Showing::Shortcuts => ShortcutsDialog::new("shortcuts")
                .sections(shortcut_sections())
                .on_close(move |_, _| close.borrow_mut().closes += 1)
                .into_any_element(),
        };
        div()
            .size_full()
            .child(Button::new("behind").label("Behind"))
            .child(dialog)
    }
}

fn open(cx: &mut TestAppContext, showing: Showing, width: f32) -> (Shared, &mut VisualTestContext) {
    cx.update(|cx| {
        cx.set_global(Style::for_scheme(
            "Inter".into(),
            false,
            crate::style::DEFAULT_ACCENT,
        ));
        cx.set_animations_enabled(false);
    });
    let heard = Rc::new(RefCell::new(Heard::default()));
    let (_, window) = cx.add_window_view(|_, _| Asking {
        heard: heard.clone(),
        showing,
    });
    window.simulate_resize(size(px(width), px(700.)));
    window.run_until_parked();
    (heard, window)
}

fn click(window: &mut VisualTestContext, at: skaera::Point<Pixels>) {
    window.simulate_click(at, skaera::Modifiers::default());
    window.run_until_parked();
}

const DESKTOP: f32 = 900.;
const PHONE: f32 = 360.;

#[skaera::test]
fn escape_closes_it(cx: &mut TestAppContext) {
    let (heard, window) = open(cx, Showing::Suggested, DESKTOP);
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    assert_eq!(heard.borrow().closes, 1);
    assert!(heard.borrow().responses.is_empty());
}

/// A sheet coming up, with a field to begin in.
struct Coming {
    track: crate::motion::Track,
    field: skaera::Entity<crate::TextInput>,
}

impl Render for Coming {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use skaera::Focusable as _;
        div().relative().size_full().child(
            Dialog::new("coming")
                .label("Rename")
                .phase(Phase::new(self.track.sample().0, false).along(self.track))
                .initial_focus(&self.field.focus_handle(cx))
                .child(div().w(px(300.)).h(px(36.)).child(self.field.clone())),
        )
    }
}

/// An action can explicitly focus a field as it presents a short sheet.
/// The sheet should enter with the keyboard and not jump at the final layout.
#[skaera::test]
fn explicit_keyboard_and_sheet_rise_together(cx: &mut TestAppContext) {
    use skaera::Focusable as _;
    cx.update(|cx| {
        cx.set_global(Style::for_scheme("Inter".into(), false, crate::style::DEFAULT_ACCENT));
        cx.set_animations_enabled(true);
    });
    motion::freeze_clock(Some(std::time::Instant::now()));
    let (_, window) = cx.add_window_view(|_, _| skaera::Empty);
    window.simulate_typing_on_screen();
    window.simulate_keyboard(px(34.), size(px(390.), px(766.)));
    window.run_until_parked();
    let view = window.update(|window, cx| {
        window.replace_root(cx, |window, cx| {
            let mut track = motion::Track::new(0.3, 0.2, 0.);
            track.set(true, true);
            let field = cx.new(|cx| crate::TextInput::new("test", "Name", cx));
            window.focus(&field.read(cx).focus_handle(cx));
            Coming { track, field }
        })
    });
    window.run_until_parked();
    window.simulate_keyboard_slide(Some(px(34.)));
    window.simulate_keyboard(px(34.), size(px(390.), px(766.)));
    window.run_until_parked();
    let top = |window: &mut VisualTestContext| {
        window.update(|window, cx| {
            window.run_next_frame(cx);
            assert!(view.read(cx).field.read(cx).focus_handle(cx).is_focused(window));
            let scale = window.scale_factor();
            window.rendered_scene()
                .quads()
                .iter()
                .filter(|q| q.bounds.size.width.0 / scale > 380. && q.corner_radii.top_left.0 / scale > 15.)
                .map(|q| q.bounds.top().0 / scale)
                .fold(0., f32::max)
        })
    };
    let mut before = 800.;
    for frame in 1..=24 {
        motion::advance(std::time::Duration::from_secs_f64(1. / 120.));
        let kept = 34. + 266. * frame as f32 / 24.;
        window.simulate_keyboard_slide(Some(px(kept)));
        let y = top(window);
        assert!(y > 0. && y < before, "sheet stalled or reversed at frame {frame}: {before} to {y}");
        if frame >= 12 {
            assert!(y < 800. - kept, "sheet still hidden at frame {frame}");
        }
        before = y;
    }
    window.simulate_keyboard_slide(None);
    window.simulate_keyboard(px(300.), size(px(390.), px(500.)));
    window.run_until_parked();
    let after = top(window);
    motion::freeze_clock(None);
    assert!((before - after).abs() <= 1., "sheet jumped from {before} to {after}");
}

/// Finishing the sheet animation must not start editing on a phone.
#[skaera::test]
fn a_sheet_never_starts_typing_by_itself_on_a_phone(cx: &mut TestAppContext) {
    use skaera::Focusable as _;
    cx.update(|cx| {
        cx.set_global(Style::for_scheme("Inter".into(), false, crate::style::DEFAULT_ACCENT));
    });
    let coming = |phone: bool, cx: &mut TestAppContext| {
        let (_, window) = cx.add_window_view(|_, _| skaera::Empty);
        if phone {
            window.simulate_typing_on_screen();
        }
        let view = window.update(|window, cx| {
            window.replace_root(cx, |_, cx| {
                let mut track = crate::motion::Track::new(0.3, 0.2, 0.);
                track.set(true, true);
                Coming {
                    track,
                    field: cx.new(|cx| crate::TextInput::new("dawn.jpg", "Name", cx)),
                }
            })
        });
        window.run_until_parked();
        let typing = |window: &mut VisualTestContext| {
            window.update(|window, cx| {
                let field = view.read(cx).field.clone();
                field.read(cx).focus_handle(cx).is_focused(window)
            })
        };
        let at_first = typing(window);
        window.executor().advance_clock(std::time::Duration::from_millis(400));
        window.run_until_parked();
        (at_first, typing(window))
    };
    assert_eq!(coming(false, cx), (true, true));
    assert_eq!(coming(true, cx), (false, false));
}

/// A dialog holding a name field.
struct Renaming {
    heard: Shared,
    field: skaera::Entity<crate::TextInput>,
}

impl Render for Renaming {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let close = self.heard.clone();
        div().size_full().child(
            Dialog::new("rename")
                .title("Rename File")
                .on_close(move |_, _| close.borrow_mut().closes += 1)
                .child(div().w(px(300.)).h(px(36.)).child(self.field.clone())),
        )
    }
}

/// Escape in a dialog's field lets go of a selection, then, with nothing
/// of the field's to cancel, closes the dialog.
#[skaera::test]
fn escape_in_a_field_closes_the_dialog_once_theres_nothing_to_cancel(cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.set_global(Style::for_scheme("Inter".into(), false, crate::style::DEFAULT_ACCENT));
        cx.set_animations_enabled(false);
    });
    let heard = Rc::new(RefCell::new(Heard::default()));
    let (view, window) = cx.add_window_view(|_, cx| Renaming {
        heard: heard.clone(),
        field: cx.new(|cx| crate::TextInput::new("dawn.jpg", "Name", cx)),
    });
    window.simulate_resize(size(px(DESKTOP), px(700.)));
    window.run_until_parked();
    let field = view.read_with(window, |view, _| view.field.clone());
    window.update(|window, cx| window.focus(&skaera::Focusable::focus_handle(field.read(cx), cx)));
    window.run_until_parked();
    window.simulate_keystrokes("shift-left");
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    assert_eq!(heard.borrow().closes, 0, "it let go of the selection");
    assert!(field.read_with(window, |field, _| field.selected_range().is_empty()));
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    assert_eq!(heard.borrow().closes, 1);
}

#[skaera::test]
fn a_press_on_the_scrim_closes_it_and_one_on_the_card_doesnt(cx: &mut TestAppContext) {
    let (heard, window) = open(cx, Showing::Destructive, DESKTOP);
    let card = window.debug_bounds("confirm").unwrap();
    click(window, card.center());
    assert_eq!(heard.borrow().closes, 0, "a press on the card closed it");
    let scrim = window.debug_bounds("confirm-scrim").unwrap();
    click(window, scrim.origin + skaera::point(px(4.), px(4.)));
    assert_eq!(heard.borrow().closes, 1);
}

/// Among an alert's answers an arrow goes round; with one, it stops there
/// and the focus ring is told.
#[skaera::test]
fn an_arrow_stops_on_an_only_answer(cx: &mut TestAppContext) {
    for (showing, stopped) in [
        (Showing::Suggested, None),
        (Showing::Told, Some(skaera::FocusDirection::Right)),
    ] {
        let (_, window) = open(cx, showing, DESKTOP);
        // Into the alert first, onto an answer.
        window.simulate_keystrokes("right");
        assert_eq!(window.update(|window, _| window.take_focus_stopped()), None);
        window.simulate_keystrokes("right");
        assert_eq!(window.update(|window, _| window.take_focus_stopped()), stopped);
    }
}

#[skaera::test]
fn an_answer_is_told_by_its_id(cx: &mut TestAppContext) {
    let (heard, window) = open(cx, Showing::Suggested, DESKTOP);
    // The alert has the keyboard as it opens: Enter gives the default.
    assert_eq!(
        focused(window),
        Some((Role::AlertDialog, "Start Celeste again?".into()))
    );
    window.simulate_keystrokes("enter");
    window.run_until_parked();
    assert_eq!(heard.borrow().responses, ["start"]);
    let cancel = window.debug_bounds("cancel").unwrap();
    click(window, cancel.center());
    let start = window.debug_bounds("start").unwrap();
    click(window, start.center());
    assert_eq!(heard.borrow().responses, ["start", "cancel", "start"]);
}

#[skaera::test]
fn a_destructive_alert_opens_on_cancel(cx: &mut TestAppContext) {
    let (heard, window) = open(cx, Showing::Destructive, DESKTOP);
    assert_eq!(focused(window), Some((Role::Button, "Cancel".into())));
    // Enter presses Cancel, never Replace.
    window.simulate_keystrokes("enter");
    assert_eq!(heard.borrow().responses, ["cancel"]);
    // The tick box says what it's to become.
    let choice = window.debug_bounds("confirm-choice").unwrap();
    click(window, choice.center());
    assert_eq!(heard.borrow().ticked, Some(true));
}

/// Enter gives no answer that's faded.
#[skaera::test]
fn enter_does_not_give_a_faded_answer(cx: &mut TestAppContext) {
    let (heard, window) = open(cx, Showing::Faded, DESKTOP);
    window.simulate_keystrokes("enter");
    assert!(heard.borrow().responses.is_empty());
}

#[skaera::test]
fn screen_readers_hear_a_modal_alert(cx: &mut TestAppContext) {
    let (_, window) = open(cx, Showing::Destructive, DESKTOP);
    let nodes = window.a11y_tree();
    let alert = find(
        &nodes,
        Role::AlertDialog,
        "Replace \u{201c}dawn.jpg\u{201d}?",
    );
    assert!(alert.is_modal());
    assert_eq!(
        alert.description(),
        Some("A file with this name is already here.")
    );
    let tick = find(&nodes, Role::CheckBox, "Do the same for the other 2 files");
    assert_eq!(tick.toggled(), Some(Toggled::False));
    find(&nodes, Role::Group, "Already there, 4.1 MB, Today, 08:14");
    find(
        &nodes,
        Role::Group,
        "Pasting, newer, 4.3 MB, Yesterday, 19:02",
    );
    find(&nodes, Role::Button, "Cancel");
    find(&nodes, Role::Button, "Replace");
}

#[skaera::test]
fn tab_goes_round_the_alert_and_never_behind_it(cx: &mut TestAppContext) {
    let (heard, window) = open(cx, Showing::Destructive, DESKTOP);
    let order = [
        (Role::Button, "Replace"),
        // Round to the first, past the button behind.
        (Role::CheckBox, "Do the same for the other 2 files"),
        (Role::Button, "Cancel"),
    ];
    for (role, label) in order {
        window.simulate_keystrokes("tab");
        assert_eq!(focused(window), Some((role, label.into())));
    }
    window.simulate_keystrokes("shift-tab");
    assert_eq!(
        focused(window),
        Some((Role::CheckBox, "Do the same for the other 2 files".into()))
    );
    // Space ticks the box.
    window.simulate_keystrokes("space");
    assert_eq!(heard.borrow().ticked, Some(true));
    // Escape closes it from anywhere in it.
    window.simulate_keystrokes("escape");
    assert_eq!(heard.borrow().closes, 1);
}

/// A dialog of three controls over a page with one at each edge, and one
/// right behind the gap between the dialog's own.
struct OverPage;

fn stop(label: &'static str) -> skaera::Stateful<Div> {
    let stop = div().id(label).tab_index(0);
    stop.role(Role::Button).aria_label(label).w(px(80.)).h(px(36.))
}

impl Render for OverPage {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let behind = |label, left, top| stop(label).absolute().left(px(left)).top(px(top));
        let row = div().flex().justify_between();
        div()
            .size_full()
            .child(behind("Behind left", 0., 330.))
            .child(behind("Behind right", 820., 330.))
            .child(behind("Behind top", 410., 0.))
            .child(behind("Behind bottom", 410., 660.))
            .child(behind("Behind middle", 410., 330.))
            .child(
                Dialog::new("over")
                    .label("Over")
                    .child(row.w(px(320.)).child(stop("One")).child(stop("Two")))
                    .child(stop("Three")),
            )
    }
}

#[skaera::test]
fn the_arrows_move_inside_a_dialog_and_never_behind_it(cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.set_global(Style::for_scheme("Inter".into(), false, crate::style::DEFAULT_ACCENT));
        cx.set_animations_enabled(false);
    });
    let (_, window) = cx.add_window_view(|_, _| OverPage);
    window.simulate_resize(size(px(DESKTOP), px(700.)));
    window.run_until_parked();
    assert_eq!(focused(window), Some((Role::Dialog, "Over".into())));
    for (key, label) in [
        // From the dialog itself, into it.
        ("right", "One"),
        // Past the one behind, which is nearer.
        ("right", "Two"),
        // With nothing further that way in it, the focus stays.
        ("right", "Two"),
        ("up", "Two"),
        ("left", "One"),
        ("left", "One"),
        ("down", "Three"),
        ("down", "Three"),
        ("up", "One"),
    ] {
        window.simulate_keystrokes(key);
        assert_eq!(focused(window), Some((Role::Button, label.into())), "{key}");
    }
}

/// A page that steps through pictures with the arrows, in a dialog over it.
struct Stepping(i32);

impl Render for Stepping {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "right" {
                    this.0 += 1;
                    cx.stop_propagation();
                }
            }))
            .child(stop("Behind"))
            .child(Dialog::new("over").label("Over").child(stop("One")))
    }
}

#[skaera::test]
fn an_app_can_take_the_arrows_in_its_dialog(cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.set_global(Style::for_scheme("Inter".into(), false, crate::style::DEFAULT_ACCENT));
        cx.set_animations_enabled(false);
    });
    let (page, window) = cx.add_window_view(|_, _| Stepping(0));
    window.run_until_parked();
    window.simulate_keystrokes("right right");
    assert_eq!(page.read_with(window, |page, _| page.0), 2);
    assert_eq!(focused(window), Some((Role::Dialog, "Over".into())));
    // One it leaves still moves inside the dialog.
    window.simulate_keystrokes("down");
    assert_eq!(focused(window), Some((Role::Button, "One".into())));
}

#[skaera::test]
fn the_two_files_sit_side_by_side_and_stack_on_a_phone(cx: &mut TestAppContext) {
    let (_, window) = open(cx, Showing::Destructive, DESKTOP);
    let existing = window.debug_bounds("confirm-existing").unwrap();
    let incoming = window.debug_bounds("confirm-incoming").unwrap();
    assert_eq!(existing.top(), incoming.top());
    assert!(existing.right() < incoming.left());

    let (_, window) = open(cx, Showing::Destructive, PHONE);
    let existing = window.debug_bounds("confirm-existing").unwrap();
    let incoming = window.debug_bounds("confirm-incoming").unwrap();
    assert_eq!(existing.left(), incoming.left());
    assert!(existing.bottom() < incoming.top());
}

#[skaera::test]
fn an_alert_is_a_sheet_on_a_phone_its_answers_stacked(cx: &mut TestAppContext) {
    let (_, window) = open(cx, Showing::Suggested, PHONE);
    let card = window.debug_bounds("confirm").unwrap();
    let scrim = window.debug_bounds("confirm-scrim").unwrap();
    // Along the foot, the window's width, as every dialog on a phone.
    assert!((card.bottom() - scrim.bottom()).abs() <= px(1.), "{card:?} in {scrim:?}");
    assert_eq!(card.size.width, scrim.size.width);
    let cancel = window.debug_bounds("cancel").unwrap();
    let start = window.debug_bounds("start").unwrap();
    assert_eq!(cancel.left(), start.left());
    assert_eq!(cancel.size.width, start.size.width);
    assert!(cancel.bottom() <= start.top());

    // Side by side, sharing the width, on a desktop.
    let (_, window) = open(cx, Showing::Suggested, DESKTOP);
    let cancel = window.debug_bounds("cancel").unwrap();
    let start = window.debug_bounds("start").unwrap();
    assert_eq!(cancel.top(), start.top());
    assert_eq!(cancel.size.width, start.size.width);
}

#[skaera::test]
fn a_form_has_cancel_and_its_action_in_its_header(cx: &mut TestAppContext) {
    let (heard, window) = open(cx, Showing::Form { enabled: true }, DESKTOP);
    let card = window.debug_bounds("rename").unwrap();
    let header = window.debug_bounds("rename-header").unwrap();
    let cancel = window.debug_bounds("rename-cancel").unwrap();
    let action = window.debug_bounds("rename-action").unwrap();
    let content = window.debug_bounds("form-content").unwrap();
    // The header along the card's top, Cancel at its start, the action at
    // its end, the content under it.
    assert!(header.top() - card.top() <= px(1.));
    assert_eq!(header.size.height, px(size::header_height(false)));
    assert_eq!(cancel.size.height, px(34.));
    assert_eq!(action.size.height, cancel.size.height);
    assert!(cancel.center().x < card.center().x);
    assert!(action.center().x > card.center().x);
    assert!((cancel.center().y - header.center().y).abs() <= px(1.));
    assert!(content.top() >= header.bottom());
    assert_eq!(card.size.width, px(WIDTH));

    // Enter, with the dialog itself focused, takes the action.
    window.simulate_keystrokes("enter");
    window.run_until_parked();
    assert_eq!(heard.borrow().actions, 1);
    click(window, action.center());
    assert_eq!(heard.borrow().actions, 2);
    click(window, cancel.center());
    assert_eq!(heard.borrow().closes, 1);

    let nodes = window.a11y_tree();
    let dialog = find(&nodes, Role::Dialog, "Rename File");
    assert!(dialog.is_modal());
    find(&nodes, Role::Button, "Cancel");
    find(&nodes, Role::Button, "Rename");
}

#[skaera::test]
fn a_form_with_no_title_keeps_its_buttons(cx: &mut TestAppContext) {
    let (heard, window) = open(cx, Showing::Untitled, 360.);
    let action = window.debug_bounds("untitled-action").unwrap();
    click(window, action.center());
    assert_eq!(heard.borrow().actions, 1);
    let cancel = window.debug_bounds("untitled-cancel").unwrap();
    click(window, cancel.center());
    assert_eq!(heard.borrow().closes, 1);
}

#[skaera::test]
fn a_form_taller_than_the_window_scrolls_to_whats_focused(cx: &mut TestAppContext) {
    for width in [DESKTOP, PHONE] {
        let (_, window) = open(cx, Showing::Tall, width);
        let card = window.debug_bounds("tall").unwrap();
        assert!(card.top() >= px(0.) && card.bottom() <= px(700.), "{card:?}");
        assert!(window.debug_bounds("last").unwrap().top() > card.bottom());
        let area = window.debug_bounds("tall-content").unwrap();
        assert!(area.bottom() <= card.bottom(), "{area:?}");
        window.simulate_keystrokes("tab tab");
        window.run_until_parked();
        assert_eq!(focused(window), Some((Role::Button, "Last".into())));
        // Scrolled as that was drawn, so it's there in the next.
        window.update(|window, _| window.refresh());
        window.run_until_parked();
        let last = window.debug_bounds("last").unwrap();
        assert!(last.bottom() <= card.bottom(), "{last:?}");
    }
}

#[skaera::test]
fn a_forms_action_waits_until_it_can_be_taken(cx: &mut TestAppContext) {
    let (heard, window) = open(cx, Showing::Form { enabled: false }, DESKTOP);
    window.simulate_keystrokes("enter");
    let action = window.debug_bounds("rename-action").unwrap();
    click(window, action.center());
    assert_eq!(heard.borrow().actions, 0);
    let nodes = window.a11y_tree();
    assert!(find(&nodes, Role::Button, "Rename").is_disabled());
    // Tab goes from Cancel round to Cancel: the action takes no focus.
    window.simulate_keystrokes("tab");
    assert_eq!(focused(window), Some((Role::Button, "Cancel".into())));
    window.simulate_keystrokes("tab");
    assert_eq!(focused(window), Some((Role::Button, "Cancel".into())));
}

#[skaera::test]
fn a_sheet_paints_through_the_home_inset_but_stops_at_the_keyboard(cx: &mut TestAppContext) {
    let (_, window) = open(cx, Showing::Tall, PHONE);
    window.simulate_typing_on_screen();
    for (inset, bottom) in [(34., 734.), (300., 700.), (20., 720.)] {
        window.simulate_keyboard(px(inset), size(px(PHONE), px(700.)));
        window.update(|w, _| w.refresh());
        window.run_until_parked();
        window.update(|w, _| {
            let scale = w.scale_factor();
            let row = w.rendered_scene().quads().iter()
                .find(|q| (q.bounds.size.height.0 / scale - 1200.).abs() < 0.5).unwrap();
            assert_eq!(row.content_mask.bounds.bottom().0 / scale, bottom);
        });
    }
}

#[skaera::test]
fn a_dialog_is_a_bottom_sheet_on_a_phone(cx: &mut TestAppContext) {
    let (_, window) = open(cx, Showing::Form { enabled: true }, PHONE);
    let card = window.debug_bounds("rename").unwrap();
    let scrim = window.debug_bounds("rename-scrim").unwrap();
    // Across the window's width, along its foot, with a handle.
    assert_eq!(card.size.width, scrim.size.width);
    assert_eq!(card.left(), scrim.left());
    assert!((card.bottom() - scrim.bottom()).abs() <= px(1.));
    assert!(window.debug_bounds("sheet-handle").is_some());
    // The header under the handle, its buttons at its ends.
    let header = window.debug_bounds("rename-header").unwrap();
    assert!(header.top() > card.top());
    let cancel = window.debug_bounds("rename-cancel").unwrap();
    let action = window.debug_bounds("rename-action").unwrap();
    assert!(cancel.left() < card.left() + px(20.));
    assert!(action.right() > card.right() - px(20.));

    // A card in the middle on a desktop, with no handle.
    let (_, window) = open(cx, Showing::Form { enabled: true }, DESKTOP);
    let card = window.debug_bounds("rename").unwrap();
    let scrim = window.debug_bounds("rename-scrim").unwrap();
    assert!((card.center().x - scrim.center().x).abs() <= px(1.));
    assert!(card.bottom() < scrim.bottom());
    assert!(window.debug_bounds("sheet-handle").is_none());
}

#[skaera::test]
fn shortcuts_open_on_their_search_and_filter_as_its_typed(cx: &mut TestAppContext) {
    let (heard, window) = open(cx, Showing::Shortcuts, DESKTOP);
    assert_eq!(
        focused(window),
        Some((Role::SearchInput, "Search shortcuts".into()))
    );
    let nodes = window.a11y_tree();
    let dialog = find(&nodes, Role::Dialog, "Keyboard shortcuts");
    assert!(dialog.is_modal());
    find(&nodes, Role::List, "Navigation");
    find(&nodes, Role::Heading, "Files");
    let zoom = find(&nodes, Role::ListItem, "Zoom in");
    assert_eq!(zoom.description(), Some("Ctrl++ or Ctrl+scroll up"));
    let back = find(&nodes, Role::ListItem, "Back");
    assert_eq!(back.description(), Some("Alt+\u{2190}"));
    assert_eq!(all(&nodes, Role::ListItem).len(), 6);

    // Typing filters every section at once: by a shortcut's name...
    window.simulate_input("ren");
    window.run_until_parked();
    let nodes = window.a11y_tree();
    let items: Vec<_> = all(&nodes, Role::ListItem)
        .into_iter()
        .filter_map(|node| node.label())
        .collect();
    assert_eq!(items, ["Rename"]);
    assert!(nodes.iter().all(|node| node.label() != Some("Navigation")));

    // ...nothing found...
    window.simulate_input("zzz");
    window.run_until_parked();
    let nodes = window.a11y_tree();
    assert!(all(&nodes, Role::ListItem).is_empty());
    find(&nodes, Role::Heading, "No results found");

    // Escape empties the search first, then closes.
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    assert_eq!(heard.borrow().closes, 0);
    assert_eq!(all(&window.a11y_tree(), Role::ListItem).len(), 6);
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    assert_eq!(heard.borrow().closes, 1);
}

#[skaera::test]
fn shortcuts_are_two_columns_on_a_desktop_and_one_on_a_phone(cx: &mut TestAppContext) {
    let (_, window) = open(cx, Showing::Shortcuts, DESKTOP);
    let first = window.debug_bounds("shortcuts-0-0").unwrap();
    let second = window.debug_bounds("shortcuts-1-0").unwrap();
    let third = window.debug_bounds("shortcuts-2-0").unwrap();
    // Navigation and Files side by side, View under Navigation.
    assert_eq!(first.top(), second.top());
    assert!(first.right() < second.left());
    assert_eq!(first.left(), third.left());
    assert!(third.top() > first.bottom());

    let (_, window) = open(cx, Showing::Shortcuts, PHONE);
    let first = window.debug_bounds("shortcuts-0-0").unwrap();
    let second = window.debug_bounds("shortcuts-1-0").unwrap();
    assert_eq!(first.left(), second.left());
    assert!(second.top() > first.bottom());
    // A bottom sheet, across the window.
    let card = window.debug_bounds("shortcuts").unwrap();
    assert_eq!(card.size.width, px(PHONE));
    // Swiped down rather than closed by a button, and a screen reader has its handle.
    assert!(window.debug_bounds("shortcuts-close").is_none());
    find(&window.a11y_tree(), Role::Button, "Close");
}

#[skaera::test]
fn the_shortcuts_close_button_closes_them(cx: &mut TestAppContext) {
    let (heard, window) = open(cx, Showing::Shortcuts, DESKTOP);
    let close = window.debug_bounds("shortcuts-close").unwrap();
    click(window, close.center());
    assert_eq!(heard.borrow().closes, 1);
    let nodes = window.a11y_tree();
    find(&nodes, Role::Button, "Close");
}

#[test]
fn a_sheet_rises_smoothly_into_place_without_overshooting() {
    let samples: Vec<f32> = (0..=100).map(|i| super::sheet_rise(i as f32 / 100.)).collect();
    // Never past its place, always moving up.
    assert!(samples.iter().all(|&v| v <= 1.), "{samples:?}");
    assert!(samples.windows(2).all(|w| w[1] >= w[0]));
    // Still on its way a third of the way through: not shot up at once...
    assert!(samples[33] < 0.95, "{}", samples[33]);
    // ...and settled by the end.
    assert_eq!(super::sheet_rise(1.), 1.);
    // Coming to rest there, not stopped short of it: each of a tall sheet's
    // last steps is shorter than the one before, down to a point or so.
    let steps: Vec<f32> = (9..=18)
        .map(|i| 700. * (super::sheet_rise(i as f32 / 18.) - super::sheet_rise((i - 1) as f32 / 18.)))
        .collect();
    assert!(steps.windows(2).all(|w| w[1] < w[0]), "{steps:?}");
    assert!(steps.last().is_some_and(|&last| last < 2.), "{steps:?}");
}

/// Closed while it's still coming, a sheet goes from where it had got to,
/// and one there with animations off never moves.
#[test]
fn a_sheet_closed_as_it_comes_goes_from_where_it_is() {
    use super::Rise;
    use crate::motion::Phase;
    let at = |t, leaving| Phase::new(t, leaving);
    let mut rise = Rise::default();
    assert_eq!(rise.sample(Phase::SHOWN, false), (0., false), "there at once");

    crate::motion::advance(std::time::Duration::ZERO);
    let mut rise = Rise::default();
    assert_eq!(rise.sample(at(0., false), false), (1., true));
    crate::motion::advance(std::time::Duration::from_millis(80));
    let (half, moving) = rise.sample(at(0.27, false), false);
    assert!(moving && half > 0.2 && half < 0.9, "{half}");
    // It goes from there, to all the way down.
    let mut last = half;
    for step in 0..=9 {
        let (sunk, _) = rise.sample(at(0.27 * (1. - step as f32 / 9.), true), false);
        assert!(sunk >= last - 0.001, "{sunk} after {last}");
        assert!(step > 0 || (sunk - half).abs() < 0.001);
        last = sunk;
    }
    assert!((last - 1.).abs() < 0.001, "{last}");
    // It outlasts the dialog's own coming, and then rests.
    let mut rise = Rise::default();
    rise.sample(at(0., false), false);
    crate::motion::advance(std::time::Duration::from_millis(330));
    assert!(rise.sample(Phase::SHOWN, false).1);
    crate::motion::advance(std::time::Duration::from_millis(100));
    assert_eq!(rise.sample(Phase::SHOWN, false), (0., false));
}

/// Fingers on the middle of `id` going down by each of `by`, without lifting.
fn fingers_down(window: &mut VisualTestContext, id: &'static str, by: &[f32]) {
    let position = window.debug_bounds(id).unwrap().center();
    for by in by {
        window.simulate_event(skaera::ScrollWheelEvent {
            position,
            delta: skaera::ScrollDelta::Pixels(skaera::point(px(0.), px(*by))),
            touch_phase: skaera::TouchPhase::Moved,
            ..Default::default()
        });
        window.run_until_parked();
    }
}

/// The fingers lifting, still.
fn lift(window: &mut VisualTestContext, id: &'static str) {
    let position = window.debug_bounds(id).unwrap().center();
    // Long enough after they moved to be no flick.
    std::thread::sleep(std::time::Duration::from_millis(120));
    window.simulate_event(skaera::ScrollWheelEvent {
        position,
        touch_phase: skaera::TouchPhase::Ended,
        ..Default::default()
    });
    window.run_until_parked();
}

#[skaera::test]
fn a_swipe_down_closes_a_sheet_and_a_short_one_lets_it_back(cx: &mut TestAppContext) {
    let (heard, window) = open(cx, Showing::Form { enabled: true }, PHONE);
    let shown = window.debug_bounds("rename").unwrap();
    let tenth = f32::from(shown.size.height) / 10.;
    // It keeps to the fingers.
    fingers_down(window, "rename", &[tenth; 3]);
    let pulled = window.debug_bounds("rename").unwrap();
    assert!((f32::from(pulled.top() - shown.top()) - 3. * tenth).abs() <= 1., "{pulled:?}");
    lift(window, "rename");
    assert_eq!(heard.borrow().closes, 0);
    assert_eq!(window.debug_bounds("rename").unwrap(), shown);
    // Most of the way. This app stays open, and has its sheet back.
    fingers_down(window, "rename", &[tenth; 7]);
    assert_eq!(heard.borrow().closes, 0, "not before they lift");
    lift(window, "rename");
    assert_eq!(heard.borrow().closes, 1);
    assert_eq!(window.debug_bounds("rename").unwrap(), shown);
    // Up is nothing, and so is a wheel.
    fingers_down(window, "rename", &[-tenth, -tenth, tenth * 9.]);
    lift(window, "rename");
    assert_eq!((heard.borrow().closes, window.debug_bounds("rename").unwrap()), (1, shown));

    // A dialog that's no sheet stays where it is.
    let (heard, window) = open(cx, Showing::Form { enabled: true }, DESKTOP);
    let shown = window.debug_bounds("rename").unwrap();
    fingers_down(window, "rename", &[60.; 5]);
    lift(window, "rename");
    assert_eq!((heard.borrow().closes, window.debug_bounds("rename").unwrap()), (0, shown));
}

#[skaera::test]
fn what_scrolls_in_a_sheet_does_before_the_sheet_is_pulled(cx: &mut TestAppContext) {
    let (heard, window) = open(cx, Showing::Tall, PHONE);
    let shown = window.debug_bounds("tall").unwrap();
    // Scrolled down, then back to the top and well past it in one go.
    fingers_down(window, "tall", &[-100.; 3]);
    lift(window, "tall");
    let last = window.debug_bounds("last").unwrap();
    fingers_down(window, "tall", &[100.; 7]);
    assert_eq!(window.debug_bounds("tall").unwrap(), shown);
    assert_eq!(window.debug_bounds("last").unwrap().top(), last.top() + px(300.));
    lift(window, "tall");
    assert_eq!(heard.borrow().closes, 0);
    // From the top, it's the sheet's.
    fingers_down(window, "tall", &[100.; 5]);
    assert_eq!(window.debug_bounds("tall").unwrap().top(), shown.top() + px(500.));
    lift(window, "tall");
    assert_eq!(heard.borrow().closes, 1);
}

/// A page that counts how often it's drawn, a row of it that lights, and a
/// dialog over it.
struct Counted {
    opener: skaera::FocusHandle,
    drawn: usize,
    open: bool,
    shown: motion::Presence<()>,
}

impl Render for Counted {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.drawn += 1;
        self.shown.sync(self.open.then_some(&()), motion::animate(cx));
        let style = cx.global::<Style>().clone();
        let dialog = self.shown.shown().map(|(_, phase)| {
            Dialog::new("counted").phase(phase).on_close(|_, _| {}).child("Words").into_any_element()
        });
        let row = div().track_focus(&self.opener).relative().w_full().h(px(40.));
        let lit = crate::press::hover_fill("row", style.hover, 8.);
        div().relative().size_full().child(row.child(lit)).children(dialog)
    }
}

/// What opens over a page, and what lights on it, moves without the page
/// being drawn again: once as it starts, once as it ends.
#[skaera::test]
fn a_dialog_and_a_highlight_leave_the_page_alone(cx: &mut TestAppContext) {
    for size in [skaera::size(px(900.), px(700.)), skaera::size(px(360.), px(700.))] {
        cx.update(|cx| {
            cx.set_global(Style::for_scheme("Inter".into(), false, crate::style::DEFAULT_ACCENT));
            cx.set_animations_enabled(true);
        });
        motion::freeze_clock(Some(std::time::Instant::now()));
        let (view, window) = cx.add_window_view(|_, cx| Counted {
            opener: cx.focus_handle(),
            drawn: 0,
            open: false,
            shown: motion::Presence::new(),
        });
        window.simulate_resize(size);
        let away = skaera::point(px(100.), px(300.));
        window.simulate_mouse_move(away, None, skaera::Modifiers::default());
        // It started on the row, which has gone dark by the time it's back.
        motion::advance(std::time::Duration::from_secs(1));
        window.update(|window, cx| window.run_next_frame(cx));
        window.run_until_parked();
        let mut moves = |what: &str, change: &dyn Fn(&mut VisualTestContext)| {
            let before = view.read_with(window, |view, _| view.drawn);
            change(window);
            let mut frames = 0;
            for _ in 0..40 {
                let asked = motion::frames_requested();
                motion::advance(std::time::Duration::from_millis(16));
                window.update(|window, cx| window.run_next_frame(cx));
                window.run_until_parked();
                frames += usize::from(motion::frames_requested() > asked);
            }
            let drawn = view.read_with(window, |view, _| view.drawn) - before;
            assert!(frames > 1, "{what}: moved for {frames} frames");
            assert!(drawn <= 3, "{what}: the page was drawn {drawn} times");
        };
        moves("lighting", &|window| {
            window.simulate_mouse_move(skaera::point(px(100.), px(20.)), None, skaera::Modifiers::default())
        });
        let open = |open: bool| {
            let view = view.clone();
            move |window: &mut VisualTestContext| {
                view.update(window, |view, cx| {
                    view.open = open;
                    cx.notify();
                })
            }
        };
        moves("opening", &open(true));
        moves("closing", &open(false));
        view.read_with(window, |view, _| assert!(view.shown.shown().is_none()));
        motion::freeze_clock(None);
    }
}

/// A page, and a sheet over it or not.
struct Covered(bool);

impl Render for Covered {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .relative()
            .size_full()
            .child(div().size_full().debug_selector(|| "page".into()))
            .children(self.0.then(|| Dialog::new("sheet").title("New event").sheet(true)))
    }
}

/// It was fitted to what was left over the keyboard, and a month squashed there.
#[skaera::test]
fn the_page_keeps_its_height_behind_a_sheet_with_a_keyboard(cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.set_global(Style::for_scheme("Inter".into(), false, crate::style::DEFAULT_ACCENT));
        cx.set_animations_enabled(false);
    });
    let (view, window) = cx.add_window_view(|_, _| Covered(true));
    let high = |window: &mut VisualTestContext, name| window.debug_bounds(name).unwrap().bottom();
    let keyboard = |window: &VisualTestContext, kept: f32| {
        window.simulate_keyboard(px(kept), size(px(390.), px(800. - kept)));
        window.run_until_parked();
    };
    keyboard(window, 34.);
    assert_eq!(high(window, "page"), px(766.));
    keyboard(window, 300.);
    assert_eq!(high(window, "page"), px(766.), "as it was");
    window.update(|window, _| {
        assert_eq!(window.page_size().height, px(766.));
        assert_eq!(window.viewport_size().height, px(500.));
    });
    assert_eq!(high(window, "sheet"), px(500.), "clear of the keyboard");
    // The sheet has gone, and the keyboard goes after it.
    view.update(window, |view, cx| {
        view.0 = false;
        cx.notify();
    });
    window.run_until_parked();
    keyboard(window, 150.);
    assert_eq!(high(window, "page"), px(766.));
    keyboard(window, 34.);
    assert_eq!(high(window, "page"), px(766.));
    // One for the page itself takes its room from it.
    keyboard(window, 300.);
    assert_eq!(high(window, "page"), px(500.));
}

/// Laid out at each step of a keyboard's way, a sheet over a full page went up in jerks: it's
/// laid out as it sets off and once it's there, and only moved on the way.
#[skaera::test]
fn a_sheet_goes_with_the_keyboard_without_being_drawn(cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.set_global(Style::for_scheme("Inter".into(), false, crate::style::DEFAULT_ACCENT));
    });
    let (_, window) = cx.add_window_view(|_, _| Covered(true));
    window.simulate_keyboard(px(34.), size(px(390.), px(766.)));
    window.run_until_parked();
    assert!(window.simulate_keyboard_slide(None), "it asks to be laid out once");
    let foot = |window: &mut VisualTestContext| window.debug_bounds("sheet").unwrap().bottom();
    // It sets off: laid out where it was.
    window.simulate_keyboard_slide(Some(px(100.)));
    window.simulate_keyboard(px(34.), size(px(390.), px(766.)));
    window.run_until_parked();
    assert_eq!(foot(window), px(766.));
    let shown = |window: &mut VisualTestContext, kept: f32| {
        window.simulate_keyboard_slide(Some(px(kept)));
        window.update(|window, cx| {
            window.run_next_frame(cx);
            let quads = &window.rendered_scene().quads();
            // The sheet's own: what's lowest at its top.
            let tops = quads.iter().filter(|quad| quad.corner_radii.top_left.0 > 10.);
            tops.map(|quad| quad.bounds.top().0).fold(0., f32::max)
        })
    };
    let before = crate::motion::frames_requested();
    let (first, second) = (shown(window, 134.), shown(window, 234.));
    assert_eq!(first - second, 100. * window.update(|window, _| window.scale_factor()));
    assert_eq!(crate::motion::frames_requested(), before, "the window isn't drawn");
    // There: laid out over it.
    window.simulate_keyboard_slide(None);
    window.simulate_keyboard(px(300.), size(px(390.), px(500.)));
    window.run_until_parked();
    assert_eq!(foot(window), px(500.));
}

/// One dialog, and then a taller one in its place: a sheet, or a card.
struct Swaps {
    second: bool,
    sheet: bool,
}

impl Render for Swaps {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let sheet = |id: &'static str, tall: f32| {
            let words = div().flex_none().h(px(tall)).child(id);
            Dialog::new(id).title("Event").sheet(self.sheet).child(words)
        };
        div().relative().size_full().child(match self.second {
            false => sheet("read", 100.),
            true => sheet("edited", 300.),
        })
    }
}

/// It was there in one frame, and the other gone.
#[skaera::test]
fn a_sheet_grows_from_the_one_it_takes_the_place_of(cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.set_global(Style::for_scheme("Inter".into(), false, crate::style::DEFAULT_ACCENT));
    });
    let (view, window) = cx.add_window_view(|_, _| Swaps { second: false, sheet: true });
    window.simulate_resize(size(px(390.), px(766.)));
    window.run_until_parked();
    let top = |window: &mut VisualTestContext| {
        window.update(|window, _| {
            let quads = &window.rendered_scene().quads();
            let tops = quads.iter().filter(|quad| quad.corner_radii.top_left.0 > 10.);
            tops.map(|quad| quad.bounds.top().0).fold(0., f32::max) / window.scale_factor()
        })
    };
    let read = top(window);
    crate::motion::freeze_clock(Some(std::time::Instant::now()));
    view.update(window, |view, cx| {
        view.second = true;
        cx.notify();
    });
    window.run_until_parked();
    assert_eq!(top(window), read, "from where it was");
    let mut tops = Vec::new();
    for _ in 0..90 {
        crate::motion::advance(std::time::Duration::from_millis(16));
        window.update(|window, cx| window.run_next_frame(cx));
        window.run_until_parked();
        tops.push(top(window));
    }
    crate::motion::freeze_clock(None);
    assert!(tops[3] < read && tops[3] > read - 199., "on its way: {tops:?}");
    assert_eq!(tops.last(), Some(&(read - 200.)));
}

/// On a wide window too, about its middle, and the window isn't drawn again for each step.
#[skaera::test]
fn a_card_grows_from_the_one_it_takes_the_place_of(cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.set_global(Style::for_scheme("Inter".into(), false, crate::style::DEFAULT_ACCENT));
    });
    let (view, window) = cx.add_window_view(|_, _| Swaps { second: false, sheet: false });
    window.simulate_resize(size(px(1000.), px(766.)));
    window.run_until_parked();
    // The card's top and foot, as it's painted.
    let card = |window: &mut VisualTestContext| {
        window.update(|window, _| {
            let scale = window.scale_factor();
            let quads = &window.rendered_scene().quads();
            let mut cards = quads.iter().filter(|quad| {
                let edged = quad.border_widths.top.0 > 0. && quad.border_color.a > 0.;
                edged && quad.bounds.size.width.0 > 300. * scale
            });
            let bounds = cards.next().expect("the card").bounds;
            // At rest its outline is painted a side at a time.
            assert!(cards.all(|quad| quad.bounds == bounds), "one card");
            (bounds.top().0 / scale, bounds.bottom().0 / scale)
        })
    };
    let read = card(window);
    crate::motion::freeze_clock(Some(std::time::Instant::now()));
    view.update(window, |view, cx| {
        view.second = true;
        cx.notify();
    });
    window.run_until_parked();
    assert_eq!(card(window), read, "from where it was");
    let mut seen = Vec::new();
    for _ in 0..90 {
        crate::motion::advance(std::time::Duration::from_millis(16));
        window.update(|window, cx| window.run_next_frame(cx));
        window.run_until_parked();
        seen.push(card(window));
    }
    crate::motion::freeze_clock(None);
    let (top, foot) = seen[3];
    assert!(top < read.0 && top > read.0 - 99., "on its way: {seen:?}");
    assert!((read.0 - top - (foot - read.1)).abs() <= 1., "about its middle: {seen:?}");
    assert_eq!(seen.last(), Some(&(read.0 - 100., read.1 + 100.)));
}

/// Closed and shown again before it has faded away, it has the keyboard again.
#[skaera::test]
fn a_dialog_shown_again_as_it_goes_takes_the_keyboard(cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.set_global(Style::for_scheme("Inter".into(), false, crate::style::DEFAULT_ACCENT));
        cx.set_animations_enabled(true);
    });
    motion::freeze_clock(Some(std::time::Instant::now()));
    let (view, window) = cx.add_window_view(|_, cx| Counted {
        opener: cx.focus_handle(),
        drawn: 0,
        open: false,
        shown: motion::Presence::new(),
    });
    window.run_until_parked();
    let role = |window: &mut VisualTestContext| focused(window).map(|(role, _)| role);
    let opener = view.read_with(window, |view, _| view.opener.clone());
    window.update(|window, _| window.focus(&opener));
    window.run_until_parked();
    let show = |open: bool, window: &mut VisualTestContext| {
        view.update(window, |view, cx| {
            view.open = open;
            cx.notify();
        });
        window.run_until_parked();
        motion::advance(std::time::Duration::from_millis(48));
        window.update(|window, cx| window.run_next_frame(cx));
        window.run_until_parked();
    };
    show(true, window);
    assert_eq!(role(window), Some(Role::Dialog));
    // Finish opening before reversing the animation. At the first instant
    // there's nothing on screen yet to fade away.
    motion::advance(std::time::Duration::from_secs(1));
    window.update(|window, cx| window.run_next_frame(cx));
    window.run_until_parked();
    show(false, window);
    view.read_with(window, |view, _| assert!(view.shown.shown().is_some(), "still going"));
    window.update(|window, _| assert!(opener.is_focused(window)));
    show(true, window);
    assert_eq!(role(window), Some(Role::Dialog));
    motion::freeze_clock(None);
}

/// A form whose action can't be undone, or an alert with no answer to start on but
/// the one that can't be.
struct Deleting {
    heard: Shared,
    alert: bool,
}

impl Render for Deleting {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let (answer, close, act) = (self.heard.clone(), self.heard.clone(), self.heard.clone());
        let dialog = match self.alert {
            true => AlertDialog::new("delete", "Delete 3 files?")
                .response("delete", "Delete", ResponseAppearance::Destructive)
                .default_response("delete")
                // No such answer.
                .close_response("cancel")
                .on_response(move |id, _, _| answer.borrow_mut().responses.push(id.clone()))
                .into_any_element(),
            false => Dialog::new("delete")
                .title("Delete Account")
                .cancel("Cancel")
                .action("delete-action", "Delete", ResponseAppearance::Destructive)
                .on_action(move |_, _| act.borrow_mut().actions += 1)
                .on_close(move |_, _| close.borrow_mut().closes += 1)
                .child("Everything in it goes too.")
                .into_any_element(),
        };
        div().relative().size_full().child(dialog)
    }
}

#[skaera::test]
fn enter_as_it_opens_never_does_what_cant_be_undone(cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.set_global(Style::for_scheme("Inter".into(), false, crate::style::DEFAULT_ACCENT));
        cx.set_animations_enabled(false);
    });
    // A form starts on Cancel, as an alert does.
    let heard = Shared::default();
    let (_, window) = cx.add_window_view(|_, _| Deleting { heard: heard.clone(), alert: false });
    window.run_until_parked();
    assert_eq!(focused(window), Some((Role::Button, "Cancel".into())));
    window.simulate_keystrokes("enter");
    window.run_until_parked();
    assert_eq!((heard.borrow().actions, heard.borrow().closes), (0, 1));
    // Its action is still a Tab and Enter, or a press, away.
    let action = window.debug_bounds("delete-action").unwrap();
    click(window, action.center());
    assert_eq!(heard.borrow().actions, 1);
    // An alert with nowhere else to start has the keyboard itself, and Enter
    // there gives nothing.
    let heard = Shared::default();
    let (_, window) = cx.add_window_view(|_, _| Deleting { heard: heard.clone(), alert: true });
    window.run_until_parked();
    assert_eq!(focused(window), Some((Role::AlertDialog, "Delete 3 files?".into())));
    window.simulate_keystrokes("enter");
    window.run_until_parked();
    assert!(heard.borrow().responses.is_empty());
    let delete = window.debug_bounds("delete").unwrap();
    click(window, delete.center());
    assert_eq!(heard.borrow().responses, ["delete"]);
}

struct Writing([skaera::Entity<crate::TextInput>; 2]);

impl Render for Writing {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let field = |i: usize, name: &'static str| {
            div().flex_none().h(px(40.)).debug_selector(move || name.into()).child(self.0[i].clone())
        };
        div().size_full().child(
            Dialog::new("editor")
                .initial_focus(&skaera::Focusable::focus_handle(self.0[0].read(cx), cx))
                .title("Edit")
                .sheet(true)
                .child(div().flex_none().h(px(480.)))
                .child(field(0, "location"))
                .child(div().flex_none().h(px(140.)))
                .child(field(1, "notes")),
        )
    }
}

#[skaera::test]
fn opening_a_form_only_focuses_its_field_with_a_hardware_keyboard(cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.set_global(Style::for_scheme("Inter".into(), false, crate::style::DEFAULT_ACCENT));
        cx.set_animations_enabled(false);
    });
    for phone in [true, false] {
        let (_, window) = cx.add_window_view(|_, _| skaera::Empty);
        if phone {
            window.simulate_typing_on_screen();
        }
        let view = window.update(|window, cx| {
            window.replace_root(cx, |_, cx| {
                Writing(["Location", "Notes"].map(|name| cx.new(|cx| crate::TextInput::new("", name, cx))))
            })
        });
        window.run_until_parked();
        let first = view.read_with(window, |view, cx| skaera::Focusable::focus_handle(view.0[0].read(cx), cx));
        window.update(|window, _| assert_eq!(first.is_focused(window), !phone));
    }
}

#[skaera::test]
fn a_sheet_reveals_the_field_when_the_keyboard_rises_and_when_focus_moves(cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.set_global(Style::for_scheme("Inter".into(), false, crate::style::DEFAULT_ACCENT));
        cx.set_animations_enabled(false);
    });
    let (view, window) = cx.add_window_view(|_, cx| {
        Writing(["Location", "Notes"].map(|name| cx.new(|cx| crate::TextInput::new("", name, cx))))
    });
    window.simulate_typing_on_screen();
    window.simulate_keyboard(px(34.), size(px(390.), px(766.)));
    window.run_until_parked();
    let fields = view.read_with(window, |view, _| view.0.clone());
    for (i, name) in ["location", "notes"].into_iter().enumerate() {
        window.update(|window, cx| window.focus(&skaera::Focusable::focus_handle(fields[i].read(cx), cx)));
        window.run_until_parked();
        if i == 0 {
            assert!(window.debug_bounds(name).unwrap().bottom() > px(500.));
            window.simulate_keyboard(px(300.), size(px(390.), px(500.)));
            window.run_until_parked();
        }
        window.update(|window, cx| window.run_next_frame(cx));
        window.run_until_parked();
        let bounds = window.debug_bounds(name).unwrap();
        assert!(bounds.top() >= px(56.) && bounds.bottom() <= px(500.), "{name}: {bounds:?}");
    }
    // Looking back at the rest of the form shouldn't lose the focus or
    // snap back to the field until the next edit.
    fingers_down(window, "editor", &[100.]);
    lift(window, "editor");
    assert!(window.debug_bounds("notes").unwrap().bottom() > px(500.));
    window.simulate_input("a");
    window.run_until_parked();
    window.update(|window, cx| window.run_next_frame(cx));
    window.run_until_parked();
    assert!(window.debug_bounds("notes").unwrap().bottom() <= px(500.));
}

struct Viewer;

impl Render for Viewer {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Dialog::new("viewer").full_window().title("Picture").close_button(true)
    }
}

#[skaera::test]
fn viewer_fills_the_client_area_even_at_sheet_widths(cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.set_global(Style::for_scheme("Inter".into(), false, crate::style::DEFAULT_ACCENT));
        cx.set_animations_enabled(false);
    });
    let (_, window) = cx.add_window_view(|_, _| Viewer);
    // A tiling compositor may negotiate server decorations after the first frame.
    window.update(|window, _| {
        window.request_decorations(skaera::WindowDecorations::Client);
        crate::window::set_inset(true, window);
        assert!(window.client_inset().unwrap() > px(0.));
        window.request_decorations(skaera::WindowDecorations::Server);
        crate::window::set_inset(crate::window::floating(window), window);
    });
    for width in [390., 1100.] {
        let viewport = size(px(width), px(700.));
        window.simulate_resize(viewport);
        window.run_until_parked();
        assert_eq!(window.debug_bounds("viewer").unwrap().size, viewport);
        assert!(window.debug_bounds("sheet-handle").is_none());
    }
}
