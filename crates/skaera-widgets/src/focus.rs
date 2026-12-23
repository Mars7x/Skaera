//! One paint-only keyboard focus ring for a window: a line in the accent
//! with a clear gap between it and its item, following the item's own
//! corners, while the item shows its hover state
//! ([`Window::focus_visible`]: a row or tab fills, a cover lifts), so it
//! reads from across a room, as a console's does.
//!
//! The window keeps one [`Ring`]. Each frame it's told where the focused
//! control is ([`Ring::control`], or [`Ring::marker`] for items such as a
//! virtual list's, which share one focus handle), and draws itself last,
//! over everything ([`Ring::overlay`]).
//!
//! It slides from item to item ("Tuck in", chosen from mockups): the edges
//! facing the way it goes lead and the others trail, it's pulled in tight
//! while it moves, and its gap opens as it lands. Keys held down move it
//! faster and pull it in less. Over a long way, or to something of quite
//! another width, it doesn't slide: it comes out from under the new item as
//! the old one's fades. Shown again after the pointer, or in a dialog that's
//! just opened, it comes out in place too. While its item moves (a page
//! scrolling), it stays on it.

use crate::motion;
use crate::style::Style;
use skaera::prelude::*;
use skaera::{
    App, BorderStyle, Bounds, ContentMask, Div, ElementId, FocusHandle, Pixels, Stateful, Window,
    canvas, point, px, quad, transparent_black,
};
use std::{cell::RefCell, collections::HashMap, rc::Rc, time::Instant};

/// Whether the keyboard's focus is on the control at `bounds`: the focused
/// tab stop, while focus is visible ([`Window::focus_visible`]). A fill or
/// a lift inside a control (or a fill reaching past a row's edges) shows
/// its hover state then, so a focused control looks as one under the
/// pointer does, its ring round it. Each one's centre in the other counts.
pub fn keyboard_on(bounds: Bounds<Pixels>, window: &Window) -> bool {
    window.focus_visible()
        && window.focused_tab_stop().is_some_and(|stop| {
            stop.bounds.contains(&bounds.center()) && bounds.contains(&stop.bounds.center())
        })
}

/// How thick the ring's line is, in points.
pub const LINE: f32 = 2.5;
/// The clear gap between an item and the ring round it, in points.
pub const GAP: f32 = 3.;
/// How far outside its item the ring reaches: its line's outer edge.
pub const REACH: f32 = GAP + LINE;
/// From an item's edge to the middle of the ring's line.
const MIDDLE: f32 = GAP + LINE / 2.;
/// More empty space than this between two items, in points, and the ring
/// doesn't slide across it.
const FAR: f32 = 72.;
/// Nor between items one of which is this many times as wide as the other.
const UNLIKE: f32 = 2.6;
/// The longest step the springs are worked out in, in seconds.
const STEP: f32 = 1. / 480.;

fn mix(a: f32, b: f32, k: f32) -> f32 {
    a + (b - a) * k
}

/// Where the ring goes: its item, and what cuts it off.
#[derive(Clone, Copy)]
struct Shape {
    item: Bounds<Pixels>,
    clip: Bounds<Pixels>,
    radius: Pixels,
    /// How many dialogs lay over its item when it was laid out.
    layer: u32,
}

impl Shape {
    fn new(item: Bounds<Pixels>, clip: Bounds<Pixels>, radius: Pixels, layer: u32) -> Self {
        Shape {
            item,
            // Clipped like its item, plus room for the ring outside it.
            clip: clip.dilate(px(REACH + 1.)),
            radius: radius.min(item.size.height / 2.).min(item.size.width / 2.),
            layer,
        }
    }

    fn drawn(self) -> Line {
        Line {
            item: self.item,
            clip: self.clip,
            radius: self.radius,
            grow: 0.,
            alpha: 1.,
        }
    }
}

/// The ring as it's drawn in one frame.
#[derive(Clone, Copy)]
struct Line {
    /// What it's round.
    item: Bounds<Pixels>,
    clip: Bounds<Pixels>,
    radius: Pixels,
    /// How much further out than at rest it is; further in, below 0.
    grow: f32,
    alpha: f32,
}

impl Line {
    /// The line's outer edge.
    fn outer(self) -> Bounds<Pixels> {
        self.item.dilate(px(REACH + self.grow))
    }

    /// Going, `seconds` after it began to: in under its item, and faded.
    /// None once it's gone.
    fn leaving(self, seconds: f32, pace: f32) -> Option<Line> {
        let t = seconds / mix(0.12, 0.075, pace);
        let k = motion::ease_out(t);
        (t < 1.).then(|| Line {
            grow: self.grow - MIDDLE * mix(1.2, 0.4, pace) * k,
            alpha: self.alpha * (1. - k),
            ..self
        })
    }
}

#[derive(Clone, Copy, Default)]
struct Spring {
    at: f32,
    speed: f32,
}

impl Spring {
    fn at(at: Pixels) -> Self {
        Spring {
            at: at.into(),
            speed: 0.,
        }
    }

    fn pull(&mut self, to: f32, (rate, damping): (f32, f32), seconds: f32) {
        self.speed +=
            (rate * rate * (to - self.at) - 2. * damping * rate * self.speed) * seconds;
        self.at += self.speed * seconds;
    }

    fn rests_at(&self, to: f32) -> bool {
        (self.at - to).abs() < 0.05 && self.speed.abs() < 3.
    }
}

/// The ring's edges as it slides, each on a spring of its own.
#[derive(Clone, Copy)]
struct Edges {
    left: Spring,
    top: Spring,
    right: Spring,
    bottom: Spring,
    corner: Spring,
}

impl Edges {
    fn of(line: Line) -> Self {
        let item = line.item.dilate(px(line.grow));
        Edges {
            left: Spring::at(item.left()),
            top: Spring::at(item.top()),
            right: Spring::at(item.right()),
            bottom: Spring::at(item.bottom()),
            corner: Spring::at((line.radius + px(line.grow)).max(px(0.))),
        }
    }

    fn pull(&mut self, to: &Shape, pace: f32, seconds: f32) {
        let lead = (mix(33., 92., pace), mix(0.9, 1., pace));
        let trail = (mix(20., 68., pace), mix(0.94, 1., pace));
        let [left, top, right, bottom] = [
            to.item.left(),
            to.item.top(),
            to.item.right(),
            to.item.bottom(),
        ]
        .map(f32::from);
        // Which way it's going: those edges lead.
        let rightwards = left + right > self.left.at + self.right.at;
        let down = top + bottom > self.top.at + self.bottom.at;
        let rate = |leads: bool| if leads { lead } else { trail };
        self.left.pull(left, rate(!rightwards), seconds);
        self.right.pull(right, rate(rightwards), seconds);
        self.top.pull(top, rate(!down), seconds);
        self.bottom.pull(bottom, rate(down), seconds);
        self.corner.pull(to.radius.into(), lead, seconds);
    }

    /// Its item moved (its page scrolled) or changed size: they go with it.
    fn carry(&mut self, from: &Shape, to: &Shape) {
        self.left.at += f32::from(to.item.left() - from.item.left());
        self.right.at += f32::from(to.item.right() - from.item.right());
        self.top.at += f32::from(to.item.top() - from.item.top());
        self.bottom.at += f32::from(to.item.bottom() - from.item.bottom());
    }

    fn rest_at(&self, to: &Shape) -> bool {
        self.left.rests_at(to.item.left().into())
            && self.right.rests_at(to.item.right().into())
            && self.top.rests_at(to.item.top().into())
            && self.bottom.rests_at(to.item.bottom().into())
            && self.corner.rests_at(to.radius.into())
    }

    /// How tight it's pulled in, 0 to 1, by how fast its middle goes.
    fn tuck(&self) -> f32 {
        let across = (self.left.speed + self.right.speed) / 2.;
        let down = (self.top.speed + self.bottom.speed) / 2.;
        1. - (-across.hypot(down) / 700.).exp()
    }
}

/// How the ring comes to its item.
enum Way {
    /// It's there.
    There,
    /// Sliding from the last, its edges worked out up to then.
    Slide(Edges, Instant),
    /// Out from under it.
    Rise,
}

/// The ring at its item, or on its way, and those before it leaving.
struct Glide {
    id: ElementId,
    to: Shape,
    way: Way,
    start: Instant,
    /// How fast the keys were coming as it set off, 0 to 1.
    pace: f32,
    /// What cut the ring off where it slides from.
    from_clip: Option<Bounds<Pixels>>,
    /// The rings before it, as each was when the focus left it.
    leaving: Vec<(Line, Instant)>,
    /// As last drawn.
    seen: Line,
}

impl Glide {
    /// The ring at `now`, the keys coming at `pace`, and whether it still
    /// moves.
    fn sample(&mut self, now: Instant, pace: f32) -> (Line, bool) {
        let mut line = self.to.drawn();
        let since = |then| now.saturating_duration_since(then).as_secs_f32();
        let moving = match &mut self.way {
            Way::There => false,
            Way::Slide(edges, last) => {
                // After a second it's long there.
                let mut left = since(*last).min(1.);
                *last = now;
                while left > 0. {
                    edges.pull(&self.to, pace, left.min(STEP));
                    left -= STEP;
                }
                let moving = !edges.rest_at(&self.to);
                if moving {
                    line.item = Bounds::from_corners(
                        point(px(edges.left.at), px(edges.top.at)),
                        point(px(edges.right.at), px(edges.bottom.at)),
                    );
                    line.radius = px(edges.corner.at.max(0.));
                    line.grow = -1.05 * MIDDLE * edges.tuck() * mix(1., 0.35, pace);
                    line.clip = self
                        .from_clip
                        .map_or(line.clip, |clip| clip.union(&line.clip));
                }
                moving
            }
            Way::Rise => {
                let t = since(self.start);
                let spring = t * mix(0.9, 1.5, self.pace);
                // A touch past its place, and back.
                let out = (-19. * spring).exp()
                    * ((20. * spring).cos() + 0.95 * (20. * spring).sin());
                let moving = spring < 0.5;
                if moving {
                    line.grow = -MIDDLE * mix(1.7, 0.6, self.pace) * out;
                    line.alpha = motion::ease_out(t / mix(0.1, 0.035, self.pace));
                }
                moving
            }
        };
        if !moving {
            self.way = Way::There;
            self.from_clip = None;
        }
        self.seen = line;
        (line, moving)
    }

    /// Whether the ring slides from the item at `from` to the one at `to`.
    fn slides(from: &Shape, to: &Shape) -> bool {
        let (a, b) = (from.item, to.item);
        let across = (b.left() - a.right()).max(a.left() - b.right()).max(px(0.));
        let down = (b.top() - a.bottom()).max(a.top() - b.bottom()).max(px(0.));
        let (wide, wider) = (
            f32::from(a.size.width.min(b.size.width)),
            f32::from(a.size.width.max(b.size.width)),
        );
        f32::from(across).hypot(down.into()) <= FAR && wider <= wide * UNLIKE
    }
}

/// How fast the keys move the ring: 0 for one at a time, 1 for one held.
#[derive(Clone, Copy, Default)]
struct Pace {
    was: f32,
    moved: Option<Instant>,
}

impl Pace {
    /// It at `now`: once no key has come for a while, it falls away.
    fn at(&self, now: Instant) -> f32 {
        let Some(moved) = self.moved else { return 0. };
        let idle = now.saturating_duration_since(moved).as_secs_f32() - 0.12;
        self.was * (-9. * idle.max(0.)).exp()
    }

    /// The ring moves on, at `now`.
    fn moves(&mut self, now: Instant) -> f32 {
        let before = self.at(now);
        let quick = self.moved.map_or(0., |moved| {
            let gap = now.saturating_duration_since(moved).as_secs_f32();
            ((0.26 - gap) / 0.18).clamp(0., 1.)
        });
        self.was = if quick > before {
            mix(before, quick, 0.6)
        } else {
            quick
        };
        self.moved = Some(now);
        self.was
    }
}

#[derive(Default)]
struct State {
    handles: HashMap<ElementId, (FocusHandle, bool)>,
    target: Option<(ElementId, Shape)>,
    glide: Option<Glide>,
    /// How many dialogs have been laid out so far this frame; at paint, how
    /// many are open. A ring is drawn only on the top one.
    layer: u32,
    pace: Pace,
    /// A ring fading away because the keyboard went idle.
    fading: Option<(Line, Instant)>,
    /// Whether a focused tab stop no control marked takes the ring too
    /// ([`Ring::follow_focus`]).
    follow_focus: bool,
}

/// A window's focus ring. Cloning it shares it.
#[derive(Clone, Default)]
pub struct Ring(Rc<RefCell<State>>);

impl Ring {
    /// Starts a frame: forgets where the ring was and the focus handles no
    /// control asked for last frame.
    pub fn begin(&self) {
        let mut state = self.0.borrow_mut();
        state.target = None;
        state.layer = 0;
        state.handles.retain(|_, (_, used)| std::mem::take(used));
    }

    /// Draws the ring round any focused tab stop (an element with a
    /// `tab_index`) that no control has marked, at its own corners: for a
    /// window whose controls are plain tab stops rather than each taking
    /// the ring ([`Ring::control`]).
    pub fn follow_focus(&self, follow: bool) {
        self.0.borrow_mut().follow_focus = follow;
    }

    /// `el`, focusable as `id`, with the ring round it when it has focus, its
    /// corners `radius`.
    pub fn control(
        &self,
        el: Stateful<Div>,
        id: ElementId,
        radius: f32,
        cx: &App,
    ) -> Stateful<Div> {
        let handle = self.handle(id.clone(), cx);
        el.track_focus(&handle)
            .relative()
            .child(self.marker(id, radius, Some(handle)))
    }

    /// The focus handle kept for `id`, if a control has asked for one.
    pub fn existing(&self, id: &ElementId) -> Option<FocusHandle> {
        self.0
            .borrow()
            .handles
            .get(id)
            .map(|(handle, _)| handle.clone())
    }

    /// The focus handle for `id`, made the first time it's asked for and
    /// kept while it's asked for every frame.
    pub fn handle(&self, id: ElementId, cx: &App) -> FocusHandle {
        let mut s = self.0.borrow_mut();
        let (handle, used) = s
            .handles
            .entry(id)
            .or_insert_with(|| (cx.focus_handle().tab_stop(true), true));
        *used = true;
        handle.clone()
    }

    /// Marks where the ring goes, filling its (relative) parent: round the
    /// parent whenever `handle` has focus, or always with none (for an item
    /// that holds focus on another's behalf).
    pub fn marker(
        &self,
        id: ElementId,
        radius: f32,
        handle: Option<FocusHandle>,
    ) -> impl IntoElement + use<> {
        let ring = self.clone();
        canvas(
            move |bounds, w, _| {
                if handle.as_ref().is_some_and(|h| !h.is_focused(w)) {
                    return;
                }
                let visible = bounds.intersect(&w.content_mask().bounds);
                if visible.size.width <= px(0.) || visible.size.height <= px(0.) {
                    return;
                }
                let layer = ring.0.borrow().layer;
                let shape = Shape::new(bounds, w.content_mask().bounds, px(radius), layer);
                ring.0.borrow_mut().target = Some((id, shape));
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
    }

    /// Placed before a dialog: the rings of items under it stay hidden while
    /// it's open, as it covers them.
    pub fn raise(&self) -> impl IntoElement + use<> {
        let ring = self.clone();
        canvas(
            move |_, _, _| ring.0.borrow_mut().layer += 1,
            |_, _, _, _| {},
        )
        .absolute()
        .size_0()
    }

    /// The ring itself, placed last in the window so it draws over all:
    /// shown while `keyboard` says the keyboard is in use, sliding when
    /// `animations` are on. Its colour is the [`Style`]'s accent.
    pub fn overlay(&self, keyboard: bool, animations: bool) -> impl IntoElement + use<> {
        let ring = self.clone();
        let drawn = canvas(
            |_, _, _| {},
            move |_, _, w, cx| {
                let colour = cx.global::<Style>().accent;
                let paint = |w: &mut Window, line: Line, moving: bool| {
                    // At rest its edges are on whole device pixels, so its
                    // corners stay clean at any scale; moving, it's drawn
                    // where it is, as whole pixels would shake it.
                    let scale = w.scale_factor();
                    let snap = |v: Pixels| px((f32::from(v) * scale).round() / scale);
                    let outer = line.outer();
                    if outer.size.width <= px(0.) || outer.size.height <= px(0.) {
                        return;
                    }
                    let bounds = if moving {
                        outer
                    } else {
                        Bounds::from_corners(
                            point(snap(outer.left()), snap(outer.top())),
                            point(snap(outer.right()), snap(outer.bottom())),
                        )
                    };
                    let radius = (line.radius + px(REACH + line.grow)).max(px(0.));
                    // Never on the shadow round a floating window.
                    let inset = w.client_inset().unwrap_or_default();
                    let window = Bounds::new(point(px(0.), px(0.)), w.viewport_size());
                    let clip = line.clip.intersect(&window.dilate(-inset));
                    w.with_content_mask(Some(ContentMask::new(clip)), |w| {
                        w.paint_quad(quad(
                            bounds,
                            radius,
                            transparent_black(),
                            snap(px(LINE)),
                            colour.opacity(line.alpha),
                            BorderStyle::Solid,
                        ))
                    });
                };
                let mut s = ring.0.borrow_mut();
                let now = motion::now();
                let top = s.layer;
                // Unmarked, the focused tab stop takes it, where the window
                // asks for that.
                let unmarked = s
                    .follow_focus
                    .then(|| w.focused_tab_stop())
                    .flatten()
                    .map(|stop| {
                        // A control with no corners of its own is ringed as
                        // a control's are rounded: never as a box, and never
                        // a capsule round a card.
                        let radius = if stop.radius > px(0.) {
                            stop.radius
                        } else {
                            px(crate::style::radius::BUTTON)
                        };
                        (
                            ElementId::FocusHandle(stop.focus),
                            Shape::new(stop.bounds, stop.clip, radius, top),
                        )
                    });
                let Some((id, to)) = s
                    .target
                    .clone()
                    .or(unmarked)
                    .filter(|(_, shape)| keyboard && shape.layer == top)
                else {
                    // Hidden, it goes in under its item.
                    if let Some(glide) = s.glide.take().filter(|_| animations) {
                        s.fading = Some((glide.seen, now));
                    }
                    if let Some((line, start)) = s.fading {
                        let gone = now.saturating_duration_since(start).as_secs_f32();
                        match line.leaving(gone, 0.) {
                            Some(line) => {
                                paint(w, line, true);
                                motion::next_frame(w);
                            }
                            None => s.fading = None,
                        }
                    }
                    return;
                };
                s.fading = None;
                if !animations {
                    paint(w, to.drawn(), false);
                    s.glide = Some(Glide {
                        id,
                        to,
                        way: Way::There,
                        start: now,
                        pace: 0.,
                        from_clip: None,
                        leaving: Vec::new(),
                        seen: to.drawn(),
                    });
                    return;
                }
                let mut glide = match s.glide.take() {
                    Some(mut glide) if glide.id == id => {
                        if let Way::Slide(edges, _) = &mut glide.way {
                            edges.carry(&glide.to, &to);
                        }
                        glide.to = to;
                        glide
                    }
                    // Not from under a dialog, nor back out of one.
                    before => {
                        let before = before.filter(|before| before.to.layer == to.layer);
                        let pace = s.pace.moves(now);
                        let slides =
                            before.as_ref().is_some_and(|b| Glide::slides(&b.to, &to));
                        let mut leaving = Vec::new();
                        let mut from_clip = None;
                        let mut way = Way::Rise;
                        if let Some(before) = before {
                            leaving = before.leaving;
                            if slides {
                                from_clip = Some(before.seen.clip);
                                // Sliding already, it carries on from where
                                // and how fast it was.
                                way = match before.way {
                                    Way::Slide(edges, last) => Way::Slide(edges, last),
                                    _ => Way::Slide(Edges::of(before.seen), now),
                                };
                            } else {
                                leaving.push((before.seen, now));
                            }
                        }
                        Glide {
                            id,
                            to,
                            way,
                            start: now,
                            pace,
                            from_clip,
                            leaving,
                            seen: to.drawn(),
                        }
                    }
                };
                let pace = glide.pace;
                glide.leaving.retain(|(line, start)| {
                    let gone = now.saturating_duration_since(*start).as_secs_f32();
                    line.leaving(gone, pace)
                        .map(|line| paint(w, line, true))
                        .is_some()
                });
                let (line, moving) = glide.sample(now, s.pace.at(now));
                paint(w, line, moving);
                if moving || !glide.leaving.is_empty() {
                    motion::next_frame(w);
                }
                s.glide = Some(glide);
            },
        )
        .absolute()
        .inset_0();
        // As late as a popover, and after those placed before it, so it's
        // over the cards whose controls it goes round.
        skaera::deferred(drawn).with_priority(1)
    }

    /// The ring's corners, from the item's centre outwards.
    #[cfg(test)]
    pub(crate) fn corners(&self) -> Option<f32> {
        let state = self.0.borrow();
        state.target.as_ref().map(|(_, shape)| f32::from(shape.radius))
    }

    /// The outer edge of the ring's line as last drawn, and where it settles.
    #[cfg(any(test, feature = "test-support"))]
    pub fn trajectory(&self) -> Option<(Bounds<Pixels>, Bounds<Pixels>)> {
        let state = self.0.borrow();
        let glide = state.glide.as_ref()?;
        Some((glide.seen.outer(), glide.to.drawn().outer()))
    }

    /// Where the last ring to leave, still fading, was when it began to.
    #[cfg(any(test, feature = "test-support"))]
    pub fn leaving(&self) -> Option<Bounds<Pixels>> {
        let state = self.0.borrow();
        let (line, _) = state.glide.as_ref()?.leaving.last()?;
        Some(line.outer())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use skaera::size;
    use std::time::Duration;

    fn shape(x: f32, y: f32, w: f32, h: f32) -> Shape {
        let all = Bounds::new(point(px(0.), px(0.)), size(px(2000.), px(2000.)));
        let item = Bounds::new(point(px(x), px(y)), size(px(w), px(h)));
        Shape::new(item, all, px(8.), 0)
    }

    fn slide(from: Shape, to: Shape, now: Instant) -> Glide {
        Glide {
            id: "to".into(),
            to,
            way: Way::Slide(Edges::of(from.drawn()), now),
            start: now,
            pace: 0.,
            from_clip: None,
            leaving: Vec::new(),
            seen: from.drawn(),
        }
    }

    const FRAME: Duration = Duration::from_micros(11_111);

    /// The edge facing the way it goes leads and the other trails, the gap
    /// closes as it speeds and opens as it lands, and it rests exactly there.
    #[test]
    fn it_slides_pulled_in_and_lands_with_its_gap() {
        for (pace, most) in [(0., 24), (1., 9)] {
            let (from, to) = (shape(0., 0., 100., 100.), shape(110., 0., 100., 100.));
            let start = Instant::now();
            let mut glide = slide(from, to, start);
            let (mut tightest, mut widest, mut frames) = (0f32, 0f32, 0);
            loop {
                frames += 1;
                let (line, moving) = glide.sample(start + FRAME * frames, pace);
                if !moving {
                    assert_eq!(line.item, to.item);
                    assert_eq!(line.grow, 0.);
                    break;
                }
                tightest = tightest.min(line.grow);
                widest = widest.max(line.item.size.width.into());
                // Never tighter than its item's edge.
                assert!(line.grow > -REACH, "{}", line.grow);
            }
            assert!(widest > 101., "its front leads: {widest}");
            let pulled = if pace == 0. { -2.5 } else { -0.8 };
            assert!(tightest < pulled, "{tightest} at pace {pace}");
            assert!(frames < most * 3, "{frames} frames at pace {pace}");
        }
    }

    /// Its item moving as it slides (a page scrolling) takes it along, whole.
    #[test]
    fn it_stays_on_an_item_that_scrolls() {
        let (from, to) = (shape(0., 0., 100., 100.), shape(110., 0., 100., 100.));
        let start = Instant::now();
        let (mut still, mut scrolled) = (slide(from, to, start), slide(from, to, start));
        for frame in 1..6 {
            let next = shape(110., -30. * frame as f32, 100., 100.);
            if let Way::Slide(edges, _) = &mut scrolled.way {
                edges.carry(&scrolled.to, &next);
            }
            scrolled.to = next;
            let now = start + FRAME * frame;
            let (a, _) = still.sample(now, 0.);
            let (b, _) = scrolled.sample(now, 0.);
            let moved = f32::from(b.item.top() - a.item.top()) + 30. * frame as f32;
            assert!(moved.abs() < 0.01, "{moved}");
            assert!((f32::from(b.item.left() - a.item.left())).abs() < 0.01);
        }
    }

    #[test]
    fn it_slides_only_between_near_and_like_items() {
        let from = shape(0., 0., 100., 40.);
        assert!(Glide::slides(&from, &shape(172., 0., 100., 40.)));
        assert!(!Glide::slides(&from, &shape(173., 0., 100., 40.)));
        assert!(Glide::slides(&from, &shape(0., 50., 260., 40.)));
        assert!(!Glide::slides(&from, &shape(0., 50., 261., 40.)));
        assert!(!Glide::slides(&from, &shape(0., 50., 38., 40.)));
    }

    #[test]
    fn a_held_key_quickens_it_and_letting_go_calms_it() {
        let mut pace = Pace::default();
        let mut now = Instant::now();
        assert_eq!(pace.moves(now), 0.);
        now += Duration::from_millis(400);
        assert_eq!(pace.moves(now), 0., "one key at a time");
        for _ in 0..8 {
            now += Duration::from_millis(33);
            pace.moves(now);
        }
        assert!(pace.at(now) > 0.99);
        assert!(pace.at(now + Duration::from_millis(100)) > 0.99);
        assert!(pace.at(now + Duration::from_millis(500)) < 0.05);
    }
}
