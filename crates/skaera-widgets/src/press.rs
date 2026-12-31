//! How everything pressable answers the pointer and the keyboard, by one
//! set of rules (docs/hig.md, "Presses and highlights"): its fill lightens
//! under the pointer over [`motion::HOVER_IN`] and back over
//! [`motion::HOVER_OUT`], while a press fades in and out over
//! [`motion::QUICK`]. What has a shape at rest springs as well; what only
//! shows one under the pointer, and rows, change colour alone. Every press
//! shows for [`MIN_PRESS`] at least, a quick tap or a key too. A button paints its
//! fill with [`press_fill`] rather than as a background, so the fill can
//! move while the label stays put (Skaera can't scale an element and its
//! text).
//!
//! The press follows Jellyfiche's press spring (`jellyfiche-core`'s `item_press`): the
//! fill presses in and holds while the button is down;
//! let go, it
//! springs back past its size a little and settles, where Jellyfiche's file tiles
//! settle without one: a button is a solid shape, with no picture to wobble.

use crate::motion::{self, ColourFade};
use crate::navigation::{Give, PictureSpot};
use skaera::{
    AnyElement, App, BorderStyle, Bounds, ContentMask, Corners, Element, ElementId, GlobalElementId,
    Haptic, Hitbox, Hsla, Inked, IntoElement, KeyDownEvent, LayoutId, MouseButton, MouseDownEvent,
    MouseExitEvent, MouseMoveEvent, MouseUpEvent, Pixels, Spring, Styled,
    TextStyleRefinement, TouchHold, TouchHoldEvent, UnderlineStyle, Window, canvas,
    dithered_fill, point, px, quad, size, transparent_black,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// How far a press shrinks the fill.
const DEPTH: f32 = 0.06;
/// The spring it presses in on, as Jellyfiche's.
pub(crate) const PRESSES: Spring = Spring::settle(65.);
/// Every click presses in for at least this long before springing back.
const MIN_PRESS: f32 = 0.07;
/// How much longer a finger rests on a row before that lights: 150 ms in all, where a tap is
/// over. What a tap opens is its answer, and a whole row flashing behind that only annoys.
pub(crate) const ROW_RESTS: Duration = Duration::from_millis(90);
/// The spring back, and when that's over, in seconds.
pub(crate) const RELEASES: Spring = Spring::bouncy(29.5);
const RELEASED: f32 = 0.42;

/// A button's fill: at rest, under the pointer, and while pressed.
#[derive(Clone, Copy, Debug)]
pub struct Fill {
    pub rest: Hsla,
    pub hover: Hsla,
    pub pressed: Hsla,
    /// The corner radius; a pill's is half its height.
    pub radius: f32,
    /// Whether a press springs the fill: what has a shape at rest does.
    /// Icon buttons, rows and items just change colour.
    pub spring: bool,
}

impl Fill {
    /// How long it takes to fade to `target` from where `fade` was heading,
    /// having rested at `rested`. A press and its release fade, as does a
    /// choice made or unmade; hover eases on quickly and off a little
    /// slower. So does a finger's press, with no hover before it to have lit it:
    /// any slower, and a tap was over before it had shown. What the `keyboard` lights comes with the focus ring. A fill
    /// that's only a hover (pressed as it's hovered) has no press of its own.
    pub(crate) fn seconds(
        &self,
        target: Hsla,
        fade: &ColourFade,
        rested: Hsla,
        keyboard: bool,
    ) -> f32 {
        let pressing = self.pressed != self.hover
            && (target == self.pressed || fade.target() == self.pressed);
        let unlit = fade.target() == self.rest && self.rest != self.hover;
        if pressing && target == self.pressed && unlit && rested == self.rest {
            motion::HOVER_IN
        } else if pressing || rested != self.rest {
            motion::QUICK
        } else if target == self.hover && keyboard {
            motion::FOCUS_IN
        } else if target == self.hover {
            motion::HOVER_IN
        } else {
            motion::HOVER_OUT
        }
    }
}

/// Whether a press that went down at `down` still shows, however soon it's
/// let go ([`MIN_PRESS`]).
pub(crate) fn shows_since(down: Instant) -> bool {
    motion::elapsed(down).as_secs_f32() < MIN_PRESS
}

/// The fill's colour on its way to another, and its resting colour last
/// frame: a change of that is a choice made or unmade, which fades.
#[derive(Clone, Copy)]
struct FillFade {
    colour: ColourFade,
    rest: Hsla,
    /// When it was last drawn.
    at: Instant,
}

/// How closely a fill keeps to what moves it, per second (exponential): a
/// thirtieth of a second behind. Fingers are heard from unevenly, and a fill
/// that took each word of theirs as it came went in jerks.
const FOLLOW: f32 = 30.;

impl FillFade {
    /// On towards `target`, for a frame drawn `now`.
    fn follow(&mut self, target: Hsla, now: Instant) -> bool {
        let since = now.saturating_duration_since(self.at).as_secs_f32().min(0.034);
        let from = self.colour.sample().0;
        let next = motion::mix(from, target, 1. - (-FOLLOW * since).exp());
        let there = (next.a - target.a).abs() < 0.0005;
        self.colour = ColourFade::new(if there { target } else { next });
        !there
    }
}

/// A button's state between frames.
#[derive(Clone, Default)]
struct ButtonState {
    press: Rc<Cell<Option<Press>>>,
    fade: Rc<Cell<Option<FillFade>>>,
    /// Whether it was lit or pressed when last drawn, for its [`ink`].
    lit: Rc<Cell<bool>>,
    /// Its ink's fade, and the ink's resting colour last frame.
    ink: Rc<Cell<Option<(ColourFade, Hsla)>>>,
    /// Whether its ink is a line under its text.
    underlined: Rc<Cell<bool>>,
}

/// The state of the button called `id`, inside the element being drawn.
fn button_state(id: &str, window: &mut Window) -> ButtonState {
    window.with_global_id(
        skaera::SharedString::from(id.to_owned()).into(),
        |global, window| {
            window.with_element_state(global, |state: Option<ButtonState>, _| {
                let state = state.unwrap_or_default();
                (state.clone(), state)
            })
        },
    )
}

/// Where a press counts for a fill smaller than what's pressed: a tick box's
/// row or label ([`within`]).
pub(crate) type Within = Rc<RefCell<Option<Hitbox>>>;

/// Notes into `place` where its (relative) parent is, for a [`Drawn::within`].
pub(crate) fn within(place: Within) -> impl IntoElement {
    canvas(
        move |bounds, window, _| {
            *place.borrow_mut() = Some(window.insert_hitbox(bounds, skaera::HitboxBehavior::Normal));
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
}

/// How a fill is drawn and lit, where it's not simply as its button is.
#[derive(Clone, Default)]
pub(crate) struct Drawn {
    /// A hairline round it.
    pub rim: Option<Hsla>,
    /// Match the surface of the floating tabs beside this button.
    pub frosted: bool,
    /// It gives as it's pushed past an edge: a pill of its own.
    pub give: Option<Give>,
    /// Lit when this says so, not by the pointer: a menu's rows.
    pub lit: Option<bool>,
    /// Lit and pressed from anywhere in here.
    pub within: Option<Within>,
    /// It's a whole card or picture, which lights more slowly.
    pub large: bool,
    /// A disc this far across in the middle of its button: a window's.
    pub across: Option<f32>,
    /// Extra hit area (left, right, vertical) outside a pointer highlight.
    pub pointer_padding: (f32, f32, f32),
    /// Told how far a press has shrunk it, for what's drawn elsewhere to
    /// shrink with it. Says whether that has only now begun, and needs a
    /// frame to.
    pub scale: Option<Rc<dyn Fn(f32) -> bool>>,
    /// Something else moves its colours, such as a swipe, over this page: it
    /// keeps close behind ([`FOLLOW`]) rather than fading to each one in its
    /// own time. It fades on from there once that's over.
    pub follows: Option<Hsla>,
    /// The picture it lights, which is told how lit it is.
    pub spot: Option<PictureSpot>,
    /// Neither lit nor pressed while this says so: a tab that the highlight
    /// is being slid over. Asked as it's painted.
    pub quiet: Option<Rc<dyn Fn() -> bool>>,
    /// Lit by the pointer over it, and never by a press or a finger, which still light its words.
    pub pointer_only: bool,
    /// Its press isn't felt, as what it does is: a tick box's click.
    pub unfelt: bool,
}

/// One press: when it went down, and when (and from where) it let go.
#[derive(Clone, Copy)]
struct Press {
    down: Instant,
    release: Option<(Instant, f32, f32)>,
}

impl Press {
    /// Pressing in: from full size toward `1 - DEPTH`.
    fn compression(&self, at: Instant) -> (f32, f32) {
        let t = at.saturating_duration_since(self.down).as_secs_f32();
        let (left, speed) = PRESSES.after(DEPTH, 0., t);
        (1. - DEPTH + left, speed)
    }

    /// Let go at `now`: springs back once it has pressed for `MIN_PRESS`.
    fn release(&mut self, now: Instant) {
        if self.release.is_some() {
            return;
        }
        let at = (self.down + Duration::from_secs_f32(MIN_PRESS)).max(now);
        let (scale, velocity) = self.compression(at);
        self.release = Some((at, scale, velocity));
    }

    /// Whether it still shows as pressed at `now`: until it's let go, and
    /// for [`MIN_PRESS`] at least.
    fn holds(&self, now: Instant) -> bool {
        self.release.is_none_or(|(at, ..)| now < at) && !self.waits(now)
    }

    /// Whether the finger on it has yet to rest there for long enough ([`ROW_RESTS`]).
    fn waits(&self, now: Instant) -> bool {
        now < self.down
    }

    /// The fill's scale at `now`, and whether the press is still moving or
    /// held (`None` once it has settled back).
    fn sample(&self, now: Instant) -> Option<(f32, bool)> {
        if let Some((at, from, velocity)) = self.release
            && now >= at
        {
            let t = (now - at).as_secs_f32();
            if t > RELEASED {
                return None;
            }
            return Some((1. + RELEASES.after(from - 1., velocity, t).0, true));
        }
        let (scale, speed) = self.compression(now);
        Some((scale, self.release.is_some() || speed.abs() > 0.001))
    }
}

/// Presses it in, unless a finger resting on it has already; `felt`, how strongly the finger
/// feels it, if at all.
fn press_down(state: &Cell<Option<Press>>, felt: Option<f32>, window: &mut Window) {
    if state.get().is_none_or(|press| press.release.is_some()) {
        state.set(Some(Press {
            down: motion::now(),
            release: None,
        }));
        if let Some(strength) = felt {
            window.haptic_of(Haptic::Press, strength);
        }
        window.refresh();
    }
}

/// A finger lifted: a press that lasted is felt to spring back too, though less than going in. A
/// tap is over too soon for two.
fn lifted(state: &Cell<Option<Press>>, felt: Option<f32>, window: &mut Window) {
    const LASTED: Duration = Duration::from_millis(180);
    let held = |press: Press| {
        press.release.is_none() && motion::now().saturating_duration_since(press.down) > LASTED
    };
    if let Some(strength) = felt.filter(|_| state.get().is_some_and(held)) {
        window.haptic_of(Haptic::Press, strength * 0.5);
    }
    let_go(state, window);
}

/// Lets go of a press. One that never showed is forgotten.
fn let_go(state: &Cell<Option<Press>>, window: &mut Window) {
    let now = motion::now();
    if let Some(mut press) = state.get()
        && press.release.is_none()
    {
        state.set((!press.waits(now)).then(|| {
            press.release(now);
            press
        }));
        window.refresh();
    }
}

/// A corner radius making a fill a pill, whatever its height.
pub const ROUND: f32 = f32::MAX;

/// A background lit under the pointer, easing on and off: in place of
/// `.hover(|style| style.bg(hover))`, which changes at once. Put it first in
/// the element, which must be `relative`; `id` is the element's own.
pub fn hover_fill(id: impl Into<String>, hover: Hsla, radius: f32) -> impl IntoElement {
    rimmed_hover_fill(id, hover, radius, None)
}

/// [`hover_fill`] for a text field: a tap answers with the caret, and lighting
/// all of the field for a moment as well only flickered.
pub(crate) fn field_fill(id: impl Into<String>, hover: Hsla, radius: f32) -> impl IntoElement {
    drawn_press_fill(
        id,
        Fill {
            rest: hover.opacity(0.),
            hover,
            pressed: hover,
            radius,
            spring: false,
        },
        Drawn {
            pointer_only: true,
            ..Drawn::default()
        },
    )
}

/// What lights a whole card or picture under the pointer, and keeps it lit
/// over a button on it. The first goes under what's on it, and the second
/// last, over it all: it draws nothing, and takes no presses. What they're in
/// must be `relative`. `hover` is [`Style::on`] the card's own colour, or
/// [`Style::picture_light`].
///
/// A picture that a page grows out of says so with its `spot`: the light goes
/// with it, and fades from as lit as it was.
///
/// [`Style::on`]: crate::Style::on
/// [`Style::picture_light`]: crate::Style::picture_light
pub fn whole_light(
    id: impl Into<String>,
    hover: Hsla,
    radius: f32,
    spot: Option<PictureSpot>,
) -> (impl IntoElement, impl IntoElement) {
    let whole = Within::default();
    let lit = drawn_press_fill(
        id,
        Fill {
            rest: hover.opacity(0.),
            hover,
            pressed: hover,
            radius,
            spring: false,
        },
        Drawn {
            within: Some(whole.clone()),
            large: true,
            spot,
            ..Drawn::default()
        },
    );
    let over = canvas(
        move |bounds, window, _| {
            let hitbox = window.insert_hitbox(bounds, skaera::HitboxBehavior::Normal);
            *whole.borrow_mut() = Some(hitbox);
        },
        |_, _, _, _| {},
    );
    (lit, over.absolute().inset_0())
}

/// [`hover_fill`] with a hairline `rim` that fades in and out with it, for
/// rows on glass (a menu's): a rim on the row itself would show at once,
/// an outline alone while the fill eased in under it.
pub fn rimmed_hover_fill(
    id: impl Into<String>,
    hover: Hsla,
    radius: f32,
    rim: Option<Hsla>,
) -> impl IntoElement {
    rimmed_press_fill(
        id,
        Fill {
            // Transparent of the same colour, so it fades rather than greys.
            rest: hover.opacity(0.),
            hover,
            pressed: hover,
            radius,
            spring: false,
        },
        rim,
    )
}

thread_local! {
    static UNLIT: Cell<bool> = const { Cell::new(false) };
}

/// Paints with no control lit under the pointer or pressed: they're in
/// something lit as a whole, such as a row that's dragged.
pub(crate) fn unlit<R>(unlit: bool, paint: impl FnOnce() -> R) -> R {
    let was = UNLIT.replace(unlit || UNLIT.get());
    let painted = paint();
    UNLIT.set(was);
    painted
}

/// The fill of the button called `id`, to put first in it (the button must
/// be `relative`): lighter under the pointer, springing on a press.
pub fn press_fill(id: impl Into<String>, fill: Fill) -> impl IntoElement {
    rimmed_press_fill(id, fill, None)
}

/// [`press_fill`] with a hairline `rim` round the fill, drawn with it, so a
/// press shrinks both together (a rim on the element itself would stay put
/// as the fill shrank inside it, a ring round a pressed button). For glass,
/// where controls carry a rim ([`Style::rim`]): give the element no border.
pub fn rimmed_press_fill(
    id: impl Into<String>,
    fill: Fill,
    rim: Option<Hsla>,
) -> impl IntoElement {
    drawn_press_fill(
        id,
        fill,
        Drawn {
            rim,
            ..Drawn::default()
        },
    )
}

/// [`press_fill`], `drawn` as it says.
pub(crate) fn drawn_press_fill(
    id: impl Into<String>,
    fill: Fill,
    drawn: Drawn,
) -> impl IntoElement {
    let Drawn {
        frosted,
        rim,
        give,
        lit,
        within,
        large,
        across,
        pointer_padding,
        scale: told,
        follows,
        spot,
        quiet,
        pointer_only,
        unfelt,
    } = drawn;
    let id: String = id.into();
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, skaera::HitboxBehavior::Normal),
        move |bounds, hitbox, window, cx| {
            let animate = motion::animate(cx);
            let unlit = UNLIT.get();
            // A page that's left no longer has a say in its light.
            let spot = spot.filter(|_| !window.is_inert());
            if let Some(spot) = &spot {
                spot.back();
            }
            let button = button_state(&id, window);
            let (state, fade) = (button.press, button.fade);
            let beside = within.is_some();
            let hitbox = within
                .and_then(|within| within.borrow().clone())
                .unwrap_or(hitbox);
            let pointer = hitbox.is_hovered(window);
            // The keyboard on it lights it as the pointer does.
            let keyboard = crate::focus::keyboard_on(hitbox.bounds, window);
            // A finger lights nothing by being there: only its press shows.
            let finger = window.pointer_is_finger();
            let hovered = lit.unwrap_or(pointer && !finger || keyboard);
            let by_keyboard = keyboard && !pointer;
            // And its keys press it, as briefly as a tap.
            if keyboard && fill.pressed != fill.rest {
                let down = state.clone();
                window.on_key_event(move |event: &KeyDownEvent, phase, window, _| {
                    let key = &event.keystroke;
                    if phase.capture()
                        && !event.is_held
                        && !key.modifiers.modified()
                        && matches!(key.key.as_str(), "enter" | "space")
                    {
                        let now = motion::now();
                        let mut press = Press {
                            down: now,
                            release: None,
                        };
                        press.release(now);
                        down.set(Some(press));
                        window.refresh();
                    }
                });
            }
            if let Some(give) = &give {
                give.listen(&id, hitbox.clone(), window);
            }
            let watched = hitbox.clone();
            window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, _| {
                if phase.bubble() && watched.is_hovered(window) != pointer {
                    window.refresh();
                }
            });
            // The pointer leaving the window lets go of a press it won't
            // hear released (Skaera unlights what it was over itself).
            let dropped = state.clone();
            window.on_mouse_event(move |_: &MouseExitEvent, _, window, _| {
                let_go(&dropped, window);
                window.refresh();
            });
            // Pressed while it holds the pointer, released when it's let go
            // anywhere.
            let under = hitbox.clone();
            // What's about as wide as it's high (an icon button, a day) is no row.
            let shape = under.size;
            let at_once = fill.spring || beside || shape.width <= shape.height * 1.5;
            // A button is felt to go in. A row isn't, as a list is mostly scrolled.
            // A wide one has more to it than an icon's.
            let felt = (at_once && !pointer_only && !unfelt && fill.pressed != fill.rest)
                .then(|| (f32::from(shape.width) / 160.).clamp(0.75, 1.));
            let (down, held) = (state.clone(), hitbox);
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, _| {
                if phase.bubble()
                    && event.button == MouseButton::Left
                    && held.is_hovered(window)
                    && (at_once || !window.pointer_is_finger())
                {
                    press_down(&down, felt, window);
                }
            });
            // A finger presses it too, before it clicks: a button as it lands,
            // for the press to answer the touch and not its end, and a row once
            // it rests for a while. In what scrolls, a button waits too, though not as long.
            let (rested, held) = (state.clone(), under);
            window.on_mouse_event(move |event: &TouchHoldEvent, phase, window, cx| {
                if !phase.bubble() {
                    return;
                }
                match event.phase {
                    TouchHold::Touched if !at_once => {}
                    TouchHold::Touched | TouchHold::Rested if held.is_hovered(window) => {
                        press_down(&rested, felt, window);
                        if !at_once && let Some(mut press) = rested.get() {
                            press.down += ROW_RESTS;
                            rested.set(Some(press));
                        }
                        cx.stop_propagation();
                    }
                    TouchHold::Opened => let_go(&rested, window),
                    _ => {}
                }
            });
            let up = state.clone();
            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, _| {
                if phase.bubble() && event.button == MouseButton::Left {
                    lifted(&up, felt, window);
                }
            });

            let device = window.scale_factor();
            let lights = Rc::new(Cell::new(false));
            let begun = Rc::new(Cell::new(false));
            let glass = frosted && window.allows_backdrop();
            let (lit_now, begins) = (lights.clone(), begun.clone());
            motion::paint_moving(window, move |shapes| {
                let now = motion::now();
                let quiet = quiet.as_ref().is_some_and(|quiet| quiet());
                let waits = state.get().is_some_and(|press| press.waits(now));
                let held = state.get().is_some_and(|press| match animate {
                    true => press.holds(now),
                    false => press.release.is_none() && !waits,
                });
                // With the desktop's animations off, nothing springs or fades.
                let (scale, springing) = if fill.spring && animate {
                    match state
                        .get()
                        .and_then(|press| press.sample(now))
                    {
                        Some(sample) => sample,
                        None => {
                            state.set(None);
                            (1., false)
                        }
                    }
                } else {
                    // No spring: the press is over once it no longer holds.
                    if !held && !waits {
                        state.set(None);
                    }
                    let letting_go = state.get().is_some_and(|press| press.release.is_some());
                    (1., letting_go)
                };
                if let Some(told) = &told {
                    begins.set(told(scale));
                }
                let target = if held && !pointer_only {
                    fill.pressed
                } else if hovered {
                    fill.hover
                } else {
                    fill.rest
                };
                let target = if unlit || quiet { fill.rest } else { target };
                let mut fill_fade = fade.get().unwrap_or(FillFade {
                    colour: match &spot {
                        Some(spot) => spot.lit().unwrap_or(ColourFade::new(fill.rest)),
                        None => ColourFade::new(target),
                    },
                    rest: fill.rest,
                    at: motion::now(),
                });
                let now = motion::now();
                let fading = if follows.is_some() && animate {
                    fill_fade.follow(target, now)
                } else {
                    let seconds = match (animate && !unlit, large) {
                        (false, _) => 0.,
                        (true, true) if target == fill.hover => motion::LIGHT_IN,
                        (true, true) => motion::LIGHT_OUT,
                        (true, false) => {
                            fill.seconds(target, &fill_fade.colour, fill_fade.rest, by_keyboard)
                        }
                    };
                    fill_fade.colour.retarget_over(target, seconds);
                    fill_fade.colour.sample().1
                };
                (fill_fade.rest, fill_fade.at) = (fill.rest, now);
                fade.set(Some(fill_fade));
                if let Some(spot) = &spot {
                    spot.lights(fill_fade.colour, fill.hover);
                }
                let colour = fill_fade.colour.sample().0;
                lights.set((hovered || held) && !quiet);
                let (edges, giving) = match &give {
                    Some(give) => give.run(animate),
                    None => Default::default(),
                };
                let moving = springing || fading || waits || giving;
                // The rim shows as much as the fill does: all of a button's,
                // which is always filled; a row's only as its fill fades in.
                let fullest = fill.rest.a.max(fill.hover.a).max(fill.pressed.a);
                let shown = if fullest > 0. {
                    (colour.a / fullest).clamp(0., 1.)
                } else {
                    1.
                };
                let rim = rim
                    .map(|rim| rim.opacity(shown))
                    .filter(|rim| rim.a > 0.);
                if colour.a <= 0. && rim.is_none() {
                    return moving;
                }
                // Scaled about its centre, on whole device pixels at rest.
                let mut bounds = bounds;
                if !finger {
                    let (left, right, vertical) = pointer_padding;
                    bounds.origin.x += px(left);
                    bounds.origin.y += px(vertical);
                    bounds.size.width = (bounds.size.width - px(left + right)).max(px(0.));
                    bounds.size.height = (bounds.size.height - px(2. * vertical)).max(px(0.));
                }
                let centre = bounds.center();
                let (width, height) = match across {
                    Some(across) => (across * scale, across * scale),
                    None => (
                        f32::from(bounds.size.width) * scale,
                        f32::from(bounds.size.height) * scale,
                    ),
                };
                let origin = point(centre.x - px(width / 2.), centre.y - px(height / 2.));
                // A disc is on whole device pixels at rest, so its edge is crisp.
                let origin = if across.is_some() && scale == 1. {
                    origin.map(|v| px((f32::from(v) * device).round() / device))
                } else {
                    origin
                };
                let shape = edges.moved(Bounds::new(origin, size(px(width), px(height))));
                // No rounder than its shape: [`ROUND`] makes a pill.
                let corners = fill.radius;
                let radius = (corners * scale).min(f32::from(shape.size.width.min(shape.size.height)) / 2.);
                if glass {
                    shapes.paint_backdrop_blur(shape, Corners::all(px(radius)), px(crate::style::FROST_BLUR), colour.a, crate::style::FROST_SATURATION);
                }
                let colour = if frosted && !glass { Hsla { a: 1., ..colour } } else { colour };
                shapes.paint_quad(quad(
                    shape,
                    px(radius),
                    match follows {
                        Some(page) => dithered_fill(colour, page),
                        None => colour.into(),
                    },
                    px(if rim.is_some() { 1. } else { 0. }),
                    rim.unwrap_or_else(transparent_black),
                    BorderStyle::default(),
                ));
                moving
            });
            // A line under its text, laid out before it's known, follows in
            // the next frame, and so does what shrinks with it.
            let lit = lit_now.get();
            let lit_changed = button.lit.replace(lit) != lit && button.underlined.get();
            if lit_changed || begun.get() {
                motion::next_frame(window);
            }
        },
    )
    .absolute()
    .inset_0()
}

/// `child` in the ink of the button called `id`, whose [`press_fill`] is
/// beside it: `rest`, or `hover` while it's lit, fading with the fill
/// rather than changing at once. Text and icons in it take the colour,
/// unless they've one of their own.
pub(crate) fn ink(
    id: impl Into<String>,
    rest: Hsla,
    hover: Hsla,
    child: impl IntoElement,
) -> Ink {
    Ink {
        id: id.into(),
        rest,
        hover,
        underline: false,
        at_once: false,
        covered: None,
        over: None,
        child: child.into_any_element(),
    }
}

#[cfg(test)]
thread_local! {
    /// The colour each button's ink was last drawn in, as a test's window has no letters.
    pub(crate) static INKED: RefCell<std::collections::HashMap<String, Hsla>> = RefCell::default();
}

/// See [`ink`].
pub(crate) struct Ink {
    id: String,
    rest: Hsla,
    hover: Hsla,
    underline: bool,
    at_once: bool,
    /// How far something sliding over it lights it, 0 to 1, and whether that's
    /// still changing.
    covered: Option<Rc<dyn Fn() -> (f32, bool)>>,
    over: Option<Rc<dyn Fn(Bounds<Pixels>) -> Over>>,
    child: AnyElement,
}

/// What something sliding over words and icons does to them.
pub(crate) struct Over {
    pub covers: Covers,
    /// Turned, scaled and moved so far, as [`Inked`] is.
    pub turn: f32,
    pub scale: f32,
    pub aside: f32,
    pub moving: bool,
}

/// How much of the words it's over.
pub(crate) enum Covers {
    None,
    All,
    /// What's inside this.
    Part(ContentMask<Pixels>),
}

impl Ink {
    /// Fades a line under the text instead, whose colour stays its own.
    pub fn underline(mut self) -> Self {
        self.underline = true;
        self
    }

    /// In its colour at once while `at_once`, as something else moves that along. It's then
    /// where the next fade sets off from.
    pub fn at_once(mut self, at_once: bool) -> Self {
        self.at_once = at_once;
        self
    }

    /// Lit too as far as `covered` says, 0 to 1, while it says it's still
    /// changing. It's asked as this is painted.
    pub fn covered(mut self, covered: impl Fn() -> (f32, bool) + 'static) -> Self {
        self.covered = Some(Rc::new(covered));
        self
    }

    /// Lit just where what slides over it is, as `over` says for where it is.
    pub fn over(mut self, over: impl Fn(Bounds<Pixels>) -> Over + 'static) -> Self {
        self.over = Some(Rc::new(over));
        self
    }

    /// Its colour now and whether it's still changing, asked for each frame.
    fn now(&self, window: &mut Window, cx: &App) -> impl Fn() -> (Hsla, bool) + 'static {
        let state = button_state(&self.id, window);
        state.underlined.set(self.underline);
        let (own_rest, hover, animate) = (self.rest, self.hover, motion::animate(cx) && !self.at_once);
        let covered = self.covered.clone();
        #[cfg(test)]
        let id = self.id.clone();
        move || {
            let lit = state.lit.get();
            let target = if lit { hover } else { own_rest };
            let (mut fade, rest) = state.ink.get().unwrap_or((ColourFade::new(target), own_rest));
            let seconds = if !animate {
                0.
            } else if rest != own_rest {
                motion::QUICK
            } else if lit {
                motion::HOVER_IN
            } else {
                motion::HOVER_OUT
            };
            fade.retarget_over(target, seconds);
            let (colour, fading) = fade.sample();
            state.ink.set(Some((fade, own_rest)));
            #[cfg(test)]
            INKED.with_borrow_mut(|inked| inked.insert(id.clone(), colour));
            match &covered {
                Some(covered) => {
                    let (over, moving) = covered();
                    (motion::mix(colour, hover, over), fading || moving)
                }
                None => (colour, fading),
            }
        }
    }

    fn style(&self, colour: Hsla) -> Option<TextStyleRefinement> {
        Some(if self.underline {
            TextStyleRefinement {
                underline: (colour.a > 0.).then_some(UnderlineStyle {
                    thickness: px(1.),
                    color: Some(colour),
                    wavy: false,
                }),
                ..TextStyleRefinement::default()
            }
        } else {
            TextStyleRefinement {
                color: Some(colour),
                ..TextStyleRefinement::default()
            }
        })
    }
}

impl IntoElement for Ink {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for Ink {
    /// The colour it's laid out in: a line's is this frame's. Words are given
    /// theirs as they're painted, so a change of it lays nothing out again.
    type RequestLayoutState = Hsla;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Hsla) {
        let colour = if self.underline {
            let (colour, fading) = self.now(window, cx)();
            if fading {
                motion::next_frame(window);
            }
            colour
        } else if self.rest.a > 0. {
            self.rest
        } else {
            self.hover
        };
        let style = self.style(colour);
        let child = &mut self.child;
        let layout = window.with_text_style(style, |window| child.request_layout(window, cx));
        (layout, colour)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Bounds<Pixels>,
        colour: &mut Hsla,
        window: &mut Window,
        cx: &mut App,
    ) {
        let style = self.style(*colour);
        let child = &mut self.child;
        window.with_text_style(style, |window| child.prepaint(window, cx));
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        bounds: Bounds<Pixels>,
        colour: &mut Hsla,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let style = self.style(*colour);
        if self.underline {
            let child = &mut self.child;
            return window.with_text_style(style, |window| child.paint(window, cx));
        }
        let now = self.now(window, cx);
        if let Some(over) = self.over.clone() {
            let lit = self.hover;
            let now = motion::counted_ink(move || {
                let ((colour, fading), over) = (now(), over(bounds));
                let mut inked = Inked::new(colour, fading || over.moving);
                match over.covers {
                    Covers::None => {}
                    Covers::All => inked.colour = lit,
                    Covers::Part(part) => inked.lit = Some((part, lit)),
                }
                (inked.turn, inked.scale) = (over.turn, over.scale);
                inked.offset.x = px(over.aside);
                inked
            });
            let child = &mut self.child;
            return window.paint_inked(bounds.center(), *colour, now, |window| {
                window.with_text_style(style, |window| child.paint(window, cx));
            });
        }
        let now = motion::counted_colour(now);
        let child = &mut self.child;
        window.paint_coloured(*colour, now, |window| {
            window.with_text_style(style, |window| child.paint(window, cx));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use skaera::{ScrollWheelEvent, TouchPhase};

    #[test]
    fn what_the_keyboard_lights_comes_in_with_the_focus_ring() {
        let [rest, hover, pressed] = [0.1, 0.2, 0.3].map(|l| skaera::hsla(0., 0., l, 1.));
        let fill = Fill {
            rest,
            hover,
            pressed,
            radius: 6.,
            spring: false,
        };
        let fade = ColourFade::new(rest);
        assert_eq!(fill.seconds(hover, &fade, rest, true), motion::FOCUS_IN);
        assert_eq!(fill.seconds(hover, &fade, rest, false), motion::HOVER_IN);
        // A finger's press comes on what nothing has lit; the pointer's on what it lit.
        assert_eq!(fill.seconds(pressed, &fade, rest, false), motion::HOVER_IN);
        assert_eq!(fill.seconds(pressed, &ColourFade::new(hover), rest, false), motion::QUICK);
        assert_eq!(fill.seconds(rest, &ColourFade::new(pressed), rest, false), motion::QUICK);
    }

    /// The half second after which it asks for a menu makes no difference where there's none.
    #[skaera::test]
    fn a_finger_holds_a_button_in_until_it_lifts(cx: &mut skaera::TestAppContext) {
        use skaera::platform::touch::{Gesture, give};
        use skaera::{div, prelude::*};
        struct Held(Rc<Cell<f32>>);
        impl Render for Held {
            fn render(&mut self, _: &mut Window, _: &mut skaera::Context<Self>) -> impl IntoElement {
                let told = self.0.clone();
                let grey = |l| skaera::hsla(0., 0., l, 1.);
                let fill = Fill {
                    rest: grey(0.1),
                    hover: grey(0.2),
                    pressed: grey(0.3),
                    radius: 6.,
                    spring: true,
                };
                let drawn = Drawn {
                    scale: Some(Rc::new(move |scale| {
                        told.set(scale);
                        false
                    })),
                    ..Drawn::default()
                };
                let press = drawn_press_fill("press", fill, drawn);
                let button = div().id("button").relative().size(px(60.)).child(press);
                div().size_full().child(button.on_click(|_, _, _| {}))
            }
        }
        motion::freeze_clock(Some(Instant::now()));
        cx.update(|cx| cx.set_animations_enabled(true));
        let scale = Rc::new(Cell::new(1.));
        let (_, cx) = cx.add_window_view(|_, _| Held(scale.clone()));
        let position = point(px(30.), px(30.));
        let act = |cx: &mut skaera::VisualTestContext, gesture| {
            cx.update(|window, cx| {
                let (window, cx) = (RefCell::new(window), RefCell::new(cx));
                give(gesture, Default::default(), |input| {
                    window.borrow_mut().dispatch_event(input, *cx.borrow_mut())
                })
            });
            motion::advance(Duration::from_millis(600));
            cx.update(|window, _| window.refresh());
            cx.run_until_parked();
        };
        for gesture in [
            Gesture::Touch { position },
            Gesture::Rest { position },
            Gesture::Hold { position },
            Gesture::ContextMenu { position },
        ] {
            act(cx, gesture);
            assert!((scale.get() - (1. - DEPTH)).abs() < 0.002, "{gesture:?}: {}", scale.get());
        }
        act(cx, Gesture::Click { position, count: 1 });
        assert_eq!(scale.get(), 1.);
        motion::freeze_clock(None);
    }

    #[skaera::test]
    fn a_fields_fill_lights_for_the_pointer_and_not_a_finger(cx: &mut skaera::TestAppContext) {
        use skaera::{div, prelude::*};
        struct Field;
        impl Render for Field {
            fn render(&mut self, _: &mut Window, _: &mut skaera::Context<Self>) -> impl IntoElement {
                let red = skaera::hsla(0., 1., 0.5, 1.);
                let field = div().relative().h(px(2000.)).child(field_fill("field", red, 0.));
                // As in most forms, which scroll: those keep `Touched` for themselves.
                div().id("form").size_full().p(px(50.)).overflow_y_scroll().child(field)
            }
        }
        cx.update(|cx| cx.set_animations_enabled(false));
        let (_, cx) = cx.add_window_view(|_, _| Field);
        let at = point(px(80.), px(80.));
        let lit = |cx: &mut skaera::VisualTestContext| {
            cx.update(|window, _| window.refresh());
            cx.run_until_parked();
            cx.update(|window, _| {
                let mut fills = window.rendered_scene().fills();
                fills.any(|(_, colour)| colour.s == 1. && colour.a > 0.)
            })
        };
        assert!(!lit(cx));
        cx.simulate_event(ScrollWheelEvent {
            position: at,
            touch_phase: TouchPhase::Started,
            ..Default::default()
        });
        cx.simulate_event(TouchHoldEvent { position: at, phase: TouchHold::Touched });
        cx.simulate_mouse_move(at, None, Default::default());
        assert!(!lit(cx), "a finger resting on it");
        cx.simulate_event(MouseExitEvent {
            position: point(px(-10000.), px(-10000.)),
            pressed_button: None,
            modifiers: Default::default(),
        });
        cx.simulate_mouse_move(at, None, Default::default());
        assert!(lit(cx), "the pointer over it");
    }

    #[test]
    fn a_finger_rests_on_a_row_before_it_lights() {
        let start = Instant::now();
        let press = Press {
            down: start + ROW_RESTS,
            release: None,
        };
        assert!(!press.holds(start + ROW_RESTS / 2));
        assert!(press.holds(start + ROW_RESTS));
    }

    #[test]
    fn a_quick_press_shows_for_a_moment() {
        let start = Instant::now();
        let mut press = Press {
            down: start,
            release: None,
        };
        press.release(start + Duration::from_millis(2));
        assert!(press.holds(start + Duration::from_millis(60)));
        assert!(!press.holds(start + Duration::from_millis(75)));
    }

    #[test]
    fn a_click_presses_in_springs_past_and_settles() {
        let start = Instant::now();
        let mut press = Press {
            down: start,
            release: None,
        };
        // Held, it presses in toward its depth.
        let (held, _) = press.sample(start + Duration::from_millis(200)).unwrap();
        assert!((held - (1. - DEPTH)).abs() < 0.002, "{held}");
        // A quick click still presses for MIN_PRESS before letting go...
        press.release(start + Duration::from_millis(5));
        let (still_in, _) = press.sample(start + Duration::from_millis(60)).unwrap();
        assert!(still_in < 1. - DEPTH * 0.8, "{still_in}");
        // ...then springs back past full size, and settles.
        let peak = (70..400)
            .filter_map(|ms| press.sample(start + Duration::from_millis(ms)))
            .map(|(scale, _)| scale)
            .fold(0f32, f32::max);
        assert!(peak > 1.002 && peak < 1.03, "{peak}");
        assert!(press.sample(start + Duration::from_secs(2)).is_none());
    }
}
