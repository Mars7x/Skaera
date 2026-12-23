//! Motion shared by every widget: its durations, its one easing curve, its
//! clock, and the small pieces that carry a value, a colour or a presence
//! from one state to another.
//!
//! There are two kinds of motion:
//!
//! - **Springs**, for what answers a press physically: a switch's knob
//!   ([`SwitchSpring`] along [`bounce`]), a sidebar sliding ([`Glide`]), a
//!   menu or dialog opening ([`snap`]), a button's fill (`press`).
//! - **Eases**, for everything else: one curve, [`ease_out`] (cubic), and
//!   three durations:
//!   - [`QUICK`] for a colour or opacity changing in place: a press lighting
//!     a button and fading back, a selection, the focus ring.
//!   - [`MOVE`] for something changing size or place, or appearing.
//!   - [`PAGE`] for a page coming in at phone width.
//!
//! With the desktop's animations off ([`animate`]), all of it happens at
//! once. Every motion reads time from [`now`] and asks for frames through
//! [`next_frame`], only while it's moving.

use skaera::prelude::*;
use skaera::{AnyElement, App, Bounds, ElementId, GlobalElementId, Hsla};
use skaera::{LayoutId, Pixels, Point, Window, point, px};
use std::cell::Cell;
use std::time::Instant;

/// How long a colour or opacity takes to change in place.
pub const QUICK: f32 = 0.16;
/// How long something takes to change size or place, or to appear.
pub const MOVE: f32 = 0.24;
/// How long a page takes to come in at phone width.
pub const PAGE: f32 = 0.5;
/// How long a page, tab or dialog takes to fade in.
pub const ENTER: f32 = 0.2;
/// How long a dialog takes to go: quicker than it came.
pub const EXIT: f32 = 0.14;
/// How long hover takes to light something that eases its hover.
pub const HOVER_IN: f32 = 0.1;
/// How long such hover takes to fade back.
pub const HOVER_OUT: f32 = QUICK;
/// How far, in points, something coming in rises.
pub const RISE: f32 = 10.;
/// How large a dialog starts as it opens, growing to its size about its centre
/// on the spring (measured from a screencast of Files' Preferences: from about
/// 80%, a touch past full size, settled in about a quarter of a second, no
/// rise).
pub const GROW_FROM: f32 = 0.8;
/// How large something small starts as it grows out of a corner: smaller than
/// a dialog, or on a pill it's too little to see.
pub const SPROUT_FROM: f32 = 0.6;
/// How large something wide starts as it settles into its place: near its
/// size, or its ends would sweep across the page.
pub const SETTLE_FROM: f32 = 0.92;
/// How far through [`SNAP`] the spring first reaches its place, before it
/// goes past.
const ARRIVES: f32 = 0.34;
/// The share of something's coming over which it fades in: a little over
/// a tenth of a second over [`SNAP`].
pub const FADE_IN_SHARE: f32 = 0.4;
/// How long something takes to snap into place as it opens (a dialog,
/// a popover, the search bar): the [`snap`] spring's time to settle.
pub const SNAP: f32 = 0.3;
/// How long a sheet takes to rise: longer than [`SNAP`], as it travels its
/// whole height, which in that time went by in jumps.
pub const SHEET: f32 = 0.42;

/// Whether motion plays: off when the desktop's animations are, and then
/// everything happens at once.
pub fn animate(cx: &App) -> bool {
    cx.animations_enabled()
}

thread_local! {
    /// How many frames motion has asked for ([`frames_requested`]).
    static FRAMES: Cell<u64> = const { Cell::new(0) };
}

/// Motion's clock: the core's, shared with scrolling and animations, so a
/// test that pins or moves it ([`freeze_clock`], [`advance`]) moves all of
/// it.
pub use skaera::clock::{advance, elapsed, freeze_clock, hold_slow_frames, now};

/// Asks for another frame while something moves: the one way motion does.
pub fn next_frame(window: &Window) {
    FRAMES.with(|frames| frames.set(frames.get() + 1));
    window.request_animation_frame();
}

/// As [`next_frame`], for what leaves the rest of the window as it is: what
/// [`skaera::kept`] holds is painted as recorded meanwhile.
pub(crate) fn next_frame_alone(window: &Window) {
    FRAMES.with(|frames| frames.set(frames.get() + 1));
    window.request_moving_frame();
}

/// Asks for another frame for something that moves for as long as it's
/// shown (a sweep for work of unknown length), only while `bounds` can be
/// seen: scrolled out of view or clipped away, it would keep the window
/// drawing every frame for nothing. Its timing is the clock's, so it's
/// where it should be when it shows again.
pub fn next_frame_while_shown(window: &Window, bounds: Bounds<Pixels>) {
    if window.content_mask().bounds.intersects(&bounds) {
        next_frame(window);
    }
}

/// How many frames motion has asked for on this thread, for tests checking
/// that settled motion stops asking.
#[cfg(any(test, feature = "test-support"))]
pub fn frames_requested() -> u64 {
    FRAMES.with(Cell::get)
}

/// The one easing curve: under way at once, settling gently (cubic ease
/// out). `t` runs from 0 to 1.
pub fn ease_out(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    1. - (1. - t).powi(3)
}

/// The spring things open on: quick and firm, about a twelfth past their place
/// and back, no wobble. `t` runs from 0 to 1 over [`SNAP`]; past 1 it's
/// settled at 1.
pub fn snap(t: f32) -> f32 {
    // Damping ratio and natural frequency (radians a second).
    const ZETA: f32 = 0.62;
    const OMEGA: f32 = 28.;
    if t >= 1. {
        return 1.;
    }
    let time = t.max(0.) * SNAP;
    let damped = OMEGA * (1. - ZETA * ZETA).sqrt();
    let decay = (-ZETA * OMEGA * time).exp();
    let left = decay * ((damped * time).cos() + ZETA * OMEGA / damped * (damped * time).sin());
    // The spring alone never quite arrives: cut off, what had slowed to a stop
    // jumped its last few hundredths, its words from soft to sharp. This
    // leaves its movement be and brings it to rest.
    1. - left * (1. - t.powi(4))
}

/// Symmetric ease-in-out (smootherstep): no jump in speed at either end.
pub fn ease_in_out(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * t * (t * (6. * t - 15.) + 10.)
}

/// How far an ease that began at `start` and lasts `seconds` has got, eased,
/// and whether it's still under way.
pub fn progress(start: Instant, seconds: f32) -> (f32, bool) {
    let t = elapsed(start).as_secs_f32() / seconds;
    (ease_out(t), t < 1.)
}

/// Eases the slice `from..to` of a linear `t`: 0 before it, 1 after.
pub fn stage(t: f32, from: f32, to: f32) -> f32 {
    ease_out((t - from) / (to - from))
}

/// The shared bounce's damping and frequency: a damping ratio of about 0.7,
/// firm with a slight overshoot.
pub const BOUNCE_DECAY: f32 = 22.;
pub const BOUNCE_FREQUENCY: f32 = 22.;

/// Steps the shared bounce: where a spring `offset` from its target with
/// `velocity` is after `t` seconds, and its velocity then.
pub fn bounce(offset: f32, velocity: f32, t: f32) -> (f32, f32) {
    let (decay, frequency) = (BOUNCE_DECAY, BOUNCE_FREQUENCY);
    let b = (velocity + decay * offset) / frequency;
    let (sin, cos) = (frequency * t).sin_cos();
    let envelope = (-decay * t).exp();
    (
        envelope * (offset * cos + b * sin),
        envelope
            * ((b * frequency - decay * offset) * cos - (offset * frequency + decay * b) * sin),
    )
}

/// The same bounce's curve from 0 to 1 over a fixed time, `t` running from
/// 0 to 1: a menu opening.
pub fn spring(t: f32) -> f32 {
    if t >= 1. {
        return 1.;
    }
    let w = 10. * (1f32 - 0.7f32.powi(2)).sqrt();
    1. - (-7. * t).exp() * ((w * t).cos() + 7. / w * (w * t).sin())
}

/// A switch's knob position, 0 (off) to 1 (on), as an analytic damped
/// spring along [`bounce`]: a quick second change carries on from where the
/// first left it, keeping its speed.
#[derive(Clone, Copy, Debug)]
pub struct SwitchSpring {
    position: f32,
    velocity: f32,
    target: f32,
    updated: Instant,
}

impl SwitchSpring {
    /// A spring at rest, on or off.
    pub fn new(on: bool) -> Self {
        let at = f32::from(u8::from(on));
        Self {
            position: at,
            velocity: 0.,
            target: at,
            updated: now(),
        }
    }

    /// Sets where the knob is heading: it slides there from where it is
    /// when `animate`, and is there at once otherwise.
    pub fn retarget(&mut self, on: bool, animate: bool) {
        self.sample(now());
        self.target = f32::from(u8::from(on));
        if !animate {
            self.settle();
        }
    }

    /// Puts the knob where it's heading at once: with the desktop's
    /// animations off.
    pub fn settle(&mut self) {
        self.position = self.target;
        self.velocity = 0.;
    }

    /// Where the knob is at `now`, and whether it's still moving. The
    /// bounce may carry it a little past either end.
    pub fn sample(&mut self, now: Instant) -> (f32, bool) {
        let dt = now.saturating_duration_since(self.updated).as_secs_f32();
        self.updated = now;
        let (offset, velocity) = bounce(self.position - self.target, self.velocity, dt);
        self.position = self.target + offset;
        self.velocity = velocity;
        let active = (self.position - self.target).abs() > 0.001 || self.velocity.abs() > 0.02;
        if !active {
            self.settle();
        }
        (self.position.clamp(-0.15, 1.15), active)
    }
}

/// How quickly a [`Glide`] gets there, per second: settled in about
/// [`MOVE`].
const GLIDE: f32 = 28.;

/// The same for a whole page ([`Glide::page`]), which has further to go:
/// settled in about [`PAGE`].
const PAGE_GLIDE: f32 = 18.;

/// How far a page that set off at `start` has come, 0 to 1, and whether it's
/// still moving: a [`Glide::page`] that's never turned round.
pub fn page_progress(start: Instant) -> (f32, bool) {
    let t = elapsed(start).as_secs_f32();
    if t >= PAGE {
        return (1., false);
    }
    let gone = |t: f32| 1. - (1. + PAGE_GLIDE * t) * (-PAGE_GLIDE * t).exp();
    (gone(t) / gone(PAGE), true)
}

/// Something large sliding to its place, as a sidebar does, on a spring that
/// doesn't go past it. It gathers speed before it slows: a wide thing that
/// sets off at full speed, as [`ease_out`] does, looks to have skipped its
/// first frames. Sent back part way, it turns round rather than jumping.
#[derive(Clone, Copy, Debug)]
pub struct Glide {
    position: f32,
    velocity: f32,
    target: f32,
    rate: f32,
    updated: Instant,
}

impl Glide {
    /// At rest at `at`.
    pub fn new(at: f32) -> Self {
        Self::at_rate(at, GLIDE)
    }

    /// At rest at `at`, for a whole page: slower to its place, and softer
    /// into it.
    pub fn page(at: f32) -> Self {
        Self::at_rate(at, PAGE_GLIDE)
    }

    fn at_rate(at: f32, rate: f32) -> Self {
        Self {
            rate,
            position: at,
            velocity: 0.,
            target: at,
            updated: now(),
        }
    }

    /// Heads for `to` from wherever it is: gliding there when `animate`, at
    /// once otherwise.
    pub fn head_for(&mut self, to: f32, animate: bool) {
        if self.target != to {
            self.sample(now());
            self.target = to;
        }
        if !animate {
            (self.position, self.velocity) = (to, 0.);
        }
    }

    /// Where it is at `now`, and whether it's still moving.
    pub fn sample(&mut self, now: Instant) -> (f32, bool) {
        let t = now.saturating_duration_since(self.updated).as_secs_f32();
        self.updated = now;
        let offset = self.position - self.target;
        let pull = self.velocity + self.rate * offset;
        let left = (-self.rate * t).exp();
        self.position = self.target + (offset + pull * t) * left;
        self.velocity = (self.velocity - self.rate * pull * t) * left;
        let moving = (self.position - self.target).abs() > 0.001 || self.velocity.abs() > 0.02;
        if !moving {
            (self.position, self.velocity) = (self.target, 0.);
        }
        (self.position, moving)
    }
}

/// A value on its way to a target, easing over a set time.
#[derive(Clone, Copy, Debug)]
pub struct Fade {
    /// How long it takes to reach each new target.
    pub seconds: f32,
    from: f32,
    to: f32,
    start: Instant,
}

impl Fade {
    /// At rest at `at`, taking `seconds` ([`QUICK`] or [`MOVE`]) to reach
    /// each new target.
    pub fn new(seconds: f32, at: f32) -> Fade {
        Fade {
            seconds,
            from: at,
            to: at,
            start: now(),
        }
    }

    /// Heads for `to` from wherever it is now.
    pub fn retarget(&mut self, to: f32) {
        if self.to == to {
            return;
        }
        self.from = self.sample().0;
        self.to = to;
        self.start = now();
    }

    /// Heads for `to`: easing there when `animate`, at once otherwise.
    pub fn head_for(&mut self, to: f32, animate: bool) {
        if animate {
            self.retarget(to);
        } else {
            self.from = to;
            self.to = to;
        }
    }

    /// Where it's heading, or is.
    pub fn to(&self) -> f32 {
        self.to
    }

    /// Where it is, and whether it's still moving.
    pub fn sample(&self) -> (f32, bool) {
        if self.from == self.to {
            return (self.to, false);
        }
        let (eased, moving) = progress(self.start, self.seconds);
        (self.from + (self.to - self.from) * eased, moving)
    }
}

/// A colour on its way to another: a button's fill.
#[derive(Clone, Copy, Debug)]
pub struct ColourFade {
    from: Hsla,
    to: Hsla,
    start: Instant,
    seconds: f32,
}

impl ColourFade {
    /// At rest at `colour`.
    pub fn new(colour: Hsla) -> ColourFade {
        ColourFade {
            from: colour,
            to: colour,
            start: now(),
            seconds: QUICK,
        }
    }

    /// The colour it's heading for, or rests at.
    pub fn target(&self) -> Hsla {
        self.to
    }

    /// Heads for `to`: fading there over [`QUICK`] when `animate`, at once
    /// otherwise.
    pub fn retarget(&mut self, to: Hsla, animate: bool) {
        self.retarget_over(to, if animate { QUICK } else { 0. });
    }

    /// Heads for `to` over `seconds` (none: at once): hover can come
    /// quicker than it goes.
    pub fn retarget_over(&mut self, to: Hsla, seconds: f32) {
        if self.to == to {
            return;
        }
        self.from = if seconds > 0. { self.sample().0 } else { to };
        self.to = to;
        self.start = now();
        self.seconds = seconds;
    }

    /// The colour now, and whether it's still changing ([`mix`]).
    pub fn sample(&self) -> (Hsla, bool) {
        if self.from == self.to {
            return (self.to, false);
        }
        let (p, moving) = progress(self.start, self.seconds);
        if !moving {
            return (self.to, false);
        }
        (mix(self.from, self.to, p), true)
    }
}

/// `t` of the way from `from` to `to`, mixed in RGB, so a fade between two
/// greys stays grey. Each counts by how opaque it is: a faint white mixed
/// with a solid grey is a little lighter grey, not a pale one, and a clear
/// colour lends no colour of its own, so fading in from nothing doesn't
/// pass through black.
pub fn mix(from: Hsla, to: Hsla, t: f32) -> Hsla {
    let (a, b) = (from.to_rgb(), to.to_rgb());
    let alpha = a.a + (b.a - a.a) * t;
    if alpha <= 0. {
        return to;
    }
    let (wa, wb) = (a.a * (1. - t), b.a * t);
    let channel = |x: f32, y: f32| (x * wa + y * wb) / alpha;
    skaera::Rgba {
        r: channel(a.r, b.r),
        g: channel(a.g, b.g),
        b: channel(a.b, b.b),
        a: alpha,
    }
    .into()
}

/// How far something is through coming (0 gone, 1 here), moving linearly at
/// its own speed each way, so turning back mid-way is smooth; what follows
/// eases its own part of it ([`stage`]).
#[derive(Clone, Copy, Debug)]
pub struct Track {
    from: f32,
    to: f32,
    since: Instant,
    enter: f32,
    exit: f32,
}

impl Track {
    /// At `at`, taking `enter` seconds to come all the way and `exit` to go.
    pub fn new(enter: f32, exit: f32, at: f32) -> Track {
        Track {
            from: at,
            to: at,
            since: now(),
            enter,
            exit,
        }
    }

    /// Heads here (`true`) or away: moving there when `animate`, at once
    /// otherwise.
    pub fn set(&mut self, here: bool, animate: bool) {
        let to = if here { 1. } else { 0. };
        if self.to == to {
            if !animate {
                self.from = to;
            }
            return;
        }
        self.from = if animate { self.sample().0 } else { to };
        self.to = to;
        self.since = now();
    }

    /// Whether it's heading away.
    pub fn leaving(&self) -> bool {
        self.to == 0.
    }

    /// Where it is (linear), and whether it's still moving.
    pub fn sample(&self) -> (f32, bool) {
        let distance = (self.to - self.from).abs();
        if distance == 0. {
            return (self.to, false);
        }
        let seconds = if self.to > self.from {
            self.enter
        } else {
            self.exit
        };
        let moved = elapsed(self.since).as_secs_f32() / seconds;
        if moved >= distance {
            return (self.to, false);
        }
        (self.from + moved.copysign(self.to - self.from), true)
    }
}

/// How far through coming or going something drawn is, and whether it's
/// going (then it takes no clicks).
#[derive(Clone, Copy, Debug)]
pub struct Phase {
    /// Linear, 0 gone to 1 here.
    pub t: f32,
    pub leaving: bool,
}

impl Phase {
    /// All the way here, coming or going no more.
    pub const SHOWN: Phase = Phase {
        t: 1.,
        leaving: false,
    };

    /// How opaque it's drawn: eased out both ways, so it moves at once
    /// whichever way it goes. (The coming curve run backwards, as going,
    /// held it nearly whole for the first part of its exit, which read as
    /// a delay before a dialog closed.)
    pub fn opacity(self) -> f32 {
        if self.leaving {
            1. - ease_out(1. - self.t)
        } else {
            // Solid in the first part of its coming, the rest of its motion
            // made whole: faded all the way, it read as see-through.
            ease_out((self.t * FADE_IN_SHARE.recip()).min(1.))
        }
    }

    /// How far into place it's moved: snapping in on the [`snap`] spring as
    /// it comes (a little past, and back), eased out as it goes, quickly.
    pub fn motion(self) -> f32 {
        if self.leaving {
            1. - ease_out(1. - self.t)
        } else {
            snap(self.t)
        }
    }

    /// A panel coming or going: faded, rising as it comes, inert as it goes.
    pub fn panel(self, child: impl IntoElement) -> Layer {
        layer(child)
            .opacity(self.opacity())
            .rise(self.motion())
            .inert(self.leaving)
    }

    /// Faded, and inert as it goes, without moving: a dialog's dimmed layer
    /// and all on it, its panel rising inside ([`Phase::rising`]).
    pub fn fading(self, child: impl IntoElement) -> Layer {
        layer(child).opacity(self.opacity()).inert(self.leaving)
    }

    /// Growing from [`GROW_FROM`] about its centre as it comes, on the spring:
    /// a dialog, inside its dim.
    pub fn rising(self, child: impl IntoElement) -> Layer {
        layer(child).grow(self.motion())
    }

    /// Dropping the last [`RISE`] into place, growing from [`SETTLE_FROM`]
    /// about its centre: a search field under its header. Faded, and inert
    /// as it goes. What's [`steady`] in it stops as it arrives, while the
    /// rest goes a little past and back.
    pub fn settling(self, child: impl IntoElement) -> Layer {
        let mut layer = self.fading(child);
        layer.scale = SETTLE_FROM + (1. - SETTLE_FROM) * self.motion();
        layer.offset.y = px(-RISE * (1. - self.motion()));
        layer.arrived = !self.leaving && self.t >= ARRIVES;
        layer
    }

    /// Growing out of `corner`, a share of its width and height, from
    /// [`SPROUT_FROM`], and back into it: a menu or popover from what opened
    /// it (`Placement::corner`), a pill in the corner of a page. Faded, and
    /// inert as it goes.
    pub fn sprouting(self, corner: Point<f32>, child: impl IntoElement) -> Layer {
        let mut layer = self.fading(child);
        layer.scale = SPROUT_FROM + (1. - SPROUT_FROM) * self.motion();
        layer.about = corner;
        layer
    }
}

/// Something shown while its state says (an open dialog), and for a moment
/// after, drawn from what it last was, as it fades out.
pub struct Presence<T> {
    last: Option<T>,
    track: Track,
}

impl<T: Clone> Default for Presence<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: Clone> Presence<T> {
    /// Nothing shown, snapping in over [`SNAP`] and going over [`EXIT`].
    pub fn new() -> Self {
        Presence {
            last: None,
            track: Track::new(SNAP, EXIT, 0.),
        }
    }

    /// Takes what the state is now (`None`: closed), once a frame before
    /// drawing. Whether it's coming or going, so another frame is wanted.
    pub fn sync(&mut self, now: Option<&T>, animate: bool) -> bool {
        match now {
            Some(value) => {
                self.last = Some(value.clone());
                self.track.set(true, animate);
            }
            None => self.track.set(false, animate),
        }
        let (t, moving) = self.track.sample();
        if !moving && t == 0. {
            self.last = None;
        }
        moving
    }

    /// What to draw: what's open, or what was while it goes.
    pub fn shown(&self) -> Option<(&T, Phase)> {
        let (t, _) = self.track.sample();
        let leaving = self.track.leaving();
        self.last
            .as_ref()
            .map(|value| (value, Phase { t, leaving }))
    }
}

/// Its child drawn faded, moved (in paint only) or inert, adding no layout
/// node of its own: the child's layout is its own, so the layout kept from
/// frame to frame holds while it moves.
pub struct Layer {
    child: AnyElement,
    opacity: f32,
    offset: Point<Pixels>,
    /// How large it's drawn (1: as laid out).
    scale: f32,
    /// What it's scaled about, as a share of its width and height.
    about: Point<f32>,
    inert: bool,
    /// It has come as far as its place: what's [`steady`] in it stays there.
    arrived: bool,
}

/// How much smaller a pressed picture is drawn ([`Layer::sink`]).
pub const SINK: f32 = 0.035;

/// [`Layer`] around `child`, at rest until told otherwise.
pub fn layer(child: impl IntoElement) -> Layer {
    Layer {
        child: child.into_any_element(),
        opacity: 1.,
        offset: Point::default(),
        scale: 1.,
        about: point(0.5, 0.5),
        inert: false,
        arrived: false,
    }
}

/// How far an arrived [`Layer`] is from its place as it's drawn.
#[derive(Clone, Copy)]
struct Astray {
    offset: Point<Pixels>,
    about: Point<Pixels>,
    scale: f32,
}

thread_local! {
    /// The arrived layer being drawn, for what's [`steady`] in it.
    static ASTRAY: Cell<Option<Astray>> = const { Cell::new(None) };
}

/// `child`, kept in its place once a layer it's in ([`Phase::settling`]) has
/// arrived: the words, icon and caret of a wide field, which going past and
/// back with it would be seen to shift as they came to rest.
pub fn steady(child: impl IntoElement) -> Steady {
    Steady(child.into_any_element())
}

/// See [`steady`].
pub struct Steady(AnyElement);

impl IntoElement for Steady {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for Steady {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.0.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let back = ASTRAY
            .get()
            .map_or(Point::default(), |astray| astray.offset.map(|by| -by));
        window.with_element_offset(back, |window| self.0.prepaint(window, cx));
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        match ASTRAY.get() {
            Some(Astray { about, scale, .. }) => {
                window.with_element_zoom(about, scale.recip(), |window| self.0.paint(window, cx))
            }
            None => self.0.paint(window, cx),
        }
    }
}

impl Layer {
    pub fn opacity(mut self, opacity: f32) -> Self {
        self.opacity = opacity;
        self
    }

    /// Risen `eased` of the way up from [`RISE`] below.
    pub fn rise(mut self, eased: f32) -> Self {
        self.offset.y = px(RISE * (1. - eased));
        self
    }

    /// Grown `eased` of the way from [`GROW_FROM`] of its size to its size,
    /// about its centre: only how it's drawn (Skaera's element zoom), its
    /// layout and pointer area stay at full size.
    pub fn grow(mut self, eased: f32) -> Self {
        self.scale = GROW_FROM + (1. - GROW_FROM) * eased;
        self
    }

    /// A picture pressed in, `eased` of the way to [`SINK`]: drawn a little
    /// smaller about its centre, never past it.
    pub fn sink(mut self, eased: f32) -> Self {
        self.scale = 1. - SINK * eased;
        self
    }

    /// Drawn at `scale` of its size.
    pub(crate) fn scale_to(&mut self, scale: f32) {
        self.scale = scale;
    }

    pub fn inert(mut self, inert: bool) -> Self {
        self.inert = inert;
        self
    }

    fn faded(&self) -> Option<f32> {
        (self.opacity < 1.).then_some(self.opacity)
    }

    /// How far it's moved as it's drawn: by whole pixels, as everything that
    /// moves (`pixels::whole`).
    fn moved(&self, window: &Window) -> Point<Pixels> {
        self.offset
            .map(|distance| crate::pixels::whole(distance, window))
    }

    /// Where it's scaled about, `bounds` being where it's laid out.
    fn centre(&self, bounds: Bounds<Pixels>, window: &Window) -> Point<Pixels> {
        point(
            bounds.left() + bounds.size.width * self.about.x,
            bounds.top() + bounds.size.height * self.about.y,
        ) + self.moved(window)
    }

    /// Draws its child by `f`, which hears how far from its place it is if
    /// it has arrived there ([`steady`]).
    fn told<R>(
        &mut self,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        f: impl FnOnce(&mut AnyElement, &mut Window) -> R,
    ) -> R {
        let astray = self.arrived.then(|| Astray {
            offset: self.moved(window),
            about: self.centre(bounds, window),
            scale: self.scale,
        });
        let before = ASTRAY.replace(astray);
        let result = f(&mut self.child, window);
        ASTRAY.set(before);
        result
    }
}

impl IntoElement for Layer {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for Layer {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let faded = self.faded();
        let offset = self.moved(window);
        window.with_inert(self.inert, |window| {
            window.with_element_offset(offset, |window| {
                window.with_element_opacity(faded, |window| {
                    self.told(bounds, window, |child, window| child.prepaint(window, cx))
                })
            })
        });
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let faded = self.faded();
        // About a point of it where it's drawn: moved as it was in prepaint.
        let about = self.centre(bounds, window);
        let scale = self.scale;
        window.with_inert(self.inert, |window| {
            window.with_element_opacity(faded, |window| {
                window.with_element_zoom(about, scale, |window| {
                    self.told(bounds, window, |child, window| child.paint(window, cx))
                })
            })
        });
    }
}

/// How long something arriving after loading takes to fade in ([`arrive`]).
pub const LOAD: f32 = 0.24;

/// Its child fading in (and rising, for a page) when it comes: the first
/// time it's drawn, whenever its key changes ([`appear`]), or once it's
/// ready after being drawn not ([`arrive`]).
pub struct Appear {
    id: ElementId,
    key: u64,
    ready: Option<bool>,
    seconds: f32,
    rise: bool,
    /// Only a change of key brings it in, not its first drawing.
    changes_only: bool,
    child: AnyElement,
}

/// `child` coming in the first time it's drawn, and again whenever `key`
/// changes (another place, another tab). What it keeps between frames is
/// under `id`, which stays the same, so what's inside keeps its own.
pub fn appear(
    id: impl Into<ElementId>,
    key: impl std::hash::Hash,
    child: impl IntoElement,
) -> Appear {
    use std::hash::BuildHasher as _;
    let key = std::hash::BuildHasherDefault::<std::hash::DefaultHasher>::default().hash_one(key);
    Appear {
        id: id.into(),
        key,
        ready: None,
        seconds: ENTER,
        rise: false,
        changes_only: false,
        child: child.into_any_element(),
    }
}

/// Content that arrives after loading: fading in over [`LOAD`] when `ready`
/// after being drawn not ready; ready from the first, it's simply there.
pub fn arrive(id: impl Into<ElementId>, ready: bool, child: impl IntoElement) -> Appear {
    Appear {
        id: id.into(),
        key: 0,
        ready: Some(ready),
        seconds: LOAD,
        rise: false,
        changes_only: false,
        child: child.into_any_element(),
    }
}

impl Appear {
    /// Rising as it fades in: a page or a tab.
    pub fn rise(mut self) -> Self {
        self.rise = true;
        self
    }

    /// Coming in over `seconds`.
    pub fn seconds(mut self, seconds: f32) -> Self {
        self.seconds = seconds;
        self
    }

    /// Coming in only when the key changes, not when first drawn: a tab
    /// inside a page, which comes in with the page.
    pub fn changes_only(mut self) -> Self {
        self.changes_only = true;
        self
    }
}

/// What [`Appear`] keeps between frames.
struct AppearState {
    key: u64,
    /// When it began coming in; `None` while it isn't (still loading, or
    /// long since in).
    since: Option<Instant>,
    /// Drawn not ready yet, so it fades in once ready.
    waited: bool,
}

impl IntoElement for Appear {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for Appear {
    type RequestLayoutState = ();
    type PrepaintState = Option<f32>;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Option<f32> {
        let animate = animate(cx);
        let (key, ready, seconds) = (self.key, self.ready, self.seconds);
        let changes_only = self.changes_only;
        let eased = window.with_element_state(
            id.expect("it has an id"),
            |state: Option<AppearState>, window| {
                // Another key: an entry comes in now. New: it does too,
                // unless only changes bring it in; an arrival waits until
                // it's ready, unless it is from the first.
                let mut state = match state {
                    Some(state) if state.key == key => state,
                    Some(_) => AppearState {
                        key,
                        since: ready.is_none().then(now),
                        waited: false,
                    },
                    None => AppearState {
                        key,
                        since: (ready.is_none() && !changes_only).then(now),
                        waited: false,
                    },
                };
                match ready {
                    Some(false) => {
                        state.since = None;
                        state.waited = true;
                    }
                    Some(true) if state.waited => {
                        state.since = Some(now());
                        state.waited = false;
                    }
                    _ => {}
                }
                let eased = match state.since {
                    Some(since) if animate => {
                        let (eased, moving) = progress(since, seconds);
                        if moving {
                            next_frame(window);
                        } else {
                            state.since = None;
                        }
                        eased
                    }
                    _ => {
                        state.since = None;
                        1.
                    }
                };
                (eased, state)
            },
        );
        let rise = self.rise;
        let offset = Point::new(px(0.), px(if rise { RISE * (1. - eased) } else { 0. }));
        let faded = (eased < 1.).then_some(eased);
        let child = &mut self.child;
        window.with_element_offset(offset, |window| {
            window.with_element_opacity(faded, |window| child.prepaint(window, cx))
        });
        faded
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        faded: &mut Option<f32>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let child = &mut self.child;
        window.with_element_opacity(*faded, |window| child.paint(window, cx));
    }
}

/// `child` while `shown`, easing in rising from its foot over [`HOVER_IN`]
/// and back out over [`HOVER_OUT`]: a tile's name coming in under the
/// pointer. Draw it every frame, shown or not; gone, it paints nothing and
/// takes no presses. Its easing is kept under `id`. In paint only, so the
/// layout holds; with animations off it comes and goes at once.
pub fn reveal(id: impl Into<ElementId>, shown: bool, child: impl IntoElement) -> Reveal {
    Reveal {
        id: id.into(),
        shown,
        rises: true,
        reachable: false,
        child: child.into_any_element(),
    }
}

/// [`reveal`] without the rise, for a highlight that comes and goes in
/// place: a tick, a ring round what's chosen, a drop's line. One shown as
/// it's first drawn simply is.
pub fn reveal_still(id: impl Into<ElementId>, shown: bool, child: impl IntoElement) -> Reveal {
    Reveal {
        rises: false,
        ..reveal(id, shown, child)
    }
}

/// See [`reveal`].
pub struct Reveal {
    id: ElementId,
    shown: bool,
    rises: bool,
    /// Whether the keyboard and pointer reach it while it's gone.
    reachable: bool,
    child: AnyElement,
}

impl Reveal {
    /// Still there for the pointer and the keyboard while it's out of
    /// sight: a button that shows as either comes to it.
    pub fn reachable(mut self) -> Self {
        self.reachable = true;
        self
    }
}

impl IntoElement for Reveal {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for Reveal {
    type RequestLayoutState = ();
    /// Its eased opacity, `None` when fully there.
    type PrepaintState = Option<f32>;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Option<f32> {
        let (shown, animate) = (self.shown, animate(cx));
        let first = if shown && !self.rises { 1. } else { 0. };
        let (t, moving) =
            window.with_element_state(id.expect("it has an id"), |state: Option<Track>, _| {
                let mut track = state.unwrap_or_else(|| Track::new(HOVER_IN, HOVER_OUT, first));
                track.set(shown, animate);
                (track.sample(), track)
            });
        if moving {
            next_frame(window);
        }
        let eased = ease_out(t);
        if eased <= 0. && !self.reachable {
            return Some(0.);
        }
        let rise = if self.rises { RISE } else { 0. };
        let offset = Point::new(px(0.), px(rise * (1. - eased)));
        let faded = (eased < 1.).then_some(eased);
        let child = &mut self.child;
        window.with_element_offset(offset, |window| {
            window.with_element_opacity(faded, |window| child.prepaint(window, cx))
        });
        faded
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        faded: &mut Option<f32>,
        window: &mut Window,
        cx: &mut App,
    ) {
        if *faded == Some(0.) && !self.reachable {
            return;
        }
        let child = &mut self.child;
        window.with_element_opacity(*faded, |window| child.paint(window, cx));
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn things_snap_in_a_little_past_their_place_and_settle() {
        assert_eq!(snap(0.), 0.);
        // Past its place on the way...
        let peak = (1..100).map(|i| snap(i as f32 / 100.)).fold(0f32, f32::max);
        assert!(peak > 1.05 && peak < 1.12, "{peak}");
        // ...settled by the end, and still after.
        // It comes to rest, with nothing left to jump at the end.
        assert!((snap(0.97) - 1.).abs() < 0.0008, "{}", snap(0.97));
        assert!((snap(0.99) - 1.).abs() < 0.01, "{}", snap(0.99));
        assert_eq!(snap(1.), 1.);
        assert_eq!(snap(2.), 1.);
    }

    use super::*;
    use std::time::Duration;

    #[test]
    fn switches_bounce_past_their_end_and_settle() {
        let mut spring = SwitchSpring::new(false);
        spring.retarget(true, true);
        let start = spring.updated;
        let peak = (1..60)
            .map(|ms| spring.sample(start + Duration::from_millis(ms * 5)).0)
            .fold(0f32, f32::max);
        assert!(peak > 1.01 && peak < 1.08, "{peak}");
        let (end, active) = spring.sample(start + Duration::from_secs(2));
        assert_eq!((end, active), (1., false));
    }

    #[test]
    fn a_reversal_carries_on_from_where_the_knob_is() {
        let start = Instant::now();
        freeze_clock(Some(start));
        let mut spring = SwitchSpring::new(false);
        spring.retarget(true, true);
        let middle_at = start + Duration::from_millis(60);
        let (middle, active) = spring.sample(middle_at);
        assert!(active && middle > 0.);
        freeze_clock(Some(middle_at));
        spring.retarget(false, true);
        assert!((spring.position - middle).abs() < 0.001);
        let (end, active) = spring.sample(middle_at + Duration::from_secs(1));
        assert_eq!((end, active), (0., false));
        // With motion off, it's there at once.
        spring.retarget(true, false);
        assert_eq!(
            spring.sample(middle_at + Duration::from_secs(1)),
            (1., false)
        );
        freeze_clock(None);
    }

    #[test]
    fn a_glide_gathers_speed_lands_and_turns_round_part_way() {
        let start = Instant::now();
        freeze_clock(Some(start));
        let mut glide = Glide::new(0.);
        glide.head_for(1., true);
        let frame = Duration::from_millis(10);
        let mut at = start;
        let mut places = vec![0.];
        for _ in 0..60 {
            at += frame;
            places.push(glide.sample(at).0);
        }
        let steps: Vec<f32> = places.windows(2).map(|pair| pair[1] - pair[0]).collect();
        // Off gently, then quicker; never back, and never past the end.
        assert!(steps[0] < 0.05 && steps[2] > steps[0], "{steps:?}");
        assert!(steps.iter().all(|step| *step >= 0.));
        assert!(places[24] > 0.98, "there in about {MOVE} s: {places:?}");
        assert_eq!(glide.sample(at), (1., false));
        // Turned round part way, it carries on before it comes back.
        freeze_clock(Some(at));
        glide.head_for(0., true);
        at += frame * 6;
        let (part, _) = glide.sample(at);
        freeze_clock(Some(at));
        glide.head_for(1., true);
        assert!((glide.sample(at).0 - part).abs() < 0.001);
        assert!(glide.sample(at + Duration::from_millis(2)).0 < part);
        // With motion off, it's there at once.
        glide.head_for(0., false);
        assert_eq!(glide.sample(at), (0., false));
        freeze_clock(None);
    }

    #[test]
    fn the_spring_curve_overshoots_and_lands() {
        assert_eq!(spring(0.), 0.);
        assert_eq!(spring(1.), 1.);
        let peak = (1..100)
            .map(|i| spring(i as f32 / 100.))
            .fold(0f32, f32::max);
        assert!(peak > 1. && peak < 1.1, "{peak}");
        // A bounce at rest stays at rest.
        assert_eq!(bounce(0., 0., 0.5), (0., 0.));
    }

    #[test]
    fn the_curves_start_and_settle() {
        assert_eq!(ease_out(0.), 0.);
        assert_eq!(ease_out(1.), 1.);
        assert_eq!(ease_out(2.), 1.);
        assert!(ease_out(0.5) > 0.8);
        assert_eq!(ease_in_out(0.), 0.);
        assert_eq!(ease_in_out(1.), 1.);
        assert!((ease_in_out(0.5) - 0.5).abs() < 1e-6);
        assert_eq!(stage(0.2, 0.5, 1.), 0.);
        assert_eq!(stage(0.75, 0.5, 1.), ease_out(0.5));
        assert_eq!(stage(1., 0.5, 1.), 1.);
    }

    #[test]
    fn a_faint_colour_mixes_by_how_much_it_shows() {
        // A solid grey halfway to a faint white: a grey a shade lighter, not
        // a pale one.
        let grey = skaera::rgb(0x171717).into();
        let faint = skaera::hsla(0., 0., 1., 0.06);
        let halfway = mix(grey, faint, 0.5).to_rgb();
        assert!(halfway.r < 0.2, "{halfway:?}");
        assert!((halfway.a - 0.53).abs() < 0.001, "{halfway:?}");
        // From clear, the colour stays itself.
        let white = skaera::hsla(0., 0., 1., 1.);
        let halfway = mix(skaera::transparent_black(), white, 0.5).to_rgb();
        assert!((halfway.r - 1.).abs() < 0.001 && (halfway.a - 0.5).abs() < 0.001);
    }

    #[test]
    fn fades_reach_their_target_and_stop() {
        freeze_clock(Some(Instant::now()));
        let mut fade = Fade::new(MOVE, 0.);
        fade.retarget(1.);
        let (now, moving) = fade.sample();
        assert!(moving && now < 0.5);
        advance(Duration::from_secs(1));
        assert_eq!(fade.sample(), (1., false));
        fade.head_for(0., false);
        assert_eq!(fade.sample(), (0., false));

        let mut colour = ColourFade::new(skaera::black());
        colour.retarget(skaera::white(), true);
        assert!(colour.sample().1);
        advance(Duration::from_secs(1));
        assert_eq!(colour.sample(), (skaera::white(), false));
        colour.retarget(skaera::black(), false);
        assert_eq!(colour.sample(), (skaera::black(), false));
        freeze_clock(None);
    }

    #[test]
    fn a_presence_keeps_what_it_showed_while_it_goes() {
        freeze_clock(Some(Instant::now()));
        let mut dialog = Presence::new();
        assert!(dialog.sync(Some(&"Delete?"), true));
        advance(Duration::from_secs(1));
        assert!(!dialog.sync(Some(&"Delete?"), true));
        let (shown, phase) = dialog.shown().unwrap();
        assert_eq!((*shown, phase.t, phase.leaving), ("Delete?", 1., false));
        // Closed: still drawn, from what it was, while it goes.
        assert!(dialog.sync(None, true));
        advance(Duration::from_secs_f32(EXIT / 2.));
        assert!(dialog.sync(None, true));
        let (shown, phase) = dialog.shown().unwrap();
        assert!(*shown == "Delete?" && phase.leaving && phase.t < 1.);
        advance(Duration::from_secs(1));
        assert!(!dialog.sync(None, true));
        assert!(dialog.shown().is_none());
        // With animations off, it's gone at once.
        dialog.sync(Some(&"Delete?"), false);
        assert_eq!(dialog.shown().unwrap().1.t, 1.);
        dialog.sync(None, false);
        assert!(dialog.shown().is_none());
        freeze_clock(None);
    }

    #[test]
    fn a_track_turning_back_carries_on_from_where_it_was() {
        freeze_clock(Some(Instant::now()));
        let mut track = Track::new(ENTER, EXIT, 0.);
        track.set(true, true);
        advance(Duration::from_secs_f32(ENTER / 2.));
        let (halfway, moving) = track.sample();
        assert!(moving && (halfway - 0.5).abs() < 0.05, "{halfway}");
        track.set(false, true);
        let (turned, _) = track.sample();
        assert!((turned - halfway).abs() < 0.01);
        advance(Duration::from_secs(1));
        assert_eq!(track.sample(), (0., false));
        freeze_clock(None);
    }

    /// [`ARRIVES`] is where the spring first reaches its place.
    #[test]
    fn the_spring_first_arrives_when_it_says() {
        assert!((snap(ARRIVES) - 1.).abs() < 0.01, "{}", snap(ARRIVES));
        assert!(snap(ARRIVES - 0.05) < 0.99 && snap(ARRIVES + 0.05) > 1.01);
    }

    /// A field settling in goes past its place and back, and what's written
    /// in it doesn't: that stops as it arrives.
    #[skaera::test]
    fn what_is_steady_stops_as_its_layer_arrives(cx: &mut skaera::TestAppContext) {
        use skaera::{Context, Hsla, Render, div, red, size};
        struct Settling(f32);
        impl Render for Settling {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let words = div().size(px(20.)).bg(red());
                let field = div().w(px(800.)).h(px(40.)).bg(skaera::black());
                let phase = Phase {
                    t: self.0,
                    leaving: false,
                };
                div()
                    .pt(px(50.))
                    .child(phase.settling(field.child(steady(words))))
            }
        }
        let (view, window) = cx.add_window_view(|_, _| Settling(0.));
        window.simulate_resize(size(px(800.), px(400.)));
        let mut at = |t: f32| {
            view.update(window, |view, cx| {
                view.0 = t;
                cx.notify();
            });
            window.run_until_parked();
            window.update(|window, _| {
                let left = |colour| {
                    let mut fills = window.rendered_scene().fills();
                    let (bounds, _) = fills.find(|(_, c)| Hsla { a: 1., ..*c } == colour).unwrap();
                    (bounds.origin.x.0, bounds.origin.y.0, bounds.size.width.0)
                };
                (left(skaera::black()), left(red()))
            })
        };
        let (field, words) = at(1.);
        for t in [ARRIVES, 0.4, 0.5, 0.6, 0.75, 0.85, 0.95] {
            let (_, there) = at(t);
            for (now, rest) in [
                (there.0, words.0),
                (there.1, words.1),
                (there.2, words.2),
            ] {
                assert!((now - rest).abs() < 0.01, "at {t}: {there:?}, not {words:?}");
            }
        }
        // The field itself still goes past, and on its way in both move.
        assert!(at(0.48).0.2 > field.2 + 1.);
        assert!(at(0.1).1.0 > words.0 + 1.);
    }
}
