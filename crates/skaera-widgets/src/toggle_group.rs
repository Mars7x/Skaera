//! A toggle group: a few [`Toggle`]s side by side in a rounded track, one
//! active.
//!
//! The active toggle's fill slides from one to the next. It can also be held and
//! slid along the others, or thrown, as a view switcher's: the one it's let go
//! on is activated, and Escape puts it back. The others light under the pointer
//! and spring on a press, as the chips do ([`crate::Button`]).
//!
//! Screen readers hear a radio group (named by [`ToggleGroup::label`]) of
//! radio buttons, each saying whether it's the active one and its place in the
//! group. Each toggle is a Tab stop; with [`ToggleGroup::on_activate`], Left
//! and Right move the focus to the toggle before or after (past either end, and
//! Up and Down, on to what's beside the group, as every arrow not taken), and
//! Home and End to the first and last. Only Enter and Space activate the focused
//! toggle: passing one by changes nothing.

use crate::button::rim;
use crate::navigation::view_switcher::slid_colour;
use crate::press::ROUND;
use crate::slide::Slide;

/// Between the track's edge and its toggles.
pub(crate) const EDGE: f32 = 3.;
/// A toggle's corners: concentric with its track's, inside its edge.
pub(crate) const INNER: f32 = radius::HIGHLIGHT - EDGE;
use crate::style::{Style, radius, text};
use skaera::prelude::*;
use skaera::{App, Div, Haptic, SharedString, Stateful, Window, div, px};
use std::rc::Rc;

type ActivateHandler = Rc<dyn Fn(&usize, &mut Window, &mut App) + 'static>;

/// One choice in a [`ToggleGroup`]: its name (its element id and debug
/// selector too) and what it reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Toggle {
    pub name: SharedString,
    pub label: SharedString,
}

impl Toggle {
    pub fn new(name: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Toggle {
            name: name.into(),
            label: label.into(),
        }
    }
}

/// A toggle group: its toggles, which one's active, and what activating one
/// does.
#[derive(IntoElement)]
pub struct ToggleGroup {
    id: SharedString,
    label: Option<SharedString>,
    toggles: Vec<Toggle>,
    active: usize,
    on_activate: Option<ActivateHandler>,
    round: bool,
    touch: bool,
}

impl ToggleGroup {
    pub fn new(id: impl Into<SharedString>) -> Self {
        ToggleGroup {
            id: id.into(),
            label: None,
            toggles: Vec::new(),
            active: 0,
            on_activate: None,
            round: false,
            touch: false,
        }
    }

    /// A capsule track holding capsule toggles, rather than rounded as every
    /// control is.
    pub fn round(mut self) -> Self {
        self.round = true;
        self
    }

    /// Sized for a touchscreen.
    pub fn touch(mut self, touch: bool) -> Self {
        self.touch = touch;
        self
    }

    /// Adds a toggle, after any earlier one.
    pub fn toggle(mut self, toggle: Toggle) -> Self {
        self.toggles.push(toggle);
        self
    }

    /// What screen readers call the group: what's being chosen.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Which toggle is active, counting from 0; past the last, none is.
    pub fn active(mut self, index: usize) -> Self {
        self.active = index;
        self
    }

    /// What activating a toggle does (a click, Enter or Space, or letting go of
    /// the fill on it): called with its index. Taken by reference, so `cx.listener` makes one. Without it,
    /// the arrow keys are left to the app.
    pub fn on_activate(
        mut self,
        handler: impl Fn(&usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_activate = Some(Rc::new(handler));
        self
    }

    /// The group drawn in `style`.
    pub fn build(self, style: &Style) -> Stateful<Div> {
        self.build_with(style, |_, toggle| toggle)
    }

    /// The group drawn in `style`, each toggle passed through `each` (with
    /// its index) on its way in: for an app to give it a focus ring
    /// ([`crate::focus::Ring::toggle`]), a width, or a handler of its own.
    pub fn build_with(
        self,
        style: &Style,
        mut each: impl FnMut(usize, Stateful<Div>) -> Stateful<Div>,
    ) -> Stateful<Div> {
        let ToggleGroup {
            id,
            label,
            toggles,
            active,
            on_activate,
            round,
            touch,
        } = self;
        // A toggle's corners and the track's.
        let (inner, outer) = if round {
            (ROUND, ROUND)
        } else {
            (INNER, INNER + EDGE)
        };
        let rounded = |element: Stateful<Div>, corners: f32| {
            if corners == ROUND {
                element.rounded_full()
            } else {
                element.rounded(px(corners))
            }
        };
        // Shades of whatever it's on, so its track shows on a card as it does
        // on the page: a card is the same grey as any track of its own.
        let style = &style.over_art();
        let count = toggles.len();
        // The active one's fill slides from one to the next.
        let slide = Slide::tabs(vec![true; count], active, None);
        // In high contrast it has a rim, drawn with it.
        let filled = slide
            .fill(format!("{id}-slide"), style.selected, inner, style.rim)
            .on_slide(slid_colour(style), on_activate.clone());
        let toggles = toggles.into_iter().enumerate().map(|(index, toggle)| {
            let Toggle { name, label } = toggle;
            let chosen = index == active;
            let element = div()
                .id(name.clone())
                .tab_index(0)
                .role(skaera::Role::RadioButton)
                .aria_label(label.clone())
                .aria_toggled(if chosen {
                    skaera::Toggled::True
                } else {
                    skaera::Toggled::False
                })
                .aria_position_in_set(index + 1)
                .aria_size_of_set(count)
                .relative()
                // As wide as its label, sharing out any room the track has
                // spare; squeezed, never past the track (its label
                // truncates).
                .flex_auto()
                .min_w_0()
                // To touch, the track is as tall as a chip.
                .h(px(if touch { 40. - 2. * EDGE } else { 28. }))
                .px(px(6.))
                .flex()
                .items_center()
                .justify_center()
                .map(|toggle| rounded(toggle, inner))
                .text_size(text::SECONDARY.px())
                .child(slide.place(index))
                .child(slide.item(
                    index,
                    name.to_string(),
                    style.hover,
                    inner,
                ))
                .child(slide.ink(
                    index,
                    name.to_string(),
                    style.muted,
                    style.text,
                    div().relative().truncate().child(label),
                ))
                .when_some(on_activate.clone(), |toggle, activate| {
                    let slide = slide.clone();
                    toggle
                        .on_click(move |event, window, cx| {
                            if slide.clicked(event) {
                                if !slide.is_on(index) {
                                    window.haptic(Haptic::Click);
                                }
                                activate(&index, window, cx);
                            }
                        })
                        .on_key_down(move |event, window, cx| {
                            if event.keystroke.modifiers.modified() {
                                return;
                            }
                            let last = count.saturating_sub(1);
                            // Along the group; past either end, and up or
                            // down, the arrow goes on to what's beside it
                            // (`Window::focus_toward`).
                            let to = match event.keystroke.key.as_str() {
                                "left" if index > 0 => index - 1,
                                "right" if index < last => index + 1,
                                "home" => 0,
                                "end" => last,
                                _ => return,
                            };
                            cx.stop_propagation();
                            crate::navigation::move_focus(index, to, window);
                        })
                });
            each(index, element)
        });
        div()
            .id(id)
            .role(skaera::Role::RadioGroup)
            .when_some(label, |group, label| group.aria_label(label))
            .relative()
            .p(px(EDGE))
            .flex()
            .gap(px(2.))
            .map(|track| rounded(track, outer))
            .bg(style.inset)
            .map(|track| rim(track, style))
            .child(filled)
            .children(toggles.collect::<Vec<_>>())
    }
}

impl RenderOnce for ToggleGroup {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        self.build(cx.global::<Style>())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use skaera::{
        Context, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Render, TestAppContext,
    };

    #[derive(Default)]
    struct Choice {
        chosen: usize,
        drawn: usize,
    }

    impl Render for Choice {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.drawn += 1;
            let style = cx.global::<Style>().clone();
            let view = cx.entity().downgrade();
            div().w(px(300.)).child(
                ToggleGroup::new("clicks")
                    .label("Open items with")
                    .toggle(Toggle::new("single", "Single click"))
                    .toggle(Toggle::new("double", "Double click"))
                    .toggle(Toggle::new("hover", "Hover"))
                    .active(self.chosen)
                    .on_activate(move |&index, _, cx| {
                        view.update(cx, |choice, cx| {
                            choice.chosen = index;
                            cx.notify();
                        })
                        .ok();
                    })
                    .build_with(&style, |index, toggle| {
                        toggle.debug_selector(move || format!("segment-{index}"))
                    }),
            )
        }
    }

    /// The fill slides, and the words' colours follow it, without the window
    /// being drawn for each frame.
    #[skaera::test]
    fn the_fill_slides_without_the_window_being_drawn(cx: &mut TestAppContext) {
        use crate::motion;
        use std::time::Duration;
        cx.update(|cx| {
            cx.set_animations_enabled(true);
            cx.set_global(Style::for_scheme("Inter".into(), false, crate::style::DEFAULT_ACCENT))
        });
        motion::freeze_clock(Some(motion::now()));
        let (view, window) = cx.add_window_view(|_, _| Choice::default());
        // Whether the fill is just where toggle `index` is.
        let filled = |index: usize, window: &mut skaera::VisualTestContext| {
            let name = ["segment-0", "segment-1", "segment-2"][index];
            let place = window.debug_bounds(name).expect("a toggle");
            window.update(|window, _| {
                let place = place.scale(window.scale_factor());
                let mut fills = window.rendered_scene().fills();
                fills.any(|(at, _)| {
                    (at.left().0 - place.left().0).abs() < 1.
                        && (at.right().0 - place.right().0).abs() < 1.
                })
            })
        };
        window.run_until_parked();
        assert!(filled(0, window));
        view.update(window, |choice, cx| {
            choice.chosen = 2;
            cx.notify();
        });
        window.run_until_parked();
        let drawn = view.update(window, |choice, _| choice.drawn);
        assert!(!filled(2, window), "on its way");
        for _ in 0..60 {
            motion::advance(Duration::from_millis(16));
            window.update(|window, cx| window.run_next_frame(cx));
        }
        assert!(filled(2, window) && !filled(0, window), "there");
        assert_eq!(view.update(window, |choice, _| choice.drawn), drawn);
        motion::freeze_clock(None);
    }

    /// Choosing another slides the fill there over a few frames, then
    /// nothing moves; with the desktop's animations off it's simply there.
    #[skaera::test]
    fn the_fill_slides_to_the_chosen_toggle_and_rests(cx: &mut TestAppContext) {
        use crate::motion;
        use std::time::Duration;
        for animated in [true, false] {
            cx.update(|cx| {
                cx.set_animations_enabled(animated);
                cx.set_global(Style::for_scheme(
                    "Inter".into(),
                    false,
                    crate::style::DEFAULT_ACCENT,
                ))
            });
            motion::freeze_clock(Some(motion::now()));
            let (view, window) = cx.add_window_view(|_, _| Choice::default());
            let draw = |window: &mut skaera::VisualTestContext| {
                motion::advance(Duration::from_millis(16));
                let before = motion::frames_requested();
                window.update(|window, _| window.refresh());
                window.run_until_parked();
                motion::frames_requested() > before
            };
            for _ in 0..3 {
                draw(window);
            }
            assert!(!draw(window), "at rest");
            view.update(window, |choice, cx| {
                choice.chosen = 2;
                cx.notify();
            });
            window.run_until_parked();
            let frames = (0..90).take_while(|_| draw(window)).count();
            match animated {
                true => assert!((10..60).contains(&frames), "{frames}"),
                false => assert!(frames <= 1, "{frames}"),
            }
            assert!(!draw(window), "there, still");
            motion::freeze_clock(None);
        }
    }

    #[skaera::test]
    fn a_click_on_a_toggle_activates_it(cx: &mut TestAppContext) {
        cx.update(|cx| {
            cx.set_global(Style::for_scheme(
                "Inter".into(),
                false,
                crate::style::DEFAULT_ACCENT,
            ))
        });
        let (view, window) = cx.add_window_view(|_, _| Choice::default());
        window.run_until_parked();
        let first = window.debug_bounds("segment-0").unwrap();
        let second = window.debug_bounds("segment-1").unwrap();
        // The two share the track evenly.
        assert_eq!(first.size, second.size);
        let at = second.center();
        window.simulate_event(MouseDownEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: Modifiers::default(),
            click_count: 1,
            first_mouse: false,
        });
        window.simulate_event(MouseUpEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: Modifiers::default(),
            click_count: 1,
        });
        window.run_until_parked();
        view.read_with(window, |choice, _| assert_eq!(choice.chosen, 1));
    }

    /// Slid by hand it's let go on another, which is told of once. Put back
    /// where it was, nothing is.
    #[skaera::test]
    fn its_fill_can_be_slid_along(cx: &mut TestAppContext) {
        let style = Style::for_scheme("Inter".into(), false, crate::style::DEFAULT_ACCENT);
        cx.update(|cx| cx.set_global(style));
        let (view, window) = cx.add_window_view(|_, _| Choice::default());
        window.run_until_parked();
        let [first, last] = ["segment-0", "segment-2"]
            .map(|name| window.debug_bounds(name).unwrap().center());
        let (left, none) = (MouseButton::Left, Modifiers::default());
        for (from, to, ends) in [(first, last, 2), (last, last, 2), (last, first, 0)] {
            window.simulate_mouse_down(from, left, none);
            for at in [first + (last - first) * 0.5, to] {
                window.simulate_mouse_move(at, left, none);
                window.run_until_parked();
                let chosen = view.read_with(window, |choice, _| choice.chosen);
                assert_ne!((chosen, from == to), (ends, false), "only once it's let go");
            }
            std::thread::sleep(std::time::Duration::from_millis(80));
            window.simulate_mouse_up(to, left, none);
            window.run_until_parked();
            view.read_with(window, |choice, _| assert_eq!(choice.chosen, ends));
        }
        // The focus goes with it, for the arrows to go on from there.
        let focused = window.update(|window, _| window.focused_bounds());
        assert!(focused.is_some_and(|at| at.contains(&first)), "{focused:?}");
        // The next click is one.
        window.simulate_click(last, none);
        window.run_until_parked();
        view.read_with(window, |choice, _| assert_eq!(choice.chosen, 2));
    }

    struct Narrow;

    impl Render for Narrow {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let style = cx.global::<Style>().clone();
            div().w(px(220.)).child(
                ToggleGroup::new("status")
                    .toggle(Toggle::new("online", "Online"))
                    .toggle(Toggle::new("away", "Away"))
                    .toggle(Toggle::new("busy", "Busy"))
                    .toggle(Toggle::new("offline", "Offline"))
                    .active(3)
                    .build_with(&style, |index, segment| {
                        segment.debug_selector(move || format!("status-{index}"))
                    })
                    .debug_selector(|| "status".into()),
            )
        }
    }

    #[skaera::test]
    fn toggles_stay_inside_a_narrow_track(cx: &mut TestAppContext) {
        cx.update(|cx| {
            cx.set_global(Style::for_scheme(
                "Inter".into(),
                false,
                crate::style::DEFAULT_ACCENT,
            ))
        });
        let (_, window) = cx.add_window_view(|_, _| Narrow);
        window.run_until_parked();
        let track = window.debug_bounds("status").unwrap();
        let last = window.debug_bounds("status-3").unwrap();
        assert!(track.right() <= px(220.) + px(0.5), "{track:?}");
        assert!(last.right() <= track.right(), "{last:?} past {track:?}");
    }

    struct Loose;

    impl Render for Loose {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let style = cx.global::<Style>().clone();
            // In a row whose end sizes to what it holds, as a settings row's.
            div().w(px(600.)).flex().child(div().flex_1()).child(
                ToggleGroup::new("open")
                    .toggle(Toggle::new("single", "Single click"))
                    .toggle(Toggle::new("double", "Double click"))
                    // Each its own width, as Jellyfiche gives them.
                    .build_with(&style, |index, segment| {
                        segment
                            .debug_selector(move || format!("open-{index}"))
                            .flex_none()
                            .w(px(104.))
                    })
                    .flex_none(),
            )
        }
    }

    #[skaera::test]
    fn a_toggle_given_a_width_keeps_it(cx: &mut TestAppContext) {
        cx.update(|cx| {
            cx.set_global(Style::for_scheme(
                "Inter".into(),
                false,
                crate::style::DEFAULT_ACCENT,
            ))
        });
        let (_, window) = cx.add_window_view(|_, _| Loose);
        window.run_until_parked();
        for selector in ["open-0", "open-1"] {
            let segment = window.debug_bounds(selector).unwrap();
            assert_eq!(segment.size.width, px(104.), "{segment:?}");
        }
    }

    fn open_choice(
        cx: &mut TestAppContext,
    ) -> (skaera::Entity<Choice>, &mut skaera::VisualTestContext) {
        cx.update(|cx| {
            cx.set_global(Style::for_scheme(
                "Inter".into(),
                false,
                crate::style::DEFAULT_ACCENT,
            ))
        });
        let (view, window) = cx.add_window_view(|_, _| Choice::default());
        window.run_until_parked();
        (view, window)
    }

    #[skaera::test]
    fn screen_readers_hear_a_radio_group(cx: &mut TestAppContext) {
        use crate::a11y_tests::{all, find};
        use skaera::{Role, Toggled};
        let (_, window) = open_choice(cx);
        let nodes = window.a11y_tree();
        let group = find(&nodes, Role::RadioGroup, "Open items with");
        assert_eq!(group.children().len(), 3);
        let toggles = all(&nodes, Role::RadioButton);
        assert_eq!(toggles.len(), 3);
        let single = find(&nodes, Role::RadioButton, "Single click");
        assert_eq!(single.toggled(), Some(Toggled::True));
        assert_eq!(
            (single.position_in_set(), single.size_of_set()),
            (Some(1), Some(3))
        );
        let hover = find(&nodes, Role::RadioButton, "Hover");
        assert_eq!(hover.toggled(), Some(Toggled::False));
        assert_eq!(hover.position_in_set(), Some(3));
        // Each is a Tab stop, pressed by a click (Enter and Space).
        assert!(toggles.iter().all(|toggle| {
            toggle.supports_action(skaera::AccessibleAction::Focus)
                && toggle.supports_action(skaera::AccessibleAction::Click)
        }));
    }

    #[skaera::test]
    fn arrows_move_along_the_group_and_activate_nothing(cx: &mut TestAppContext) {
        use crate::a11y_tests::focused;
        use skaera::Role;
        let (view, window) = open_choice(cx);
        let chosen =
            |window: &mut skaera::VisualTestContext| view.read_with(window, |c, _| c.chosen);
        window.update(|window, _| window.focus_next());
        assert_eq!(
            focused(window),
            Some((Role::RadioButton, "Single click".into()))
        );
        window.simulate_keystrokes("right");
        assert_eq!(chosen(window), 0);
        assert_eq!(
            focused(window),
            Some((Role::RadioButton, "Double click".into()))
        );
        window.simulate_keystrokes("enter");
        assert_eq!(chosen(window), 1);
        window.simulate_keystrokes("right");
        assert_eq!(chosen(window), 1);
        assert_eq!(focused(window), Some((Role::RadioButton, "Hover".into())));
        // Past the last, and up or down, the arrow isn't the group's: it
        // goes on to what's beside it (nothing, here), choosing nothing.
        window.simulate_keystrokes("right");
        window.simulate_keystrokes("down");
        assert_eq!(chosen(window), 1);
        assert_eq!(focused(window), Some((Role::RadioButton, "Hover".into())));
        window.simulate_keystrokes("home");
        assert_eq!(focused(window), Some((Role::RadioButton, "Single click".into())));
        window.simulate_keystrokes("end");
        assert_eq!(focused(window), Some((Role::RadioButton, "Hover".into())));
        assert_eq!(chosen(window), 1);
        window.simulate_keystrokes("space");
        assert_eq!(chosen(window), 2);
    }

    /// The track shows on whatever the group is on: a dialog's card, whose
    /// grey it once was, as well as the page.
    #[skaera::test]
    fn its_track_shows_on_a_card(cx: &mut TestAppContext) {
        for light in [false, true] {
            cx.update(|cx| {
                cx.set_global(
                    Style::for_scheme("Inter".into(), light, crate::style::DEFAULT_ACCENT)
                        .raised(),
                );
            });
            let (_, window) = cx.add_window_view(|_, _| Choice::default());
            window.run_until_parked();
            let track = window.debug_bounds("segment-0").unwrap();
            window.update(|window, cx| {
                let scale = window.scale_factor();
                let around = track.scale(scale);
                let card = cx.global::<Style>().sidebar;
                let (_, colour) = window
                    .rendered_scene()
                    .fills()
                    .find(|(bounds, _)| {
                        bounds.origin.x < around.origin.x
                            && bounds.size.width > around.size.width * 2.
                    })
                    .expect("a track");
                let shown = card.blend(colour);
                assert!((shown.l - card.l).abs() > 0.02, "{shown:?} on {card:?}");
            });
        }
    }
}
