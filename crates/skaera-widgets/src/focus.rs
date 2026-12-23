//! One paint-only keyboard focus ring for a window: a 2-point line in the
//! accent, just outside its item and following its item's own corners
//! (option C, chosen from mockups), while the item shows its hover state
//! ([`Window::focus_visible`]: a row or tab fills, a cover lifts), so it
//! reads from across a room, as a console's does.
//!
//! The window keeps one [`Ring`]. Each frame it's told where the focused
//! control is ([`Ring::control`], or [`Ring::marker`] for items such as a
//! virtual list's, which share one focus handle), and draws itself last,
//! over everything ([`Ring::overlay`]). A ring never slides between items:
//! the new one fades in at its item, tightening from just outside, while
//! the old one fades out where it was, loosening outward.

use crate::motion;
use crate::style::Style;
use skaera::prelude::*;
use skaera::{
    App, BorderStyle, Bounds, ContentMask, Div, ElementId, FocusHandle, Pixels, Stateful, Window,
    canvas, point, px, quad, transparent_black,
};
use std::{cell::RefCell, collections::HashMap, rc::Rc, time::Duration, time::Instant};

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

/// The ring fades with the selection highlight's timing.
const GLIDE: Duration = Duration::from_millis((motion::QUICK * 1000.) as u64);
/// How far outside its item the ring lies, its corners concentric with the
/// item's.
const OFFSET: f32 = 3.;
/// How far out a ring starts as it appears, and ends as it leaves.
const SPREAD: f32 = 4.;

#[derive(Clone, Copy)]
struct Shape {
    bounds: Bounds<Pixels>,
    clip: Bounds<Pixels>,
    radius: Pixels,
    alpha: f32,
    /// How many dialogs lay over its item when it was laid out.
    layer: u32,
}

impl Shape {
    /// This shape loosened outward by `spread` and faded to `alpha`.
    fn spread(self, spread: f32, alpha: f32) -> Self {
        Self {
            bounds: self.bounds.dilate(px(spread)),
            radius: self.radius + px(spread),
            alpha,
            ..self
        }
    }
}

/// A ring coming in at its item, and the one before it leaving.
struct Glide {
    id: ElementId,
    to: Shape,
    start: Instant,
    /// The previous ring as it was when focus left it.
    leaving: Option<Shape>,
}

impl Glide {
    fn progress(&self, now: Instant) -> f32 {
        now.saturating_duration_since(self.start).as_secs_f32() / GLIDE.as_secs_f32()
    }

    fn sample(&self, now: Instant) -> Shape {
        let t = self.progress(now);
        if t >= 1. {
            return self.to;
        }
        let k = motion::ease_out(t);
        self.to.spread(SPREAD * (1. - k), k)
    }

    fn sample_leaving(&self, now: Instant) -> Option<Shape> {
        let t = self.progress(now);
        let from = self.leaving.filter(|_| t < 1.)?;
        let k = motion::ease_out(t);
        Some(from.spread(SPREAD * k, from.alpha * (1. - k)))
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
    /// A ring fading away because the keyboard went idle.
    fading: Option<(Shape, Instant)>,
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
                let radius = px(radius)
                    .min(bounds.size.height / 2.)
                    .min(bounds.size.width / 2.);
                let shape = Shape {
                    bounds: bounds.dilate(px(OFFSET)),
                    // Clipped like its item, plus room for the ring outside it.
                    clip: w.content_mask().bounds.dilate(px(OFFSET + 2.)),
                    radius: radius + px(OFFSET),
                    alpha: 1.,
                    layer: ring.0.borrow().layer,
                };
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
    /// shown while `keyboard` says the keyboard is in use, gliding when
    /// `animations` are on. Its colour is the [`Style`]'s accent.
    pub fn overlay(&self, keyboard: bool, animations: bool) -> impl IntoElement + use<> {
        let ring = self.clone();
        let drawn = canvas(
            |_, _, _| {},
            move |_, _, w, cx| {
                let colour = cx.global::<Style>().accent;
                let paint = |w: &mut Window, shape: Shape| {
                    // One 2 px line with its edges on whole device pixels, so
                    // the anti-aliased corners stay clean at any scale.
                    let scale = w.scale_factor();
                    let snap = |v: Pixels| px((f32::from(v) * scale).round() / scale);
                    let b = shape.bounds;
                    let bounds = Bounds::from_corners(
                        point(snap(b.left()), snap(b.top())),
                        point(snap(b.right()), snap(b.bottom())),
                    );
                    // Never on the shadow round a floating window.
                    let inset = w.client_inset().unwrap_or_default();
                    let window = Bounds::new(point(px(0.), px(0.)), w.viewport_size());
                    let clip = shape.clip.intersect(&window.dilate(-inset));
                    w.with_content_mask(Some(ContentMask::new(clip)), |w| {
                        w.paint_quad(quad(
                            bounds,
                            shape.radius,
                            transparent_black(),
                            px(2.),
                            colour.opacity(shape.alpha),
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
                        let radius = radius
                            .min(stop.bounds.size.height / 2.)
                            .min(stop.bounds.size.width / 2.);
                        (
                            ElementId::FocusHandle(stop.focus),
                            Shape {
                                bounds: stop.bounds.dilate(px(OFFSET)),
                                clip: stop.clip.dilate(px(OFFSET + 2.)),
                                radius: radius + px(OFFSET),
                                alpha: 1.,
                                layer: top,
                            },
                        )
                    });
                let Some((id, to)) = s
                    .target
                    .clone()
                    .or(unmarked)
                    .filter(|(_, shape)| keyboard && shape.layer == top)
                else {
                    // Hiding loosens and fades the ring, as a focus change does.
                    let glide = s.glide.take();
                    if animations && let Some(g) = glide {
                        s.fading = Some((g.sample(now), now));
                    }
                    if let Some((from, start)) = s.fading {
                        let t = now.saturating_duration_since(start).as_secs_f32()
                            / GLIDE.as_secs_f32();
                        if t < 1. {
                            let k = motion::ease_out(t);
                            paint(w, from.spread(SPREAD * k, from.alpha * (1. - k)));
                            motion::next_frame(w);
                        } else {
                            s.fading = None;
                        }
                    }
                    return;
                };
                s.fading = None;
                let (shape, leaving) = if animations {
                    match &mut s.glide {
                        Some(g) if g.id == id => g.to = to,
                        other => {
                            // The old ring leaves from wherever it had got to.
                            let leaving = other.as_ref().map(|g| g.sample(now));
                            *other = Some(Glide {
                                id,
                                to,
                                start: now,
                                leaving,
                            });
                        }
                    }
                    let glide = s.glide.as_ref().expect("a glide was just set");
                    if now.duration_since(glide.start) < GLIDE {
                        motion::next_frame(w);
                    }
                    (glide.sample(now), glide.sample_leaving(now))
                } else {
                    s.glide = Some(Glide {
                        id,
                        to,
                        start: now - GLIDE,
                        leaving: None,
                    });
                    (to, None)
                };
                if let Some(leaving) = leaving {
                    paint(w, leaving);
                }
                paint(w, shape);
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
        state.target.as_ref().map(|(_, shape)| f32::from(shape.radius) - OFFSET)
    }

    /// Where the current ring appears from and settles, and where the
    /// previous ring was when it began to leave.
    #[cfg(any(test, feature = "test-support"))]
    pub fn trajectory(&self) -> Option<(Bounds<Pixels>, Bounds<Pixels>)> {
        self.0.borrow().glide.as_ref().map(|g| {
            let from = g.to.spread(SPREAD, 0.).bounds;
            (
                if g.start + GLIDE <= motion::now() {
                    g.to.bounds
                } else {
                    from
                },
                g.to.bounds,
            )
        })
    }

    /// Where the ring that's leaving was when it began to.
    #[cfg(any(test, feature = "test-support"))]
    pub fn leaving(&self) -> Option<Bounds<Pixels>> {
        self.0
            .borrow()
            .glide
            .as_ref()
            .and_then(|g| g.leaving)
            .map(|l| l.bounds)
    }
}
