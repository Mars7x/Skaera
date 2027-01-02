//! A colour setting, as a row: the choice is made in the row, with no dialog
//! to open.
//!
//! The row's title, then its swatches at its end, round, the chosen one
//! ringed in the accent; and one more, a colour of your own, which opens
//! hue, saturation and lightness sliders ([`crate::Scale`]) under the row.
//! A colour of your own that matches none of the swatches shows in that
//! last swatch, ringed.
//!
//! Screen readers hear a group named by its title, of radio buttons named
//! by each colour's name ("Teal"), the last "A colour of your own"; the
//! sliders are heard as sliders, their numbers as degrees and percent.

use crate::focus::Ring;
use crate::input::{Adjustment, Scale};
use crate::press::{Fill, ROUND, rimmed_press_fill};
use crate::style::Style;
use crate::{ActionRow, icon};
use skaera::prelude::*;
use skaera::{AnyElement, App, Hsla, SharedString, Window, div, hsla, px};
use std::rc::Rc;

/// A swatch's size.
pub const SWATCH: f32 = 24.;
/// The ring round the chosen swatch: its width, and the gap inside it.
const RING: f32 = 2.;
const RING_GAP: f32 = 2.;

/// A swatch's fill: its colour, or a button's for the one that adds one.
fn swatch_fill(colour: Option<Hsla>, style: &Style) -> Fill {
    let mix = crate::motion::mix;
    let (rest, hover, pressed) = match colour {
        Some(colour) => (
            colour,
            mix(colour, skaera::white(), 0.12),
            mix(colour, skaera::black(), 0.16),
        ),
        None => (style.fill, style.window_button_hover, style.window_button_pressed),
    };
    Fill {
        rest,
        hover,
        pressed,
        radius: ROUND,
        spring: true,
    }
}

type Change = Rc<dyn Fn(&Hsla, &mut Window, &mut App)>;
type Open = Rc<dyn Fn(&bool, &mut Window, &mut App)>;

/// Whether two colours are the same to the eye, in steps a slider could
/// make: a swatch is chosen when the value is it.
fn same(a: Hsla, b: Hsla) -> bool {
    (a.h - b.h).abs() < 0.002 && (a.s - b.s).abs() < 0.005 && (a.l - b.l).abs() < 0.005
}

/// A colour setting: `ColourRow::new(id, "Bar colour", value)
/// .swatch("Teal", teal).on_change(..)`.
pub struct ColourRow {
    id: SharedString,
    title: SharedString,
    subtitle: Option<SharedString>,
    value: Hsla,
    swatches: Vec<(SharedString, Hsla)>,
    custom_open: bool,
    on_change: Option<Change>,
    on_custom: Option<Open>,
    ring: Option<Ring>,
    stacked: bool,
    in_popover: bool,
}

impl ColourRow {
    /// The row called `id`, titled `title`, its colour `value`.
    pub fn new(id: impl Into<SharedString>, title: impl Into<SharedString>, value: Hsla) -> Self {
        ColourRow {
            stacked: false,
            in_popover: false,
            id: id.into(),
            title: title.into(),
            subtitle: None,
            value,
            swatches: Vec::new(),
            custom_open: false,
            on_change: None,
            on_custom: None,
            ring: None,
        }
    }

    /// A line under its title.
    pub fn subtitle(mut self, subtitle: impl Into<SharedString>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    /// A colour to choose, called `name`.
    pub fn swatch(mut self, name: impl Into<SharedString>, colour: Hsla) -> Self {
        self.swatches.push((name.into(), colour));
        self
    }

    /// The swatches in rows under the title, for a narrow place: a popover,
    /// or a phone's width, where they don't fit beside it.
    pub fn stacked(mut self, stacked: bool) -> Self {
        self.stacked = stacked;
        self
    }

    /// Use the popover's outer padding and wrap swatches below the title.
    pub fn in_popover(mut self, in_popover: bool) -> Self {
        self.in_popover = in_popover;
        self
    }

    /// Whether the sliders for a colour of your own are open under it.
    pub fn custom_open(mut self, open: bool) -> Self {
        self.custom_open = open;
        self
    }

    /// Told of the colour chosen, a swatch's or the sliders'.
    pub fn on_change(mut self, handler: impl Fn(&Hsla, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }

    /// Told when the colour of your own is pressed: open the sliders (the
    /// app keeps whether they are, [`ColourRow::custom_open`]).
    pub fn on_custom(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_custom = Some(Rc::new(handler));
        self
    }

    /// The window's focus ring, round the swatch or the slider the keyboard is on.
    pub fn focus_ring(mut self, ring: &Ring) -> Self {
        self.ring = Some(ring.clone());
        self
    }

    /// Whether the value is none of the swatches: a colour of your own.
    pub fn is_custom(&self) -> bool {
        !self
            .swatches
            .iter()
            .any(|(_, colour)| same(*colour, self.value))
    }

    pub fn build(self, style: &Style, window: &mut Window, cx: &mut App) -> AnyElement {
        let custom = self.is_custom();
        let ColourRow {
            id,
            title,
            subtitle,
            value,
            swatches,
            custom_open,
            on_change,
            on_custom,
            ring,
            stacked,
            in_popover,
        } = self;
        let stacked = stacked || in_popover;
        let count = swatches.len() + 1;
        let swatch = |key: String,
                      name: SharedString,
                      fill: Option<Hsla>,
                      chosen: bool,
                      at: usize,
                      act: Rc<dyn Fn(&mut Window, &mut App)>| {
            let selector = key.clone();
            let ring_id = SharedString::from(format!("{key}-ring"));
            let said = name.clone();
            let mut el = div()
                .id(SharedString::from(key))
                .debug_selector(move || selector)
                .role(skaera::Role::RadioButton)
                .aria_label(name)
                .aria_toggled(if chosen {
                    skaera::Toggled::True
                } else {
                    skaera::Toggled::False
                })
                .aria_position_in_set(at + 1)
                .aria_size_of_set(count)
                .tab_index(0)
                .flex_none()
                .size(px(SWATCH + 2. * (RING + RING_GAP)))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .relative()
                .child(crate::motion::reveal_still(
                    SharedString::from(format!("{ring_id}-chosen")),
                    chosen,
                    div()
                        .absolute()
                        .inset_0()
                        .rounded_full()
                        .border(px(RING))
                        .border_color(style.accent),
                ))
                .child(
                    div()
                        .size(px(SWATCH))
                        .relative()
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        // A light or dark swatch keeps its edge on any page.
                        .child(rimmed_press_fill(
                            format!("{ring_id}-fill"),
                            swatch_fill(fill, style),
                            Some(style.edge),
                        ))
                        .when(fill.is_none(), |inner| {
                            inner.child(icon("list-add", 14.).relative().text_color(style.muted))
                        }),
                )
                .on_click(move |_, window, cx| act(window, cx));
            if let Some(ring) = &ring {
                el = ring.control(el, ring_id.into(), SWATCH / 2. + RING + RING_GAP, cx);
            }
            // The others show what they are.
            match fill {
                None => crate::feedback::Tooltip::new(said).attach(el),
                Some(_) => el,
            }
        };
        let mut row_swatches: Vec<AnyElement> = swatches
            .iter()
            .enumerate()
            .map(|(at, (name, colour))| {
                let colour = *colour;
                let on_change = on_change.clone();
                swatch(
                    format!("{id}-swatch-{at}"),
                    name.clone(),
                    Some(colour),
                    same(colour, value),
                    at,
                    Rc::new(move |window, cx| {
                        if let Some(on_change) = &on_change {
                            on_change(&colour, window, cx);
                        }
                    }),
                )
                .into_any_element()
            })
            .collect();
        let toggle = on_custom.clone();
        row_swatches.push(
            swatch(
                format!("{id}-custom"),
                "A colour of your own".into(),
                custom.then_some(value),
                custom,
                swatches.len(),
                Rc::new(move |window, cx| {
                    if let Some(toggle) = &toggle {
                        toggle(&!custom_open, window, cx);
                    }
                }),
            )
            .into_any_element(),
        );
        let swatch_row = div()
            .id(SharedString::from(format!("{id}-swatches")))
            .role(skaera::Role::RadioGroup)
            .aria_label(title.clone())
            .flex()
            .items_center()
            .gap(px(4.))
            .when(stacked, |swatches| swatches.flex_wrap())
            .children(row_swatches);
        let row = if in_popover {
            div()
                .flex()
                .flex_col()
                .gap(px(crate::style::space::M))
                .child(super::rows::title_block(title, subtitle, style.muted))
                .child(swatch_row.mx(px(-RING - RING_GAP)))
                .into_any_element()
        } else {
            let row = ActionRow::new(title)
                .id(id.clone())
                .when_some(subtitle, |row, subtitle| row.subtitle(subtitle));
            if stacked {
                div()
                    .flex()
                    .flex_col()
                    .child(row.build(style))
                    // The rings' room hangs out, the swatches under the title.
                    .child(swatch_row.mx(px(-RING - RING_GAP)).pb(px(12.)))
                    .into_any_element()
            } else {
                row.suffix(swatch_row).build(style).into_any_element()
            }
        };
        let sliders = crate::motion::OpeningRows::new(SharedString::from(format!("{id}-sliders")));
        if !custom_open {
            return div().child(row).child(sliders).into_any_element();
        }
        // Hue in degrees, saturation and lightness in percent.
        let ring = ring.as_ref();
        let mut slider =
            |part: &'static str, label: &'static str, now: f64, upper: f64, unit: &'static str| {
                let on_change = on_change.clone();
                Scale::new(format!("{id}-{part}"), Adjustment::new(now, 0., upper))
                    .label(label)
                    .format(move |v| format!("{v:.0}{unit}").into())
                    .when_some(ring, |scale, ring| scale.focus_ring(ring))
                    .on_change(move |v, window, cx| {
                        let mut colour = value;
                        match part {
                            "hue" => colour.h = (*v / 360.) as f32,
                            "saturation" => colour.s = (*v / 100.) as f32,
                            _ => colour.l = (*v / 100.) as f32,
                        }
                        if let Some(on_change) = &on_change {
                            on_change(&colour, window, cx);
                        }
                    })
                    .build(style, window, cx)
            };
        let line = |label: &'static str, scale: AnyElement| {
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .child(div().w(px(96.)).flex_none().child(label))
                .child(div().flex_1().child(scale))
        };
        div()
            .flex()
            .flex_col()
            .child(row)
            .child(
                sliders.row(
                    "sliders",
                    div()
                        .when(!stacked, |sliders| sliders.px(px(16.)))
                        .when(in_popover, |sliders| sliders.pt(px(12.)))
                        .when(!in_popover, |sliders| sliders.pb(px(12.)))
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .text_color(style.text)
                        .child(line(
                            "Hue",
                            slider("hue", "Hue", f64::from(value.h) * 360., 360., "°")
                                .into_any_element(),
                        ))
                        .child(line(
                            "Saturation",
                            slider(
                                "saturation",
                                "Saturation",
                                f64::from(value.s) * 100.,
                                100.,
                                "%",
                            )
                            .into_any_element(),
                        ))
                        .child(line(
                            "Lightness",
                            slider(
                                "lightness",
                                "Lightness",
                                f64::from(value.l) * 100.,
                                100.,
                                "%",
                            )
                            .into_any_element(),
                        )),
                ),
            )
            .into_any_element()
    }
}

/// A colour from its hue (degrees), saturation and lightness (0 to 1), for
/// swatches: `colour(180., 0.3, 0.5)`.
pub fn colour(hue: f32, saturation: f32, lightness: f32) -> Hsla {
    hsla(hue / 360., saturation, lightness, 1.)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_among_the_swatches_isnt_a_colour_of_your_own() {
        let teal = colour(180., 0.3, 0.5);
        let row = ColourRow::new("tint", "Colour", teal)
            .swatch("Teal", teal)
            .swatch("Amber", colour(40., 0.7, 0.56));
        assert!(!row.is_custom());
        let row = ColourRow::new("tint", "Colour", colour(300., 0.5, 0.5)).swatch("Teal", teal);
        assert!(row.is_custom());
    }

    use crate::a11y_tests::{all, find};
    use skaera::{Context, Modifiers, Render, Role, TestAppContext, Toggled, size};

    struct Tint {
        value: Hsla,
        open: bool,
        popover: bool,
    }

    impl Render for Tint {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let style = cx.global::<Style>().clone();
            let pick = cx.listener(|tint, value: &Hsla, _, cx| {
                tint.value = *value;
                cx.notify();
            });
            let open = cx.listener(|tint, open: &bool, _, cx| {
                tint.open = *open;
                cx.notify();
            });
            div().size_full().child(
                ColourRow::new("tint", "Bar colour", self.value)
                    .swatch("Teal", colour(180., 0.3, 0.5))
                    .swatch("Amber", colour(40., 0.7, 0.56))
                    .in_popover(self.popover)
                    .custom_open(self.open)
                    .on_change(move |v, w, cx| pick(v, w, cx))
                    .on_custom(move |o, w, cx| open(o, w, cx))
                    .build(&style, window, cx),
            )
        }
    }

    #[skaera::test]
    fn swatches_are_radios_and_a_colour_of_your_own_opens_sliders(cx: &mut TestAppContext) {
        check_swatches(cx, false);
    }

    #[skaera::test]
    fn popover_swatches_retain_keyboard_and_slider_access(cx: &mut TestAppContext) {
        check_swatches(cx, true);
    }

    fn check_swatches(cx: &mut TestAppContext, popover: bool) {
        cx.update(|cx| {
            cx.set_global(Style::for_scheme(
                "Inter".into(),
                false,
                crate::style::DEFAULT_ACCENT,
            ));
            cx.set_animations_enabled(false);
        });
        let (tint, window) = cx.add_window_view(|_, _| Tint {
            value: colour(180., 0.3, 0.5),
            open: false,
            popover,
        });
        window.simulate_resize(size(px(600.), px(400.)));
        window.run_until_parked();
        let nodes = window.a11y_tree();
        assert_eq!(all(&nodes, Role::RadioButton).len(), 3);
        assert_eq!(
            find(&nodes, Role::RadioButton, "Teal").toggled(),
            Some(Toggled::True)
        );
        assert_eq!(
            find(&nodes, Role::RadioButton, "Amber").toggled(),
            Some(Toggled::False)
        );
        // A press on Amber chooses it.
        let amber = window.debug_bounds("tint-swatch-1").expect("Amber");
        window.simulate_click(amber.center(), Modifiers::default());
        window.run_until_parked();
        assert!(same(
            tint.read_with(window, |t, _| t.value),
            colour(40., 0.7, 0.56)
        ));
        // The last opens the sliders, and a slider changes the colour.
        let custom = window
            .debug_bounds("tint-custom")
            .expect("a colour of your own");
        window.simulate_click(custom.center(), Modifiers::default());
        window.run_until_parked();
        let nodes = window.a11y_tree();
        assert_eq!(all(&nodes, Role::Slider).len(), 3);
        let hue = window.debug_bounds("tint-hue").expect("the hue slider");
        window.simulate_click(
            hue.origin + skaera::point(hue.size.width * 0.75, hue.size.height / 2.),
            Modifiers::default(),
        );
        window.run_until_parked();
        let value = tint.read_with(window, |t, _| t.value);
        assert!((value.h - 0.75).abs() < 0.05, "{value:?}");
        // Now none of the swatches: the last shows it, chosen.
        let nodes = window.a11y_tree();
        assert_eq!(
            find(&nodes, Role::RadioButton, "A colour of your own").toggled(),
            Some(Toggled::True)
        );
    }

    struct Ringed(Ring);

    impl Render for Ringed {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.0.begin();
            let style = cx.global::<Style>().clone();
            let row = ColourRow::new("tint", "Bar colour", colour(180., 0.3, 0.5))
                .custom_open(true)
                .focus_ring(&self.0)
                .build(&style, window, cx);
            div().size_full().child(row).child(self.0.overlay(true, false))
        }
    }

    #[skaera::test]
    fn the_sliders_have_the_focus_ring(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let accent = crate::style::DEFAULT_ACCENT;
            cx.set_global(Style::for_scheme("Inter".into(), false, accent));
        });
        let (view, cx) = cx.add_window_view(|_, _| Ringed(Ring::default()));
        cx.run_until_parked();
        // Past the one swatch, a colour of your own.
        for _ in 0..2 {
            cx.update(|window, _| window.focus_next());
            cx.run_until_parked();
        }
        let ring = view.read_with(cx, |view, _| view.0.clone());
        let hue = cx.debug_bounds("tint-hue").unwrap();
        let (at, _) = ring.trajectory().expect("a ring");
        assert!(at.contains(&hue.center()), "{at:?} round {hue:?}");
    }

    #[test]
    fn colours_a_slider_step_apart_are_the_same() {
        let a = colour(180., 0.3, 0.5);
        assert!(same(a, colour(180.2, 0.301, 0.5)));
        assert!(!same(a, colour(185., 0.3, 0.5)));
    }
}
