//! On/off switches.
//!
//! The thumb stretches through the middle of a 56 × 28 track.
//! Both ends follow one critically damped spring, including on reversal.
//! Under the pointer, on the switch or anywhere on its row
//! ([`Switch::row_hover`]), the track takes a faint tint of the text colour;
//! the row itself stays plain.
//!
//! The knob can be slid across too, by a pointer or a finger: it goes as far as
//! that does, and turns the switch over if it's let go on the other side. One
//! that a row draws is slid from the switch, not from the rest of the row.
//!
//! The switch keeps its spring in Skaera's element state, under its id: an
//! app only says whether it's on.

use crate::motion::{self, SwitchSpring, Track};
use crate::slide::{KNOB_TRAVEL, Knob};
use crate::style::Style;
use skaera::prelude::*;
use skaera::{
    App, BorderStyle, Bounds, Div, ElementId, Haptic, HitboxBehavior, Hsla, MouseMoveEvent, Pixels,
    SharedString, Stateful, Window, canvas, div, point, px, quad, size, transparent_black,
};
use std::cell::Cell;
use std::rc::Rc;

/// How strongly a hovered switch's track takes the text colour.
pub const HOVER_TINT: f32 = 0.1;

/// Whether the pointer is over a switch's row, as [`hover_probe`] finds it,
/// for the switch to show. Made afresh for each frame's row.
pub type SwitchHover = Rc<Cell<bool>>;

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// How many times a switch has been painted tinted for hover.
    static TINTED: Cell<usize> = const { Cell::new(0) };
}

/// How many times a switch has been painted tinted for hover on this
/// thread, for tests.
#[cfg(any(test, feature = "test-support"))]
pub fn tinted_paints() -> usize {
    TINTED.with(Cell::get)
}

/// Notes into `hover` whether the pointer is over the row it fills. Put it
/// first in a `relative` row, so it paints before the switch does: a row
/// whose control is a switch lights the switch, not itself.
pub fn hover_probe(hover: SwitchHover) -> impl IntoElement {
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |_, hitbox, window, _| {
            let hovered = hitbox.is_hovered(window);
            // The keyboard on the row lights the switch as the pointer does.
            hover.set(hovered || crate::focus::keyboard_on(hitbox.bounds, window));
            redraw_on_hover_change(hitbox, hovered, window);
        },
    )
    .absolute()
    .inset_0()
}

/// Draws again once the pointer comes onto or leaves `hitbox`, which was
/// `hovered` as it was drawn: hover is known at paint, and Skaera redraws on
/// a hover change only for an element with a hover style.
fn redraw_on_hover_change(hitbox: skaera::Hitbox, hovered: bool, window: &mut Window) {
    window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, _| {
        if phase.bubble() && hitbox.is_hovered(window) != hovered {
            window.refresh();
        }
    });
}

// Stretch equally about the travelling centre. The rounded peak keeps
// the trailing edge continuous when the thumb crosses halfway.
fn thumb(progress: f32) -> (f32, f32) {
    let rounding = 8. / 63.;
    let half = KNOB_TRAVEL * (0.5_f32.hypot(rounding) - (progress - 0.5).hypot(rounding));
    (4. + KNOB_TRAVEL * progress - half, 30. + 2. * half)
}

type ToggleHandler = Rc<dyn Fn(&bool, &mut Window, &mut App) + 'static>;

/// An on/off switch.
///
/// With [`Switch::on_toggle`], it's a control of its own: it takes focus,
/// is announced as a switch, and a click turns it over. Without, it's drawn
/// for a row that does all that and speaks for it.
#[derive(IntoElement)]
pub struct Switch {
    id: SharedString,
    on: bool,
    hover: Option<SwitchHover>,
    label: Option<SharedString>,
    on_toggle: Option<ToggleHandler>,
    on_slide: Option<ToggleHandler>,
}

impl Switch {
    /// Radius of the track and its keyboard highlight.
    pub const RADIUS: f32 = 14.;

    /// The switch called `id`, on or off. A switch seen for the first time
    /// starts at rest; after that, a change slides.
    pub fn new(id: impl Into<SharedString>, on: bool) -> Self {
        Switch {
            id: id.into(),
            on,
            hover: None,
            label: None,
            on_toggle: None,
            on_slide: None,
        }
    }

    /// Tinted while `hover` says the pointer is on its row ([`hover_probe`]).
    pub fn row_hover(mut self, hover: SwitchHover) -> Self {
        self.hover = Some(hover);
        self
    }

    /// What sliding its knob over does, for a switch on a row that takes the
    /// clicks and speaks for it: as [`Switch::on_toggle`], which does this too.
    /// The row hears no click from a press that slid the knob.
    pub(crate) fn on_slide(
        mut self,
        handler: impl Fn(&bool, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_slide = Some(Rc::new(handler));
        self
    }

    /// What screen readers call it.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// What turning it over does, by a click, a key or sliding its knob: called
    /// with whether it's now on. Taken by reference, so `cx.listener` makes one.
    pub fn on_toggle(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(handler));
        self
    }

    /// The switch drawn in `style`.
    pub fn build(self, style: &Style) -> Stateful<Div> {
        let Switch {
            id,
            on,
            hover,
            label,
            on_toggle,
            on_slide,
        } = self;
        let slides = on_slide.or_else(|| on_toggle.clone());
        let track_off = style.switch_off;
        let raised = !style.high_contrast;
        let knob_off = if raised { skaera::white() } else { style.knob_off };
        let (track_on, knob_on, text) = (style.accent, if raised { skaera::white() } else { style.knob_on }, style.text);
        let spring_id = ElementId::from(SharedString::from(format!("{id}-spring")));
        let switch = div().id(id).w(px(56.)).h(px(2. * Self::RADIUS)).flex_none().child(
            canvas(
                |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
                move |bounds, hitbox, window, cx| {
                    let animate = motion::animate(cx);
                    let pointer = hitbox.is_hovered(window);
                    redraw_on_hover_change(hitbox.clone(), pointer, window);
                    let hovered = pointer
                        || crate::focus::keyboard_on(bounds, window)
                        || hover.as_ref().is_some_and(|hover| hover.get());
                    let (spring, tint, knob) = window.with_global_id(spring_id, |global, window| {
                        window.with_element_state(
                            global,
                            |state: Option<(SwitchSpring, bool, Track, Knob)>, _| {
                                let (mut spring, was, mut tint, knob) = state.unwrap_or_else(|| (
                                    SwitchSpring::new(on),
                                    on,
                                    Track::new(motion::HOVER_IN, motion::HOVER_OUT, 0.),
                                    Knob::new(),
                                ));
                                tint.set(hovered, animate);
                                match knob.held() {
                                    Some(at) => spring.hold(at, animate),
                                    None if was != on || spring.is_held() => {
                                        spring.retarget(on, animate)
                                    }
                                    None => {}
                                }
                                if !animate {
                                    spring.settle();
                                }
                                ((spring, tint, knob.clone()), (spring, on, tint, knob))
                            },
                        )
                    });
                    if let Some(toggle) = slides {
                        knob.listen(hitbox, on, toggle, window);
                    }
                    let scale = window.scale_factor();
                    motion::paint_moving(window, move |shapes| {
                        let (progress, active) = { spring }.sample(motion::now());
                        let (tint, tinting) = tint.sample();
                        // Both ends on device pixels, or the right end loses its
                        // last, antialiased column and looks cut.
                        let snap = |v: Pixels| px((f32::from(v) * scale).round() / scale);
                        let bounds = Bounds::from_corners(
                            point(snap(bounds.left()), snap(bounds.top())),
                            point(snap(bounds.right()), snap(bounds.bottom())),
                        );
                        let fill = |bounds, radius: f32, colour: Hsla| {
                            quad(
                                bounds,
                                px(radius),
                                colour,
                                px(0.),
                                transparent_black(),
                                BorderStyle::default(),
                            )
                        };
                        shapes.paint_quad(fill(bounds, Self::RADIUS, motion::mix(track_off, track_on, progress)));
                        if hovered {
                            #[cfg(any(test, feature = "test-support"))]
                            TINTED.with(|tinted| tinted.set(tinted.get() + 1));
                        }
                        if tint > 0. {
                            let tint = HOVER_TINT * motion::ease_out(tint);
                            shapes.paint_quad(fill(bounds, Self::RADIUS, text.opacity(tint)));
                        }
                        let (x, width) = thumb(progress);
                        let knob = Bounds::new(
                            bounds.origin + point(px(x), px(4.)),
                            size(px(width), px(20.)),
                        );
                        if raised {
                            shapes.paint_shadows(knob, skaera::Corners::all(px(10.)), &[skaera::BoxShadow {
                                color: skaera::black().opacity(0.16),
                                offset: point(px(0.), px(1.)),
                                blur_radius: px(2.),
                                spread_radius: px(0.),
                            }]);
                        }
                        shapes.paint_quad(fill(knob, 10., motion::mix(knob_off, knob_on, progress)));
                        active || tinting
                    });
                },
            )
            .size_full(),
        );
        match on_toggle {
            Some(toggle) => switch
                .tab_index(0)
                .role(skaera::Role::Switch)
                .aria_toggled(if on {
                    skaera::Toggled::True
                } else {
                    skaera::Toggled::False
                })
                .when_some(label, |switch, label| switch.aria_label(label))
                .on_click(move |_, window, cx| {
                    window.haptic(Haptic::Click);
                    toggle(&!on, window, cx)
                }),
            None => switch,
        }
    }
}

impl RenderOnce for Switch {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        self.build(cx.global::<Style>())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use skaera::{Context, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Render, TestAppContext};

    #[test]
    fn thumb_stretches_symmetrically_inside_the_track() {
        assert_eq!(thumb(0.), (4., 30.));
        assert_eq!(thumb(1.), (22., 30.));
        assert!((thumb(0.5).1 - 44.).abs() < 0.001);
        for step in 0..=100 {
            let p = step as f32 / 100.;
            let (left, width) = thumb(p);
            assert!(left >= 4. && left + width <= 52.);
            assert!((left + width + thumb(1. - p).0 - 56.).abs() < 0.001);
        }
    }

    /// A window holding one switch, which turns itself over and notes each
    /// time it's told to.
    struct Toggles {
        on: bool,
        told: Vec<bool>,
    }

    impl Render for Toggles {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let style = cx.global::<Style>().clone();
            let view = cx.entity().downgrade();
            div().p(px(20.)).child(
                Switch::new("wifi", self.on)
                    .label("Wi-Fi")
                    .on_toggle(move |&on, _, cx| {
                        view.update(cx, |toggles, cx| {
                            toggles.on = on;
                            toggles.told.push(on);
                            cx.notify();
                        })
                        .ok();
                    })
                    .build(&style)
                    .debug_selector(|| "wifi".into()),
            )
        }
    }

    #[skaera::test]
    fn a_switch_toggles_and_calls_back(cx: &mut TestAppContext) {
        cx.update(|cx| {
            cx.set_global(Style::for_scheme(
                "Inter".into(),
                false,
                crate::style::DEFAULT_ACCENT,
            ))
        });
        let (view, window) = cx.add_window_view(|_, _| Toggles {
            on: false,
            told: Vec::new(),
        });
        window.run_until_parked();
        let at = window.debug_bounds("wifi").unwrap().center();
        assert_eq!(window.debug_bounds("wifi").unwrap().size, skaera::size(px(56.), px(28.)));
        for _ in 0..2 {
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
        }
        view.read_with(window, |toggles, _| {
            assert_eq!(toggles.told, [true, false]);
            assert!(!toggles.on);
        });
    }

    /// Slid past the middle it turns over as it's let go, once. Short of that,
    /// or put back with Escape, it doesn't, and that's no click either.
    #[skaera::test]
    fn its_knob_can_be_slid_over(cx: &mut TestAppContext) {
        let style = Style::for_scheme("Inter".into(), false, crate::style::DEFAULT_ACCENT);
        cx.update(|cx| cx.set_global(style));
        let (view, window) = cx.add_window_view(|_, _| Toggles {
            on: false,
            told: Vec::new(),
        });
        window.run_until_parked();
        let at = window.debug_bounds("wifi").unwrap().center();
        let (left, none) = (MouseButton::Left, Modifiers::default());
        let mut slide = |by: f32, down: f32, escape: bool| {
            window.simulate_mouse_down(at, left, none);
            for part in [0.5, 1.] {
                let to = at + point(px(by * part), px(down * part));
                window.simulate_mouse_move(to, left, none);
                window.run_until_parked();
            }
            let before = view.read_with(window, |toggles, _| toggles.told.len());
            if escape {
                window.simulate_keystrokes("escape");
            }
            std::thread::sleep(std::time::Duration::from_millis(80));
            window.simulate_mouse_up(at + point(px(by), px(down)), left, none);
            window.run_until_parked();
            view.read_with(window, |toggles, _| toggles.told[before..].to_vec())
        };
        const NOTHING: [bool; 0] = [];
        assert_eq!(slide(8., 0., false), NOTHING, "short of the middle");
        assert_eq!(slide(-15., 0., false), NOTHING, "it's off already");
        assert_eq!(slide(15., 0., true), NOTHING);
        assert_eq!(slide(15., 0., false), [true]);
        assert_eq!(slide(40., 0., false), NOTHING);
        assert_eq!(slide(-15., 2., false), [false]);
        assert_eq!(slide(0., 0., false), [true], "a click still is one");
        assert_eq!(slide(2., 10., false), [false], "nor is one that strays down a slide");
    }

    /// A row of an app's own, which takes the clicks.
    struct Row {
        on: bool,
        clicks: usize,
    }

    impl Render for Row {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let style = cx.global::<Style>().clone();
            let slid = cx.listener(|row, on: &bool, _, cx| {
                row.on = *on;
                cx.notify();
            });
            let switch = Switch::new("own", self.on).on_slide(slid).build(&style);
            div()
                .id("row")
                .w(px(300.))
                .child(switch.debug_selector(|| "own".into()))
                .on_click(cx.listener(|row, _, _, cx| {
                    (row.on, row.clicks) = (!row.on, row.clicks + 1);
                    cx.notify();
                }))
        }
    }

    #[skaera::test]
    fn a_row_that_takes_the_clicks_hears_none_from_a_slide(cx: &mut TestAppContext) {
        let style = Style::for_scheme("Inter".into(), false, crate::style::DEFAULT_ACCENT);
        cx.update(|cx| cx.set_global(style));
        let (view, window) = cx.add_window_view(|_, _| Row { on: false, clicks: 0 });
        window.run_until_parked();
        let at = window.debug_bounds("own").unwrap().center();
        let (left, none) = (MouseButton::Left, Modifiers::default());
        for (by, ends) in [(15., (true, 0)), (-15., (false, 0)), (0., (true, 1)), (-15., (false, 1))] {
            window.simulate_mouse_down(at, left, none);
            for part in [0.5, 1.] {
                window.simulate_mouse_move(at + point(px(by * part), px(0.)), left, none);
                window.run_until_parked();
            }
            window.simulate_mouse_up(at + point(px(by), px(0.)), left, none);
            window.run_until_parked();
            view.read_with(window, |row, _| assert_eq!((row.on, row.clicks), ends));
        }
    }

    #[skaera::test]
    fn screen_readers_and_the_keyboard_turn_it_over(cx: &mut TestAppContext) {
        use crate::a11y_tests::{find, focused};
        use skaera::{Role, Toggled};
        cx.update(|cx| {
            cx.set_global(Style::for_scheme(
                "Inter".into(),
                false,
                crate::style::DEFAULT_ACCENT,
            ))
        });
        let (view, window) = cx.add_window_view(|_, _| Toggles {
            on: false,
            told: Vec::new(),
        });
        let nodes = window.a11y_tree();
        let switch = find(&nodes, Role::Switch, "Wi-Fi");
        assert_eq!(switch.toggled(), Some(Toggled::False));
        assert!(switch.supports_action(skaera::AccessibleAction::Focus));
        // A Tab stop; Space and Enter turn it over.
        window.update(|window, _| window.focus_next());
        assert_eq!(focused(window), Some((Role::Switch, "Wi-Fi".into())));
        window.simulate_keystrokes("space");
        let nodes = window.a11y_tree();
        assert_eq!(
            find(&nodes, Role::Switch, "Wi-Fi").toggled(),
            Some(Toggled::True)
        );
        window.simulate_keystrokes("enter");
        view.read_with(window, |toggles, _| assert_eq!(toggles.told, [true, false]));
    }
}
