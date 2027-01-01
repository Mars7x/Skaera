//! What a drag looks like, on Skaera's own drag and drop (`on_drag`,
//! `drag_over`, `on_drop`, and `ExternalPaths` from other apps):
//!
//! - [`DragIcon`], what follows the pointer: the item dragged as a card,
//!   up to two more peeking out behind it when there are several, their
//!   count in an accent pill on its corner, a green "+" while a drop would
//!   copy (Ctrl), and a label under it saying what a drop will do ("Move
//!   to Trips"). The originals dim where they were (the app's, with
//!   [`LEFT_BEHIND`]).
//! - [`drop_highlight`], on what a drop would land in (a folder, a sidebar
//!   place, a queue row): an accent ring and tint, fading in as the drag
//!   arrives ([`DropTarget`] times it, and bounces a target as it takes a
//!   drop).
//! - [`DropZone`], over a whole view a drop would land in (an empty
//!   folder): a dashed accent edge round it and what a drop does, in the
//!   middle.
//!
//! Screen readers hear the label of whatever is a drop target only through
//! the app (dragging is the pointer's); the keyboard moves things with
//! cut and paste, or a queue's Move up.

use crate::icons::icon;
use crate::motion;
use crate::style::{Style, text};
use skaera::prelude::*;
use skaera::{
    AnyElement, App, BoxShadow, Div, FontWeight, Pixels, SharedString, Window, canvas, div, point,
    px,
};
use std::time::{Duration, Instant};

/// How strongly the originals of a drag show where they were.
pub const LEFT_BEHIND: f32 = 0.45;
/// How much of a card behind the first shows through the window's colour
/// dimming it.
pub const BEHIND_SHOWN: f32 = 0.6;
/// How far each card behind the first peeks out, up and to the right.
pub const STACK_STEP: f32 = 6.;
/// How long a target's ring takes to come or go.
pub const RING_SECONDS: f32 = motion::QUICK;
/// How long a target takes to bounce as it takes a drop.
pub const GULP_SECONDS: f32 = 0.34;
/// How much bigger a target grows at the top of its bounce.
pub const GULP_GROWTH: f32 = 0.07;
/// How long dropped items take to fly into their target.
pub const FLY_SECONDS: f32 = 0.26;
/// How long the other chosen items take to fly into the stack as a drag
/// of several begins.
pub const GATHER_SECONDS: f32 = 0.22;
/// How long a drag must rest on a folder before it opens under it.
pub const SPRING_DELAY: Duration = Duration::from_millis(1200);

/// The tint and ring on what a drop would land in, filling its (relative)
/// parent, rounded `radius`.
pub fn drop_highlight(radius: f32, style: &Style) -> Div {
    drop_highlight_at(1., radius, style)
}

/// [`drop_highlight`] at `strength` (0 to 1), as it fades in or out.
pub fn drop_highlight_at(strength: f32, radius: f32, style: &Style) -> Div {
    let strength = strength.clamp(0., 1.);
    div()
        .absolute()
        .inset_0()
        .rounded(px(radius))
        .bg(style.accent.opacity(0.18 * strength))
        .border(px(1.5))
        .border_color(style.accent.opacity(strength))
}

/// [`drop_highlight`] while a `T` is dragged over its (relative) parent,
/// fading in and out, for a target that takes it with `on_drop`.
pub fn drop_glow<T: 'static>(
    id: impl Into<SharedString>,
    radius: f32,
    style: &Style,
) -> impl IntoElement {
    let (id, accent) = (id.into(), style.accent);
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, skaera::HitboxBehavior::Normal),
        move |bounds, hitbox, window, cx| {
            let over = cx.is_dragging::<T>() && hitbox.is_hovered(window);
            let animate = motion::animate(cx);
            let (t, moving) = window.with_global_id(id.into(), |id, window| {
                window.with_element_state(id, |track: Option<motion::Track>, _| {
                    let mut track = track.unwrap_or_else(|| {
                        motion::Track::new(motion::HOVER_IN, motion::HOVER_OUT, 0.)
                    });
                    track.set(over, animate);
                    (track.sample(), track)
                })
            });
            if moving {
                motion::next_frame(window);
            }
            window.on_mouse_event(move |_: &skaera::MouseMoveEvent, phase, window, cx| {
                let now = cx.is_dragging::<T>() && hitbox.is_hovered(window);
                if phase.bubble() && now != over {
                    // It lights up: let go here, it'd be taken.
                    if now {
                        window.haptic(skaera::Haptic::Tick);
                    }
                    window.refresh();
                }
            });
            if t > 0. {
                let strength = motion::ease_out(t);
                window.paint_quad(skaera::quad(
                    bounds,
                    px(radius),
                    accent.opacity(0.18 * strength),
                    px(1.5),
                    accent.opacity(strength),
                    skaera::BorderStyle::default(),
                ));
            }
        },
    )
    .absolute()
    .inset_0()
}

/// The pill naming how many items go with a drag: "3", past 999 "999+".
pub fn count_text(count: usize) -> SharedString {
    if count > 999 {
        "999+".into()
    } else {
        count.to_string().into()
    }
}

/// A pop in from nothing, a little past full and back, `t` 0 to 1.
pub fn pop(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    let overshoot = 1.7;
    1. + (overshoot + 1.) * (t - 1.).powi(3) + overshoot * (t - 1.).powi(2)
}

/// One rounded rectangle of a card that doesn't fill its box, in points
/// within the card: a folder is two, its tab and its body.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CardPart {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub radius: f32,
}

/// A card in a [`DragIcon`]'s stack: what's drawn, and its shape when it
/// doesn't fill its box.
pub struct DragCard {
    element: AnyElement,
    shape: Option<Vec<CardPart>>,
}

impl DragCard {
    pub fn new(element: impl IntoElement) -> Self {
        DragCard {
            element: element.into_any_element(),
            shape: None,
        }
    }

    /// Its shape, where it doesn't fill its box (a folder, its tab rising
    /// above its body): its shadow is cast from these parts. Cast from the
    /// box, a shadow ringed the empty corner beside the tab, and it read as
    /// a pane of glass. A shaped card behind the first comes dimmed as it's
    /// to be shown ([`BEHIND_SHOWN`] of itself, solid): the veil that dims
    /// the others is a box too.
    pub fn shape(mut self, parts: impl IntoIterator<Item = CardPart>) -> Self {
        self.shape = Some(parts.into_iter().collect());
        self
    }
}

/// What follows the pointer while items are dragged:
/// `DragIcon::new(card).count(3).label("Move to Trips")`.
#[derive(IntoElement)]
pub struct DragIcon {
    card: DragCard,
    behind: Vec<DragCard>,
    size: (f32, f32),
    radius: f32,
    count: usize,
    pop: f32,
    copying: bool,
    label: Option<SharedString>,
    palette: Option<Style>,
}

impl DragIcon {
    /// The item dragged, drawn as `card` (its picture, or a slim copy of a
    /// row), `size` points (width, height).
    pub fn new(card: impl IntoElement, size: (f32, f32)) -> Self {
        DragIcon {
            card: DragCard::new(card),
            behind: Vec::new(),
            size,
            radius: 12.,
            count: 1,
            pop: 1.,
            copying: false,
            label: None,
            palette: None,
        }
    }

    /// Up to two more items' cards, peeking out behind it (more are left
    /// out: the count says how many go).
    pub fn behind(self, cards: impl IntoIterator<Item = impl IntoElement>) -> Self {
        self.behind_cards(cards.into_iter().map(DragCard::new))
    }

    /// [`DragIcon::behind`], with cards that may be shaped.
    pub fn behind_cards(mut self, cards: impl IntoIterator<Item = DragCard>) -> Self {
        self.behind = cards.into_iter().take(2).collect();
        self
    }

    /// The dragged card's shape, where it doesn't fill its box
    /// ([`DragCard::shape`]).
    pub fn shape(mut self, parts: impl IntoIterator<Item = CardPart>) -> Self {
        self.card = self.card.shape(parts);
        self
    }

    /// The cards' corners.
    pub fn radius(mut self, radius: f32) -> Self {
        self.radius = radius;
        self
    }

    /// How many items go: shown in a pill on its corner when more than one.
    pub fn count(mut self, count: usize) -> Self {
        self.count = count;
        self
    }

    /// How far the count has popped in, 0 to a little past 1 ([`pop`]):
    /// for an app timing the drag's start. Shown whole unless said.
    pub fn popping(mut self, pop: f32) -> Self {
        self.pop = pop;
        self
    }

    /// Whether a drop would copy (Ctrl held): a green "+" on its corner.
    pub fn copying(mut self, copying: bool) -> Self {
        self.copying = copying;
        self
    }

    /// What a drop will do, in a pill under it: "Move to Trips".
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Draws it in this palette rather than the window's.
    pub fn palette(mut self, style: &Style) -> Self {
        self.palette = Some(style.clone());
        self
    }

    /// The icon drawn in `style`.
    pub fn build(self, style: &Style) -> Div {
        let DragIcon {
            card,
            behind,
            size: (width, height),
            radius,
            count,
            pop,
            copying,
            label,
            palette,
        } = self;
        let style = palette.as_ref().unwrap_or(style);
        let shadow = vec![BoxShadow {
            color: skaera::black().opacity(if style.light { 0.18 } else { 0.45 }),
            offset: point(px(0.), px(6.)),
            blur_radius: px(16.),
            spread_radius: px(0.),
        }];
        let card_box = |card: DragCard, step: usize, dim: bool| {
            let d = STACK_STEP * step as f32;
            let DragCard { element, shape } = card;
            let shaped = shape.is_some();
            let content = div()
                .absolute()
                .inset_0()
                .rounded(px(radius))
                .overflow_hidden()
                .when(!shaped, |content| content.shadow(shadow.clone()))
                .child(element)
                // Dimmed under a veil of the window's colour, staying
                // solid: with opacity each of its layers showed through
                // the next. A shaped card comes dimmed.
                .when(dim && !shaped, |content| {
                    content.child(
                        div()
                            .absolute()
                            .inset_0()
                            .bg(style.main.opacity(1. - BEHIND_SHOWN)),
                    )
                });
            // A shaped card's shadow, from each of its parts, under it:
            // where one part's falls on another, that part covers it.
            let parts = shape.unwrap_or_default().into_iter().map(|part| {
                div()
                    .absolute()
                    .left(px(part.x))
                    .top(px(part.y))
                    .w(px(part.width))
                    .h(px(part.height))
                    .rounded(px(part.radius))
                    .shadow(shadow.clone())
            });
            div()
                .absolute()
                .left(px(d))
                .top(px(-d))
                .w(px(width))
                .h(px(height))
                .children(parts)
                .child(content)
        };
        let mut stack = div()
            .debug_selector(|| "drag-icon".into())
            .relative()
            .w(px(width))
            .h(px(height));
        for (k, card) in behind.into_iter().enumerate().rev() {
            stack = stack.child(card_box(card, k + 1, true));
        }
        stack = stack.child(card_box(card, 0, false));
        if count > 1 && pop > 0.01 {
            let edge = 22. * pop;
            stack = stack.child(
                div()
                    .debug_selector(|| "drag-count".into())
                    .absolute()
                    .top(px(-8. - STACK_STEP))
                    .left(px(width - 14.))
                    .h(px(edge))
                    .min_w(px(edge))
                    .px(px(6. * pop))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(style.accent)
                    .text_color(style.on_accent)
                    .text_size(text::CAPTION.px() * pop)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(count_text(count)),
            );
        }
        if copying {
            stack = stack.child(
                div()
                    .debug_selector(|| "drag-copy".into())
                    .absolute()
                    .top(px(-8.))
                    .left(px(-8.))
                    .size(px(22.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(style.success)
                    .border_2()
                    .border_color(style.main)
                    .child(icon("list-add", 12.).text_color(crate::style::ink_on(style.success))),
            );
        }
        if let Some(label) = label {
            stack = stack.child(
                div()
                    .absolute()
                    .top(px(height + 10.))
                    .left(px(width / 2. - 4.))
                    .child(
                        div()
                            .debug_selector(|| "drag-label".into())
                            .h(px(26.))
                            .px(px(10.))
                            .flex()
                            .items_center()
                            .rounded_full()
                            .bg(style.main.opacity(0.92))
                            .shadow(shadow)
                            .text_color(style.text)
                            .text_size(text::CAPTION.px())
                            .font_weight(FontWeight::SEMIBOLD)
                            .whitespace_nowrap()
                            .child(label),
                    ),
            );
        }
        stack
    }
}

impl RenderOnce for DragIcon {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        self.build(&style)
    }
}

/// Over a whole view a drop would land in: a dashed accent edge inset 8
/// points round it, and what a drop does in the middle ("Drop to copy into
/// Empty folder"), with an icon.
#[derive(IntoElement)]
pub struct DropZone {
    label: SharedString,
    icon: SharedString,
    palette: Option<Style>,
}

impl DropZone {
    /// The zone saying `label`.
    pub fn new(label: impl Into<SharedString>) -> Self {
        DropZone {
            label: label.into(),
            icon: "list-add".into(),
            palette: None,
        }
    }

    /// The icon before its words (a "+" unless said).
    pub fn icon(mut self, name: impl Into<SharedString>) -> Self {
        self.icon = name.into();
        self
    }

    /// Draws it in this palette rather than the window's.
    pub fn palette(mut self, style: &Style) -> Self {
        self.palette = Some(style.clone());
        self
    }

    /// The zone drawn in `style`, filling its (relative) parent.
    pub fn build(self, style: &Style) -> Div {
        let style = self.palette.as_ref().unwrap_or(style);
        let ink = style.accent;
        div()
            .debug_selector(|| "drop-zone".into())
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .gap(px(10.))
            .child(
                div()
                    .absolute()
                    .inset(px(8.))
                    .rounded(px(crate::style::radius::ROW))
                    .border_2()
                    .border_dashed()
                    .border_color(ink),
            )
            .child(icon(self.icon, 20.).text_color(ink))
            .child(
                div()
                    .text_size(text::BODY.px())
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(ink)
                    .child(self.label),
            )
    }
}

impl RenderOnce for DropZone {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        self.build(&style)
    }
}

/// How far an ease that began at `start` and lasts `seconds` has got, by
/// motion's clock; nothing yet before a start still to come.
fn since(start: Instant, seconds: f32) -> f32 {
    let now = motion::now();
    if now < start {
        return 0.;
    }
    (now - start).as_secs_f32() / seconds
}

/// The target a drag is over, the one it left, and the one that took a
/// drop, keyed as the app keys its items (file names, places): how
/// strongly each is ringed, and the bounce of the one that took a drop.
#[derive(Clone, Debug)]
pub struct DropTarget<K> {
    over: Option<(K, Instant)>,
    left: Option<(K, Instant, f32)>,
    took: Option<(K, Instant)>,
}

impl<K> Default for DropTarget<K> {
    fn default() -> Self {
        DropTarget {
            over: None,
            left: None,
            took: None,
        }
    }
}

impl<K: Clone + PartialEq> DropTarget<K> {
    /// A drag is over `key`, or over nothing that takes it.
    pub fn hover(&mut self, key: Option<&K>) {
        if self.over.as_ref().map(|(k, _)| k) == key {
            return;
        }
        if let Some((old, _)) = self.over.clone() {
            // It fades from however strong it had got.
            let shown = self.ring(&old);
            self.left = Some((old, motion::now(), shown));
        }
        self.over = key.map(|k| (k.clone(), motion::now()));
    }

    /// What the drag is over.
    pub fn over(&self) -> Option<&K> {
        self.over.as_ref().map(|(k, _)| k)
    }

    /// `key` took a drop: ringed while the items fly in, then it bounces
    /// and the ring fades.
    pub fn took(&mut self, key: &K) {
        self.over = None;
        self.left = None;
        let start = motion::now() + Duration::from_secs_f32(FLY_SECONDS);
        self.took = Some((key.clone(), start));
    }

    /// How strongly `key` is ringed, 0 to 1 (with animations off, 0 or 1).
    pub fn ring(&self, key: &K) -> f32 {
        match (&self.over, &self.took, &self.left) {
            (Some((k, start)), ..) if k == key => motion::ease_out(since(*start, RING_SECONDS)),
            (_, Some((k, start)), _) if k == key => {
                1. - motion::ease_out(since(*start, GULP_SECONDS))
            }
            (_, _, Some((k, start, from))) if k == key => {
                from * (1. - motion::ease_out(since(*start, RING_SECONDS)))
            }
            _ => 0.,
        }
    }

    /// How much bigger `key` is drawn, bouncing as it takes a drop.
    pub fn gulp(&self, key: &K) -> f32 {
        match &self.took {
            Some((k, start)) if k == key => {
                let t = since(*start, GULP_SECONDS);
                if t <= 0. || t >= 1. {
                    1.
                } else {
                    1. + GULP_GROWTH * (std::f32::consts::PI * t).sin()
                }
            }
            _ => 1.,
        }
    }

    /// Whether anything is moving, so the window keeps drawing.
    pub fn moving(&self) -> bool {
        let over = self
            .over
            .as_ref()
            .is_some_and(|(_, s)| since(*s, RING_SECONDS) < 1.);
        let left = self
            .left
            .as_ref()
            .is_some_and(|(_, s, _)| since(*s, RING_SECONDS) < 1.);
        let took = self
            .took
            .as_ref()
            .is_some_and(|(_, s)| since(*s, GULP_SECONDS) < 1.);
        over || left || took
    }
}

/// Where a dropped stack is drawn `t` of the way (0 to 1) from `from`
/// (where it was let go) into its target `to`, shrinking as it goes, and
/// how much of it shows.
pub fn landing(
    from: skaera::Bounds<Pixels>,
    to: skaera::Bounds<Pixels>,
    t: f32,
) -> (skaera::Bounds<Pixels>, f32) {
    let t = t.clamp(0., 1.);
    let travel = t * t;
    let scale = 1. - 0.82 * travel;
    let shown = 1. - ((t - 0.55) / 0.45).clamp(0., 1.);
    let into = point(to.center().x, to.top() + to.size.height * 0.3);
    let centre = from.center() + (into - from.center()) * travel;
    let sized = skaera::size(from.size.width * scale, from.size.height * scale);
    (
        skaera::Bounds::new(
            point(centre.x - sized.width / 2., centre.y - sized.height / 2.),
            sized,
        ),
        shown,
    )
}

/// One of the other chosen items flying from where it was, `from`, to its
/// place `to` in the stack, `elapsed` seconds in.
pub fn gather(
    from: skaera::Bounds<Pixels>,
    to: skaera::Bounds<Pixels>,
    elapsed: f32,
) -> skaera::Bounds<Pixels> {
    let p = motion::ease_out(elapsed / GATHER_SECONDS);
    let mix = |a: Pixels, b: Pixels| a + (b - a) * p;
    skaera::Bounds::new(
        point(mix(from.left(), to.left()), mix(from.top(), to.top())),
        skaera::size(
            mix(from.size.width, to.size.width),
            mix(from.size.height, to.size.height),
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use skaera::{Bounds, size};

    #[test]
    fn dropped_items_shrink_into_their_target_and_go() {
        let from = Bounds::new(point(px(400.), px(300.)), size(px(96.), px(78.)));
        let to = Bounds::new(point(px(100.), px(100.)), size(px(144.), px(117.)));
        assert_eq!(landing(from, to, 0.), (from, 1.));
        let (mid, shown) = landing(from, to, 0.5);
        assert!(mid.size.width < from.size.width && shown == 1.);
        let (end, shown) = landing(from, to, 1.);
        assert_eq!(shown, 0.);
        assert!((end.center().x - to.center().x).abs() < px(0.5));
        assert!(end.center().y < to.center().y);
    }

    #[test]
    fn the_count_pops_past_full_and_settles() {
        assert_eq!(pop(0.), 0.);
        let peak = (0..60).map(|i| pop(i as f32 / 60.)).fold(0f32, f32::max);
        assert!(peak > 1.05 && peak < 1.2, "{peak}");
        assert!((pop(1.) - 1.).abs() < 1e-4);
        assert_eq!(count_text(3), "3");
        assert_eq!(count_text(1200), "999+");
    }

    #[test]
    fn a_target_rings_to_a_drag_and_bounces_as_it_takes_the_drop() {
        let start = Instant::now();
        let at = |s: f32| motion::freeze_clock(Some(start + Duration::from_secs_f32(s)));
        let mut target = DropTarget::default();
        at(0.);
        target.hover(Some(&"Trips"));
        assert_eq!(target.ring(&"Trips"), 0.);
        at(RING_SECONDS);
        assert_eq!(target.ring(&"Trips"), 1.);
        target.hover(Some(&"Music"));
        at(RING_SECONDS * 1.5);
        assert!(target.ring(&"Trips") > 0. && target.ring(&"Trips") < 1.);
        assert!(target.ring(&"Music") > 0.);
        at(1.);
        target.took(&"Music");
        assert_eq!(target.ring(&"Music"), 1.);
        at(1. + FLY_SECONDS + GULP_SECONDS / 2.);
        assert!(target.gulp(&"Music") > 1.06);
        assert!(target.moving());
        at(1. + FLY_SECONDS + GULP_SECONDS);
        assert_eq!(target.gulp(&"Music"), 1.);
        assert!(!target.moving());
        motion::freeze_clock(None);
    }
}
