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
//! It doesn't travel ("All together", chosen from mockups): it's on the new
//! item at full strength on its first frame, however far that is, and its gap
//! opens from the side it came in by, the line a little thicker the longer the
//! jump, all at rest within a fifth of a second. The old one goes in under its
//! item as it fades. Keys held down make all of it smaller and quicker. While
//! its item moves (a page scrolling), it stays on it. An arrow with nowhere to
//! go moves it a little that way and back
//! ([`Window::take_focus_stopped`]).

use crate::motion;
use crate::style::Style;
use skaera::prelude::*;
use skaera::{
    App, BorderStyle, Bounds, ContentMask, Corners, Div, Edges, ElementId,
    FocusDirection, FocusHandle, KeptFocus, Pixels, Point, Shapes, Stateful, Window,
    canvas, point, px, quad, transparent_black,
};
use std::{cell::RefCell, collections::HashMap, rc::Rc, time::Instant};

/// Take focus after an overlay is drawn. Keep explicit focus (e.g. Search)
/// and safe defaults such as Cancel, but don't start typing on a phone.
pub(crate) fn open_overlay(
    owner: FocusHandle,
    initial: Option<FocusHandle>,
    window: &mut Window,
    cx: &mut App,
) {
    window.defer(cx, move |window, cx| {
        if !owner.contains_focused(window, cx) {
            let first = initial.filter(|field| {
                !window.types_on_screen()
                    || !field.has_key_context(window, crate::text_input::TEXT_INPUT_CONTEXT)
            });
            window.focus(first.as_ref().unwrap_or(&owner));
        }
    });
}

/// Whether the keyboard's focus is on the control at `bounds`: the focused
/// tab stop, while focus is visible ([`Window::focus_visible`]). A fill
/// inside a control (or one reaching past a row's edges) shows its hover
/// state then, so a focused control looks as one under the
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
/// How far a jump is, in points, for its ring to start at its thickest.
const JUMP: f32 = 420.;
/// How far a key with nowhere to go moves the ring, in points.
const BUMP: f32 = 5.;
/// How long it takes to hide once the keyboard isn't in use, in seconds.
const HIDE: f32 = 0.25;

fn mix(a: f32, b: f32, k: f32) -> f32 {
    a + (b - a) * k
}

/// From 0 to 1 over `length` seconds, beginning `late`, slowing as it lands.
fn landing(seconds: f32, length: f32, late: f32) -> f32 {
    1. - (1. - ((seconds - late) / length).clamp(0., 1.)).powi(3)
}

/// From 0 to 1 over `length` seconds, beginning `late`, slow at both ends.
fn easing(seconds: f32, length: f32, late: f32) -> f32 {
    let k = ((seconds - late) / length).clamp(0., 1.);
    if k < 0.5 {
        4. * k.powi(3)
    } else {
        1. - (2. - 2. * k).powi(3) / 2.
    }
}

/// Where the ring goes: its item, and what cuts it off.
#[derive(Clone, Copy)]
struct Shape {
    item: Bounds<Pixels>,
    clip: Bounds<Pixels>,
    /// Which sides of that the ring may go past as it's thicker: none where
    /// more is scrolled out of sight, as a bar may be there.
    open: Edges<bool>,
    /// Each corner's radius.
    radius: Corners<Pixels>,
    /// How many dialogs lay over its item when it was laid out.
    layer: u32,
}

impl Shape {
    fn new(item: Bounds<Pixels>, clip: Bounds<Pixels>, radius: Corners<Pixels>, layer: u32) -> Self {
        Shape {
            item,
            // Clipped like its item, plus room for the ring outside it.
            clip: clip.dilate(px(skaera::RING_ROOM)),
            open: Edges::all(true),
            radius: radius.map(|r| (*r).min(item.size.height / 2.).min(item.size.width / 2.)),
            layer,
        }
    }

    /// Cut off by the edge of what it scrolls in, too.
    fn cut(mut self, edge: Option<Bounds<Pixels>>) -> Self {
        if let Some(edge) = edge {
            // A hundredth of a point is only rounding.
            let near = px(0.01);
            self.open = Edges {
                top: edge.top() <= self.clip.top() + near,
                right: edge.right() >= self.clip.right() - near,
                bottom: edge.bottom() >= self.clip.bottom() - near,
                left: edge.left() <= self.clip.left() + near,
            };
            self.clip = self.clip.intersect(&edge);
        }
        self
    }

    fn drawn(self) -> Line {
        Line {
            item: self.item,
            clip: self.clip,
            radius: self.radius,
            gaps: Edges::all(GAP),
            thick: LINE,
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
    radius: Corners<Pixels>,
    /// From the item to the line's inner edge, on each side; under the
    /// item's edge, below 0.
    gaps: Edges<f32>,
    /// How thick the line is, outward from there.
    thick: f32,
    alpha: f32,
}

impl Line {
    /// The line's outer edge.
    fn outer(self) -> Bounds<Pixels> {
        let out = |gap: f32| px(gap + self.thick);
        Bounds::from_corners(
            point(
                self.item.left() - out(self.gaps.left),
                self.item.top() - out(self.gaps.top),
            ),
            point(
                self.item.right() + out(self.gaps.right),
                self.item.bottom() + out(self.gaps.bottom),
            ),
        )
    }

    /// The outer edge's corners, round the item's own.
    fn corners(self) -> Corners<Pixels> {
        let out = |radius: Pixels, a: f32, b: f32| {
            (radius + px((a + b) / 2. + self.thick)).max(px(0.))
        };
        let (gaps, radius) = (self.gaps, self.radius);
        Corners {
            top_left: out(radius.top_left, gaps.top, gaps.left),
            top_right: out(radius.top_right, gaps.top, gaps.right),
            bottom_right: out(radius.bottom_right, gaps.bottom, gaps.right),
            bottom_left: out(radius.bottom_left, gaps.bottom, gaps.left),
        }
    }

    /// Going, `seconds` after it began to: in under its item, and faded.
    /// None once it's gone.
    fn leaving(self, seconds: f32, pace: f32) -> Option<Line> {
        let k = landing(seconds, mix(0.07, 0.05, pace), 0.);
        (k < 1.).then(|| Line {
            gaps: self.gaps.map(|gap| gap - 0.7 * inset(pace) * k),
            alpha: self.alpha * (1. - k),
            ..self
        })
    }

    /// Hidden, `seconds` after it began to be: as [`Self::leaving`], but slow
    /// enough to be seen to go, as nothing takes its place. None once it's gone.
    fn hiding(self, seconds: f32) -> Option<Line> {
        let k = easing(seconds, HIDE, 0.);
        (k < 1.).then(|| Line {
            gaps: self.gaps.map(|gap| gap - 0.7 * inset(0.) * k),
            alpha: self.alpha * (1. - k),
            ..self
        })
    }

    /// It `by` points toward `way`, as far as `window` has room: a key had
    /// nowhere to go.
    fn moved(self, way: FocusDirection, by: f32, window: Bounds<Pixels>) -> Line {
        let outer = self.outer();
        let (room, along) = match way {
            FocusDirection::Up => (outer.top() - window.top(), point(0., -1.)),
            FocusDirection::Down => (window.bottom() - outer.bottom(), point(0., 1.)),
            FocusDirection::Left => (outer.left() - window.left(), point(-1., 0.)),
            FocusDirection::Right => (window.right() - outer.right(), point(1., 0.)),
        };
        let by = by.min(f32::from(room).max(0.));
        let offset = point(px(along.x * by), px(along.y * by));
        Line {
            item: self.item + offset,
            // Past what cuts its item off, too.
            clip: self.clip.dilate(px(by)),
            ..self
        }
    }

    /// Its line no thicker than `window` has room for: thickened at the
    /// window's edge, it stays whole.
    fn within(mut self, window: Bounds<Pixels>) -> Line {
        let outer = self.outer();
        let room = (outer.left() - window.left())
            .min(outer.top() - window.top())
            .min(window.right() - outer.right())
            .min(window.bottom() - outer.bottom());
        self.thick = (self.thick + f32::from(room).min(0.)).max(self.thick.min(LINE));
        self
    }
}

/// How far in each side of the gap starts: the line's middle on the item's
/// edge, less with a key held.
fn inset(pace: f32) -> f32 {
    MIDDLE * mix(1., 0.45, pace)
}

/// The page an item is in, and where that was scrolled to.
#[derive(Clone)]
struct Page {
    scrolled: Rc<RefCell<Point<Pixels>>>,
    at: Point<Pixels>,
}

/// A ring as it was when the focus left it, and when.
struct Left {
    layer: u32,
    line: Line,
    start: Instant,
    page: Option<Page>,
}

impl Left {
    /// It at `now`, gone on with its page and `going` as that says, so many
    /// seconds in. None once it's gone.
    fn at(&self, now: Instant, going: impl Fn(Line, f32) -> Option<Line>) -> Option<Line> {
        let gone = now.saturating_duration_since(self.start).as_secs_f32();
        let mut line = going(self.line, gone)?;
        if let Some(page) = &self.page {
            line.item = line.item + (*page.scrolled.borrow() - page.at);
        }
        Some(line)
    }
}

/// The ring at its item, its gap opening, and those before it leaving. It's
/// on its item from its first frame: nothing travels between two.
struct Glide {
    id: ElementId,
    to: Shape,
    start: Instant,
    /// How fast the keys were coming as it set off, 0 to 1.
    pace: f32,
    /// Which way it came, and how far as a share of the longest jump: none
    /// where there was no ring before it.
    came: Option<(FocusDirection, f32)>,
    /// The rings before it, as each was when the focus left it.
    leaving: Vec<Left>,
    /// As last drawn, and the page it was in then.
    seen: Line,
    page: Option<Page>,
}

impl Glide {
    /// It as last drawn, the focus leaving it at `now`.
    fn left(&self, now: Instant) -> Left {
        Left {
            layer:self.to.layer,
            line: self.seen,
            start: now,
            page: self.page.clone(),
        }
    }

    /// The ring at `now`, and whether it still moves.
    fn sample(&mut self, now: Instant) -> (Line, bool) {
        let mut line = self.to.drawn();
        let t = now.saturating_duration_since(self.start).as_secs_f32();
        let pace = self.pace;
        let (way, jump) = match self.came {
            Some((way, jump)) => (Some(way), jump),
            None => (None, 0.),
        };
        let thin = easing(t, mix(0.13, 0.05, pace), mix(0.05, 0., pace));
        let extra = LINE * mix(0.8, 0.1, pace) * jump * (1. - thin);
        // The side it came in from opens first, the far one last.
        let open = |side: FocusDirection| {
            let late = match way {
                Some(way) if side == way.opposite() => 0.,
                Some(way) if side == way => 0.04,
                Some(_) => 0.02,
                None => 0.,
            };
            landing(t, mix(0.15, 0.05, pace), late * (1. - pace))
        };
        let gap = |side| GAP - inset(pace) * (1. - open(side));
        line.gaps = Edges {
            top: gap(FocusDirection::Up),
            right: gap(FocusDirection::Right),
            bottom: gap(FocusDirection::Down),
            left: gap(FocusDirection::Left),
        };
        line.thick += extra;
        // Room for what it's thicker by, where its item is cut off.
        let past = self.to.open.map(|open| if *open { px(extra) } else { px(0.) });
        line.clip = line.clip.extend(past);
        let moving = t < 0.19;
        if !moving {
            line = self.to.drawn();
        }
        self.seen = line;
        (line, moving)
    }

    /// Which way the ring goes from the item at `from` to the one at `to`,
    /// along the axis with the more empty space between them; and how far,
    /// from 0.15 to 1.
    fn came(from: &Shape, to: &Shape) -> (FocusDirection, f32) {
        let (a, b) = (from.item, to.item);
        let across = (b.left() - a.right()).max(a.left() - b.right());
        let down = (b.top() - a.bottom()).max(a.top() - b.bottom());
        let by = b.center() - a.center();
        let way = match (across > down, by.x > px(0.), by.y > px(0.)) {
            (true, true, _) => FocusDirection::Right,
            (true, false, _) => FocusDirection::Left,
            (false, _, true) => FocusDirection::Down,
            (false, _, false) => FocusDirection::Up,
        };
        let far = f32::from(by.x).hypot(by.y.into());
        (way, (far / JUMP).clamp(0.15, 1.))
    }
}

/// How far a key with nowhere to go has the ring `seconds` after it, in
/// points. None once it's back.
fn bump(seconds: f32) -> Option<f32> {
    let k = seconds / 0.045;
    (seconds < 0.4).then(|| BUMP * k * (1. - k).exp())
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

struct Overlay {
    keyboard: bool,
    animations: bool,
}

#[derive(Default)]
struct State {
    handles: HashMap<ElementId, (FocusHandle, bool)>,
    target: Option<(ElementId, Shape)>,
    glide: Option<Glide>,
    /// How many dialogs have been laid out so far this frame; at paint, how
    /// many are open. A ring is drawn only on the top one.
    layer: u32,
    /// The window supplies one draw per frame. The top surface gets first use.
    overlay: Option<Overlay>,
    pace: Pace,
    /// The last arrow with nowhere to go, and when.
    bump: Option<(FocusDirection, Instant)>,
    /// A ring fading away because the keyboard went idle.
    fading: Option<Left>,
    /// Where what the target is in is scrolled to.
    scrolled: Option<Rc<RefCell<Point<Pixels>>>>,
    /// What cuts it off there.
    edge: Option<Bounds<Pixels>>,
    /// Whether a focused tab stop no control marked takes the ring too
    /// ([`Ring::follow_focus`]).
    follow_focus: bool,
}

/// Where the focus was ([`Ring::place`]).
#[derive(Clone, Debug)]
pub struct FocusPlace {
    /// The control that had it, if it's one of the ring's.
    control: Option<ElementId>,
    kept: KeptFocus,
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
        state.scrolled = None;
        state.edge = None;
        state.layer = 0;
        state.overlay = None;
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
            .child(self.marker(id, radius, Some(handle)))
    }

    /// [`Ring::control`] for a row on a card ([`crate::SwitchRow`],
    /// [`crate::ComboRow`]): round the whole row, clear of the card's edges
    /// and the lines between rows, not close round its words.
    pub fn card_row(&self, el: Stateful<Div>, id: ElementId, cx: &App) -> Stateful<Div> {
        let handle = self.handle(id.clone(), cx);
        let marker = self.marker(id, crate::preferences::LIT_RADIUS, Some(handle.clone()));
        el.track_focus(&handle)
            .child(crate::preferences::lit_place().child(marker))
    }

    /// [`Ring::control`] for a toggle of a [`crate::ToggleGroup`]: the line
    /// lies in the track's edge, close round the toggle, rather than across the
    /// track and the toggle beside it.
    pub fn toggle(&self, mut el: Stateful<Div>, id: ElementId, cx: &App) -> Stateful<Div> {
        use crate::toggle_group::{EDGE, INNER};
        // As far in as the ring reaches past the track.
        let within = REACH - EDGE;
        let handle = self.handle(id.clone(), cx);
        // A round group's toggles have round ends, and so has their ring.
        let corner = el.style().corner_radii.top_left;
        let round = corner.is_some_and(|corner| corner.to_pixels(px(16.)) > px(INNER));
        let corners = if round { 999. } else { INNER - within };
        let marker = self.marker(id, corners, Some(handle.clone()));
        el.track_focus(&handle)
            .child(skaera::div().absolute().inset(px(within)).child(marker))
    }

    /// The focus handle kept for `id`, if a control has asked for one.
    pub fn existing(&self, id: &ElementId) -> Option<FocusHandle> {
        self.0
            .borrow()
            .handles
            .get(id)
            .map(|(handle, _)| handle.clone())
    }

    /// Where the focus is, for [`Ring::give_back`] once what it's on is shown
    /// again, such as the page another opens over. None if nothing has it.
    pub fn place(&self, window: &Window, cx: &App) -> Option<FocusPlace> {
        let kept = window.keep_focus(cx)?;
        let focus = window.focused(cx)?;
        let state = self.0.borrow();
        let control = state.handles.iter().find(|(_, (handle, _))| *handle == focus);
        let control = control.map(|(id, _)| id.clone());
        Some(FocusPlace { control, kept })
    }

    /// Gives the focus back to what had it at `place`. A control has it as
    /// it's drawn next: with the ring only if the keyboard is in use.
    pub fn give_back(&self, place: &FocusPlace, window: &mut Window, cx: &App) {
        // Its handle may be another since: one is kept only while it's drawn.
        match &place.control {
            Some(id) => window.focus(&self.handle(id.clone(), cx)),
            None => window.return_focus(&place.kept),
        }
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
        let (page, held) = (self.clone(), handle.clone());
        canvas(
            move |bounds, w, _| {
                if handle.as_ref().is_some_and(|h| !h.is_focused(w)) {
                    return;
                }
                let clip = w.ring_here();
                let visible = bounds.intersect(&clip);
                if visible.size.width <= px(0.) || visible.size.height <= px(0.) {
                    return;
                }
                let layer = ring.0.borrow().layer;
                let shape = Shape::new(bounds, clip, Corners::all(px(radius)), layer);
                ring.0.borrow_mut().target = Some((id, shape));
            },
            move |_, _, w, _| {
                if held.is_none_or(|h| h.is_focused(w)) {
                    let mut state = page.0.borrow_mut();
                    state.scrolled = w.scrolled_here();
                    state.edge = w.ring_edge();
                }
            },
        )
        .absolute()
        .inset_0()
    }

    /// Placed before a dialog: the rings of items under it stay hidden while
    /// it's open, as it covers them.
    pub fn raise(&self) -> impl IntoElement + use<> {
        let ring = self.clone();
        canvas(
            move |_, _, _| {
                let mut state = ring.0.borrow_mut();
                state.layer += 1;
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_0()
    }

    /// Place last inside a moving focus layer after [`Self::raise`].
    /// The ring then shares the surface's paint transform, even on frames
    /// that only replay the retained picture.
    pub fn local_overlay(&self) -> impl IntoElement + use<> {
        self.surface_overlay(None)
    }

    /// The ring itself, placed last in the window so it draws over all:
    /// shown while `keyboard` says the keyboard is in use, its gap opening
    /// at each item when `animations` are on. Its colour is the [`Style`]'s accent.
    pub fn overlay(&self, keyboard: bool, animations: bool) -> impl IntoElement + use<> {
        let drawn = self.surface_overlay(Some(Overlay { keyboard, animations }));
        skaera::deferred(drawn).with_priority(1)
    }

    fn surface_overlay(&self, root: Option<Overlay>) -> impl IntoElement + use<> {
        let ring = self.clone();
        let layout = self.clone();
        canvas(
            move |_, _, _| {
                let mut state = layout.0.borrow_mut();
                if let Some(options) = root {
                    state.overlay = Some(options);
                    None
                } else {
                    Some((state.layer, state.target.as_ref().map(|(id, _)| id.clone())))
                }
            },
            move |_, layer, w, cx| {
                let mut state = ring.0.borrow_mut();
                // A deferred popup may have registered its own target after
                // this surface. Leave that ring for the window overlay.
                if let Some((depth, marked)) = layer {
                    if depth != state.layer || marked.as_ref() != state.target.as_ref().map(|(id, _)| id)
                        || (marked.is_none() && w.focused_tab_stop().is_none())
                    {
                        return;
                    }
                }
                let Some(Overlay { keyboard, animations }) = state.overlay.take() else {
                    return;
                };
                drop(state);
                let colour = cx.global::<Style>().accent;
                // Never on the shadow round a floating window.
                let window = Bounds::new(point(px(0.), px(0.)), w.viewport_size())
                    .dilate(-w.client_inset().unwrap_or_default());
                let scale = w.scale_factor();
                let paint = move |shapes: &mut Shapes, line: Line, moving: bool| {
                    let line = line.within(window);
                    // At rest its edges are on whole device pixels, so its
                    // corners stay clean at any scale; moving, it's drawn
                    // where it is, as whole pixels would shake it.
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
                    let clip = line.clip.intersect(&window);
                    shapes.paint_quad_in(
                        &ContentMask::new(clip),
                        quad(
                            bounds,
                            line.corners(),
                            transparent_black(),
                            match moving {
                                true => px(line.thick),
                                false => snap(px(line.thick)),
                            },
                            colour.opacity(line.alpha),
                            BorderStyle::Solid,
                        ),
                    );
                };
                let mut s = ring.0.borrow_mut();
                // Heard even with no ring to move, or the next would.
                let stopped = w.take_focus_stopped();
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
                        let radius = if stop.corners.max() > px(0.) {
                            stop.corners
                        } else {
                            Corners::all(px(crate::style::radius::HIGHLIGHT))
                        };
                        (
                            ElementId::FocusHandle(stop.focus),
                            Shape::new(stop.bounds, stop.clip, radius, top)
                                .cut(stop.ring_edge),
                        )
                    });
                let edge = s.edge;
                let marked = s.target.clone().map(|(id, shape)| (id, shape.cut(edge)));
                let target = marked
                    .or(unmarked)
                    .filter(|(_, shape)| keyboard && shape.layer == top);
                if target.as_ref().map(|(id, _)| id) != s.glide.as_ref().map(|glide| &glide.id) {
                    s.bump = None;
                }
                if let Some(way) = stopped {
                    s.bump = Some((way, motion::now()));
                }
                drop(s);
                let ring = ring.clone();
                motion::paint_moving(w, move |shapes| {
                    let mut s = ring.0.borrow_mut();
                    let now = motion::now();
                    let Some((id, to)) = target.clone() else {
                        // Hidden, it goes in under its item.
                        let glide = s.glide.take();
                        if !animations || glide.as_ref().is_some_and(|g|g.to.layer!=top) || s.fading.as_ref().is_some_and(|f| f.layer!=top) {
                            // Never draw a fading ring over a different modal layer.
                            s.fading = None;
                        } else if let Some(glide) = glide {
                            s.fading = Some(glide.left(now));
                        }
                        if let Some(left) = &s.fading {
                            match left.at(now, Line::hiding) {
                                Some(line) => {
                                    paint(shapes, line, true);
                                    return true;
                                }
                                None => s.fading = None,
                            }
                        }
                        return false;
                    };
                    s.fading = None;
                    let page = s.scrolled.as_ref().map(|scrolled| Page {
                        at: *scrolled.borrow(),
                        scrolled: scrolled.clone(),
                    });
                    if !animations {
                        paint(shapes, to.drawn(), false);
                        s.glide = Some(Glide {
                            id,
                            to,
                            start: now,
                            pace: 0.,
                            came: None,
                            leaving: Vec::new(),
                            seen: to.drawn(),
                            page,
                        });
                        return false;
                    }
                    let mut glide = match s.glide.take() {
                        Some(mut glide) if glide.id == id => {
                            glide.to = to;
                            glide.page = page;
                            glide
                        }
                        // Not from under a dialog, nor back out of one.
                        before => {
                            let before = before.filter(|before| before.to.layer == to.layer);
                            let pace = s.pace.moves(now);
                            let came = before.as_ref().map(|b| Glide::came(&b.to, &to));
                            let leaving = before.map_or_else(Vec::new, |before| {
                                let left = before.left(now);
                                let mut leaving = before.leaving;
                                leaving.push(left);
                                leaving
                            });
                            Glide {
                                id,
                                to,
                                start: now,
                                pace,
                                came,
                                leaving,
                                seen: to.drawn(),
                                page,
                            }
                        }
                    };
                    let pace = glide.pace;
                    glide.leaving.retain(|left| {
                        left.at(now, |line, gone| line.leaving(gone, pace))
                            .map(|line| paint(shapes, line, true))
                            .is_some()
                    });
                    let (mut line, mut moving) = glide.sample(now);
                    if let Some((way, at)) = s.bump {
                        let since = now.saturating_duration_since(at).as_secs_f32();
                        match bump(since) {
                            Some(by) => {
                                line = line.moved(way, by, window);
                                moving = true;
                            }
                            None => s.bump = None,
                        }
                    }
                    paint(shapes, line, moving);
                    let moving = moving || !glide.leaving.is_empty();
                    s.glide = Some(glide);
                    moving
                });
            },
        )
        .absolute()
        .inset_0()
    }

    /// The ring's corners, from the item's centre outwards.
    #[cfg(test)]
    pub(crate) fn corners(&self) -> Option<f32> {
        let state = self.0.borrow();
        state.target.as_ref().map(|(_, shape)| f32::from(shape.radius.top_left))
    }

    /// The outer edge of the ring's line as last drawn, and where it settles.
    #[cfg(any(test, feature = "test-support"))]
    pub fn trajectory(&self) -> Option<(Bounds<Pixels>, Bounds<Pixels>)> {
        let state = self.0.borrow();
        let glide = state.glide.as_ref()?;
        Some((glide.seen.outer(), glide.to.drawn().outer()))
    }

    /// What the ring is round, as last drawn, and what cuts it off there.
    #[cfg(test)]
    pub(crate) fn drawn(&self) -> Option<(Bounds<Pixels>, Bounds<Pixels>)> {
        let state = self.0.borrow();
        let seen = state.glide.as_ref()?.seen;
        Some((seen.item, seen.clip))
    }

    /// Where the last ring to leave, still fading, was when it began to.
    #[cfg(any(test, feature = "test-support"))]
    pub fn leaving(&self) -> Option<Bounds<Pixels>> {
        let state = self.0.borrow();
        Some(state.glide.as_ref()?.leaving.last()?.line.outer())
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
        Shape::new(item, all, Corners::all(px(8.)), 0)
    }

    fn arrive(from: Option<Shape>, to: Shape, now: Instant, pace: f32) -> Glide {
        Glide {
            id: "to".into(),
            to,
            start: now,
            pace,
            came: from.map(|from| Glide::came(&from, &to)),
            leaving: Vec::new(),
            seen: to.drawn(),
            page: None,
        }
    }

    fn after(start: Instant, seconds: f32) -> Instant {
        start + Duration::from_secs_f32(seconds)
    }

    /// On its item at once and at full strength however far it came, its gap
    /// opening from the side it came in by, and at rest within a fifth of a
    /// second.
    #[test]
    fn it_opens_on_its_item_from_the_side_it_came_in() {
        let from = shape(0., 0., 100., 100.);
        for x in [110., 1500.] {
            let to = shape(x, 0., 100., 100.);
            let start = Instant::now();
            let mut ring = arrive(Some(from), to, start, 0.);
            let (first, moving) = ring.sample(start);
            assert!(moving);
            assert_eq!((first.item, first.alpha), (to.item, 1.));
            assert_eq!(first.gaps, Edges::all(GAP - MIDDLE));
            let (line, _) = ring.sample(after(start, 0.04));
            let gaps = line.gaps;
            assert!(gaps.left > gaps.top && gaps.top > gaps.right, "{gaps:?}");
            assert_eq!(gaps.top, gaps.bottom);
            let (rest, moving) = ring.sample(after(start, 0.2));
            assert!(!moving);
            assert_eq!((rest.gaps, rest.thick), (Edges::all(GAP), LINE));
        }
    }

    /// The longer the jump the thicker its line, outward from its gap.
    #[test]
    fn a_long_jump_starts_thicker() {
        let from = shape(0., 0., 40., 40.);
        let start = Instant::now();
        let thick = |x: f32, pace: f32| {
            arrive(Some(from), shape(x, 0., 40., 40.), start, pace)
                .sample(start)
                .0
                .thick
        };
        assert!((thick(50., 0.) - LINE * 1.12).abs() < 0.001);
        assert!((thick(210., 0.) - LINE * 1.4).abs() < 0.001);
        assert!((thick(1500., 0.) - LINE * 1.8).abs() < 0.001);
        assert!((thick(1500., 1.) - LINE * 1.1).abs() < 0.001, "a held key");
        let alone = arrive(None, from, start, 0.).sample(start).0;
        assert_eq!(alone.thick, LINE, "with none before it");
    }

    #[test]
    fn it_comes_along_the_axis_with_more_space() {
        let from = shape(0., 0., 100., 40.);
        let way = |x, y| Glide::came(&from, &shape(x, y, 100., 40.)).0;
        assert_eq!(way(150., 60.), FocusDirection::Right);
        assert_eq!(way(-150., 0.), FocusDirection::Left);
        assert_eq!(way(110., 90.), FocusDirection::Down);
        assert_eq!(way(0., -50.), FocusDirection::Up);
    }

    /// The one before goes in and fades where it was.
    #[test]
    fn the_last_ring_leaves_in_place() {
        let was = shape(0., 0., 100., 40.).drawn();
        let going = was.leaving(0.03, 0.).unwrap();
        assert_eq!(going.item, was.item);
        assert!(going.alpha < 0.5 && going.alpha > 0.);
        assert!(going.gaps.left < GAP);
        assert!(was.leaving(0.071, 0.).is_none());
        assert!(was.leaving(0.051, 1.).is_none(), "sooner with a key held");
    }

    /// Hidden with nothing to go to, it's seen to fade: there after a few
    /// frames, and gone within a quarter of a second.
    #[test]
    fn it_fades_as_it_hides() {
        let was = shape(0., 0., 100., 40.).drawn();
        let alpha = |seconds| was.hiding(seconds).map(|line| line.alpha);
        assert!(alpha(0.05).unwrap() > 0.9);
        let half = alpha(HIDE / 2.).unwrap();
        assert!((half - 0.5).abs() < 0.01, "{half}");
        assert!(alpha(HIDE).is_none());
    }

    /// Its item moving as it opens (a page scrolling) has it along.
    #[test]
    fn it_stays_on_an_item_that_scrolls() {
        let start = Instant::now();
        let mut ring = arrive(None, shape(110., 0., 100., 100.), start, 0.);
        for frame in 1..12 {
            ring.to = shape(110., -30. * frame as f32, 100., 100.);
            let (line, _) = ring.sample(after(start, frame as f32 / 90.));
            assert_eq!(line.item, ring.to.item);
        }
    }

    /// Thickened or bumped at the window's edge, its line stays whole.
    #[test]
    fn it_stays_inside_the_window() {
        let window = Bounds::new(point(px(0.), px(0.)), size(px(400.), px(400.)));
        let mut line = shape(6., 100., 100., 40.).drawn();
        line.thick = LINE * 1.8;
        assert_eq!(line.within(window).outer().left(), px(0.));
        let line = shape(6., 100., 100., 40.).drawn();
        let bumped = line.moved(FocusDirection::Left, BUMP, window);
        assert_eq!(bumped.outer().left(), px(0.));
        let bumped = line.moved(FocusDirection::Down, BUMP, window);
        assert_eq!(bumped.item.top() - line.item.top(), px(BUMP));
    }

    #[test]
    fn a_bump_goes_out_and_back() {
        assert_eq!(bump(0.), Some(0.));
        assert!((bump(0.045).unwrap() - BUMP).abs() < 0.001);
        assert!(bump(0.39).unwrap() < 0.05);
        assert_eq!(bump(0.4), None);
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

    /// Rows that take the ring, in a page that's scrolled.
    struct Rows {
        ring: Ring,
        scroll: skaera::ScrollHandle,
        drawn: usize,
        animations: bool,
        shown: bool,
    }

    impl skaera::Render for Rows {
        fn render(&mut self, _: &mut Window, cx: &mut skaera::Context<Self>) -> impl IntoElement {
            self.drawn += 1;
            self.ring.begin();
            let rows = (0..50usize).map(|at| {
                let row = skaera::div().id(at).h(px(20.)).w_full().flex_none();
                self.ring.control(row, ElementId::from(("row", at)), 4., cx)
            });
            let page = skaera::div()
                .id("page")
                .size_full()
                .overflow_y_scroll()
                .track_scroll(&self.scroll)
                .children(rows);
            // Something over the page, which the ring stays under.
            skaera::div()
                .relative()
                .size(px(100.))
                .pt(px(20.))
                .child(page)
                .child(self.ring.overlay(self.shown, self.animations))
        }
    }

    /// With animations off, as while a page leaves, it's gone at once, even
    /// part way through a fade. The focus is back where it was after.
    #[skaera::test]
    fn it_goes_at_once_and_comes_back(cx: &mut skaera::TestAppContext) {
        cx.disable_accessibility();
        cx.update(|cx| {
            let accent = crate::style::DEFAULT_ACCENT;
            cx.set_global(Style::for_scheme("Inter".into(), false, accent));
        });
        let ring = Ring::default();
        let (rows, cx) = cx.add_window_view(|_, _| Rows {
            ring: ring.clone(),
            scroll: skaera::ScrollHandle::new(),
            drawn: 0,
            animations: true,
            shown: true,
        });
        let row = |cx: &mut App, at: usize| ring.handle(ElementId::from(("row", at)), cx);
        cx.update(|window, cx| window.focus(&row(cx, 1)));
        cx.run_until_parked();
        let place = cx.update(|window, cx| ring.place(window, cx)).unwrap();
        for (animations, fades) in [(true, true), (false, false)] {
            rows.update(cx, |rows, cx| {
                (rows.shown, rows.animations) = (false, animations);
                cx.notify();
            });
            cx.run_until_parked();
            assert_eq!(ring.0.borrow().fading.is_some(), fades, "animations {animations}");
        }
        cx.update(|window, cx| {
            window.focus(&row(cx, 3));
            ring.give_back(&place, window, cx);
            assert!(row(cx, 1).is_focused(window));
        });
    }

    #[skaera::test]
    fn it_goes_with_the_page_its_item_is_in(cx: &mut skaera::TestAppContext) {
        // Nothing slides by itself while a screen reader listens.
        cx.disable_accessibility();
        cx.update(|cx| {
            let accent = crate::style::DEFAULT_ACCENT;
            cx.set_global(Style::for_scheme("Inter".into(), false, accent));
        });
        let (page, cx) = cx.add_window_view(|_, _| Rows {
            ring: Ring::default(),
            scroll: skaera::ScrollHandle::new(),
            drawn: 0,
            animations: false,
            shown: true,
        });
        cx.run_until_parked();
        let ring = page.read_with(cx, |page, _| page.ring.clone());
        let step = |cx: &mut skaera::VisualTestContext| {
            cx.simulate_event(skaera::ScrollWheelEvent {
                position: point(px(50.), px(50.)),
                delta: skaera::ScrollDelta::Pixels(point(px(0.), px(-7.))),
                ..Default::default()
            });
            cx.update(|window, cx| window.run_next_frame(cx));
            cx.run_until_parked();
            page.read_with(cx, |page, _| (page.drawn, page.scroll.offset_now().y))
        };
        // With no ring, it slides by itself.
        step(cx);
        let (before, _) = step(cx);
        assert_eq!(step(cx).0, before);
        cx.update(|window, cx| {
            window.set_focus_visible(true);
            ring.handle(ElementId::from(("row", 5usize)), cx).focus(window);
        });
        cx.run_until_parked();
        for _ in 0..12 {
            let (_, offset) = step(cx);
            let (now, _) = ring.trajectory().expect("a ring");
            let row = px(20. + 5. * 20. + 10.) + offset;
            assert!((now.center().y - row).abs() < px(1.), "at {now:?}, its row at {row:?}");
            let clip = ring.0.borrow().target.as_ref().map(|(_, shape)| shape.clip);
            assert!(clip.unwrap().top() >= px(20. - REACH - 1.), "over the header: {clip:?}");
            // With more out of sight above, its ring ends where its row does.
            assert_eq!(drawn_in(&ring).top(), px(20.));
        }
        // With nothing there, the ring has room past the edge.
        let scroll = page.read_with(cx, |page, _| page.scroll.clone());
        cx.update(|window, cx| {
            scroll.set_offset(point(px(0.), px(0.)));
            ring.handle(ElementId::from(("row", 1usize)), cx).focus(window);
            window.refresh();
        });
        cx.run_until_parked();
        assert_eq!(drawn_in(&ring).top(), px(20. - skaera::RING_ROOM));
    }

    /// What the ring is cut off by, as last drawn.
    fn drawn_in(ring: &Ring) -> Bounds<Pixels> {
        ring.0.borrow().glide.as_ref().expect("a ring").to.clip
    }

    #[test]
    fn there_is_room_for_it() {
        assert!(REACH + 1. <= skaera::RING_ROOM);
    }

    /// Down to a row that has the page scroll: the ring on the one before goes
    /// up with that as it fades, not left over what comes there instead.
    #[skaera::test]
    fn the_one_leaving_goes_with_its_page_too(cx: &mut skaera::TestAppContext) {
        cx.update(|cx| {
            let accent = crate::style::DEFAULT_ACCENT;
            cx.set_global(Style::for_scheme("Inter".into(), false, accent));
        });
        let start = Instant::now();
        motion::freeze_clock(Some(start));
        let (page, cx) = cx.add_window_view(|_, _| Rows {
            ring: Ring::default(),
            scroll: skaera::ScrollHandle::new(),
            drawn: 0,
            animations: true,
            shown: true,
        });
        let (ring, scroll) = page.read_with(cx, |page, _| (page.ring.clone(), page.scroll.clone()));
        let to = |cx: &mut skaera::VisualTestContext, row: usize, scrolled: f32| {
            cx.update(|window, cx| {
                window.set_focus_visible(true);
                ring.handle(ElementId::from(("row", row)), cx).focus(window);
                scroll.set_offset(point(px(0.), px(scrolled)));
                window.refresh();
            });
            cx.run_until_parked();
        };
        to(cx, 2, 0.);
        to(cx, 3, -30.);
        let state = ring.0.borrow();
        let left = state.glide.as_ref().unwrap().leaving.last().expect("the one before");
        let line = left.at(start, |line, gone| line.leaving(gone, 0.)).expect("still fading");
        motion::freeze_clock(None);
        assert_eq!(line.item.top(), px(20. + 2. * 20. - 30.));
    }

    #[skaera::test]
    fn dialog_ring_scales_with_its_field_from_the_first_frame(cx: &mut skaera::TestAppContext) {
        struct Editor(Ring, motion::Phase);
        impl skaera::Render for Editor {
            fn render(&mut self, _: &mut Window, cx: &mut skaera::Context<Self>) -> impl IntoElement {
                self.0.begin();
                let id = ElementId::from("name");
                let field = self.0.control(skaera::div().id("name").h(px(36.)).w_full().bg(skaera::rgb(0x123456)), id.clone(), 12., cx);
                let dialog = crate::Dialog::new("rename")
                    .sheet(false)
                    .phase(self.1)
                    .focus_ring(&self.0)
                    .initial_focus(&self.0.handle(id, cx))
                    .child(field);
                skaera::div().size_full().child(self.0.raise()).child(dialog)
                    .child(self.0.overlay(true, false))
            }
        }
        cx.disable_accessibility();
        cx.update(|cx| cx.set_global(Style::for_scheme("Inter".into(), false, crate::style::DEFAULT_ACCENT)));
        let ring = Ring::default();
        let (editor, window) = cx.add_window_view(|_, _| Editor(ring.clone(), motion::Phase::new(0.4, false)));
        window.run_until_parked();
        window.update(|w, cx| assert!(ring.handle("name".into(), cx).is_focused(w)));
        for phase in [motion::Phase::new(0.15, false), motion::Phase::new(0.5, false),
                      motion::Phase::SHOWN, motion::Phase::new(0.8, true)] {
            editor.update(window, |editor, cx| {
                editor.1 = phase;
                cx.notify();
            });
            window.run_until_parked();
            window.update(|w, cx| {
                let accent = cx.global::<Style>().accent;
                let quads = w.rendered_scene().quads();
                let mut rings = quads.iter().filter(|q| q.border_widths.top.0 > 0.
                    && q.border_color.a > 0. && q.border_color.h == accent.h);
                let ring = rings.next().expect("visible focus ring");
                let outline = ring.bounds;
                assert!(rings.next().is_none(), "the root must not duplicate the local ring");
                let colour = skaera::Hsla::from(skaera::rgb(0x123456));
                let (field, fill) = w.rendered_scene().fills()
                    .find(|(_, c)| c.h == colour.h && c.s == colour.s).expect("field");
                assert_eq!(fill.a, ring.border_color.a);
                let gap = REACH * field.size.height.0 / 36.;
                for distance in [field.left().0 - outline.left().0, outline.right().0 - field.right().0,
                                 field.top().0 - outline.top().0, outline.bottom().0 - field.bottom().0] {
                    assert!((distance - gap).abs() < 1.1, "{field:?} {outline:?} {gap}");
                }
            });
        }
    }

    #[skaera::test]
    fn a_deferred_target_stays_outside_the_moving_surface(cx: &mut skaera::TestAppContext) {
        struct Popup(Ring);
        impl skaera::Render for Popup {
            fn render(&mut self, _: &mut Window, _: &mut skaera::Context<Self>) -> impl IntoElement {
                self.0.begin();
                let card = skaera::div().size_full().child(self.0.local_overlay());
                let popup = skaera::div().absolute().left(px(40.)).top(px(60.))
                    .w(px(100.)).h(px(36.)).child(self.0.marker("item".into(), 12., None));
                skaera::div().size_full()
                    .child(self.0.raise())
                    .child(motion::layer(card).scaled(0.5))
                    .child(skaera::deferred(popup))
                    .child(self.0.overlay(true, false))
            }
        }
        cx.disable_accessibility();
        cx.update(|cx| cx.set_global(Style::for_scheme("Inter".into(), false, crate::style::DEFAULT_ACCENT)));
        let (_, window) = cx.add_window_view(|_, _| Popup(Ring::default()));
        window.run_until_parked();
        window.update(|w, _| {
            let ring = w.rendered_scene().quads().iter().find(|q| q.border_widths.top.0 > 0.).unwrap();
            assert_eq!(ring.bounds.size.width.0, (100. + 2. * REACH) * w.scale_factor());
        });
    }

    struct Chosen(Ring);

    impl skaera::Render for Chosen {
        fn render(&mut self, _: &mut Window, cx: &mut skaera::Context<Self>) -> impl IntoElement {
            self.0.begin();
            let style = cx.global::<Style>().clone();
            let group = crate::ToggleGroup::new("arms")
                .toggle(crate::Toggle::new("wide", "Wide"))
                .toggle(crate::Toggle::new("slim", "Slim"))
                .on_activate(|_, _, _| {})
                .build_with(&style, |at, toggle| self.0.toggle(toggle, ("arm", at).into(), cx))
                .debug_selector(|| "track".into());
            let page = skaera::div().size_full().p(px(20.)).flex().items_start().child(group);
            page.child(self.0.overlay(true, false))
        }
    }

    #[skaera::test]
    fn round_a_toggle_it_stays_in_the_track(cx: &mut skaera::TestAppContext) {
        cx.update(|cx| {
            let accent = crate::style::DEFAULT_ACCENT;
            cx.set_global(Style::for_scheme("Inter".into(), false, accent));
        });
        let (view, cx) = cx.add_window_view(|_, _| Chosen(Ring::default()));
        cx.run_until_parked();
        cx.update(|window, _| window.focus_next());
        cx.run_until_parked();
        let ring = view.read_with(cx, |view, _| view.0.clone());
        let track = cx.debug_bounds("track").unwrap();
        let (at, _) = ring.trajectory().expect("a ring");
        assert_eq!((at.origin, at.bottom()), (track.origin, track.bottom()));
        let round = px(ring.corners().unwrap() + REACH);
        let expected = px(12.);
        assert_eq!(round, expected, "as round as the track");
    }
}
