//! A windowed filmstrip. The host supplies only visible thumbnails and commits
//! a selection once a gesture settles. Scrubbing never opens intermediate media files.
use crate::{
    motion::{self, Glide},
    style::Style,
};
use skaera::{AnyElement, App, ClickEvent, MouseButton, Window, canvas, div, prelude::*, px};
use std::{cell::RefCell, rc::Rc, time::Instant};

pub struct Tile {
    pub label: String,
    pub thumbnail: AnyElement,
    pub duration: Option<String>,
}

#[derive(Clone, Copy)]
struct Drag {
    scroll: f32,
    start: f32,
    x: f32,
    from: f32,
    down: Instant,

    moved: bool,
    direct: bool,
}

struct State {
    count: usize,
    selected: usize,
    bounds: skaera::Bounds<skaera::Pixels>,
    active: bool,
    origin: f32,
    width: f32,
    pitch: f32,
    extra: f32,
    edge_inset: Option<f32>,
    scroll: Option<Glide>,
    position: Glide,
    tail: Glide,
    drag: Option<Drag>,
    momentum: skaera::ScrollMomentum,
    coast: Option<f32>,
    // Touchpads start with a pixel delta. Wheel notches have no lift.
    pad: Option<(f32, Instant)>,
    wheel: Option<(f32, Instant)>,
    tick: Instant,
}

impl State {
    fn new(count: usize, selected: usize, width: f32, pitch: f32) -> Self {
        Self {
            count,
            selected,
            width,
            pitch,
            bounds: Default::default(),
            active: false,
            origin: 0.,
            extra: 0.,
            edge_inset: None,
            scroll: None,
            position: Glide::new(selected as f32),
            tail: Glide::page(selected as f32),
            drag: None,
            momentum: Default::default(),
            coast: None,
            pad: None,
            wheel: None,
            tick: motion::now(),
        }
    }
    fn limit(&self, p: f32) -> f32 {
        p.clamp(0., self.count.saturating_sub(1) as f32)
    }
    fn offset(&self, p: f32) -> f32 {
        let centered = (p + 0.5) * self.pitch - self.width / 2.;
        let Some(inset) = self.edge_inset else {
            return centered;
        };
        // A short desktop strip stays still. Longer strips start scrolling
        // once the selected thumbnail reaches the middle of the viewport.
        let overflow = self.count as f32 * self.pitch - self.width;
        if overflow + 2. * inset <= 0. {
            overflow / 2.
        } else {
            centered.clamp(-inset, overflow + inset)
        }
    }
    fn begin(&mut self, x: f32, now: Instant) {
        let from = self
            .coast
            .take()
            .unwrap_or_else(|| self.position.sample(now).0);
        self.momentum.begin(now);
        self.pad = None;
        self.wheel = None;
        self.drag = Some(Drag {
            scroll: self
                .scroll
                .as_mut()
                .map(|g| g.sample(now).0)
                .unwrap_or_else(|| self.offset(from)),
            start: x,
            x,
            from,
            down: now,
            moved: false,
            direct: false,
        });
        self.tick = now;
    }
    fn moved(&mut self, x: f32, now: Instant) {
        let Some(mut d) = self.drag else { return };
        let dx = x - d.start;
        let elapsed = now.saturating_duration_since(d.down).as_secs_f32();
        if !d.moved {
            if dx.abs() < 4. && (elapsed < 0.205 || self.pad.is_some()) {
                return;
            }
            d.direct = elapsed >= 0.205 && dx.abs() < 4.;
            d.moved = true;
        }
        if x != d.x {
            self.momentum.input(d.x - x, now);
        }
        d.x = x;
        self.drag = Some(d);
    }
    fn follow(&mut self, now: Instant) -> f32 {
        let Some(d) = self.drag else {
            return self.position.sample(now).0;
        };
        if !d.moved {
            return d.from;
        }
        if !d.direct {
            return self.limit(d.from - (d.x - d.start) / self.pitch);
        }

        let edge = 24_f32.min(self.width / 4.);
        let speed =
            ((d.x - self.width + edge) / edge).clamp(0., 1.) - ((edge - d.x) / edge).clamp(0., 1.);
        let dt = now
            .saturating_duration_since(self.tick)
            .as_secs_f32()
            .min(0.05);
        self.tick = now;
        let max = self.offset(self.count as f32 - 1.);
        let mut scroll = d.scroll;
        if self.count > 1 {
            scroll = (scroll + speed * dt * 8. * self.pitch).clamp(self.offset(0.), max);
            self.drag.as_mut().unwrap().scroll = scroll;
        }
        self.limit((d.x + scroll) / self.pitch - 0.5)
    }
    fn end(&mut self, now: Instant, animate: bool) -> Option<usize> {
        let d = self.drag?;
        let p = self.follow(now);
        self.drag = None;
        let aimed = if !d.moved {
            // The selected tile is wider. Its neighbours each move out by half
            // the extra width, including when the first or last is centred.
            let center = (d.from + 0.5) * self.pitch - d.scroll;
            let dx = d.x - center;
            let extra = self.extra / 2.;
            self.limit(d.from + dx.signum() * (dx.abs() - extra).max(0.) / self.pitch)
        } else if animate && !d.direct && self.momentum.release(now) {
            self.coast = Some(p);
            return None;
        } else {
            p
        };
        Some(self.limit(aimed).round() as usize)
    }
    fn advance(&mut self, now: Instant, animate: bool) -> Option<usize> {
        let p = self.coast?;
        if animate && let Some(delta) = self.momentum.step(now) {
            let next = p + delta / self.pitch;
            let limited = self.limit(next);
            self.coast = Some(limited);
            if next == limited {
                return None;
            }
        }
        self.coast.take().map(|p| p.round() as usize)
    }
    fn precise(&mut self, delta: f32, now: Instant) {
        let x = match self.pad {
            Some((x, _)) => x,
            None => {
                let center = self.width / 2.;
                self.begin(center, now);
                center
            }
        } + delta;
        self.pad = Some((x, now));
        self.moved(x, now);
    }
    fn lift_pad(&mut self, now: Instant, animate: bool) -> Option<usize> {
        self.pad.take()?;
        if self.drag.is_some_and(|d| d.moved) {
            self.end(now, animate)
        } else {
            self.cancel();
            None
        }
    }
    fn cancel(&mut self) {
        self.drag = None;
        self.coast = None;
        self.pad = None;
        self.wheel = None;
    }
}

/// Keep one per viewer. Reset it when replacing or reordering the collection.
#[derive(Default, Clone)]
pub struct Filmstrip(Rc<RefCell<Option<State>>>);
impl Filmstrip {
    pub fn reset(&self) {
        self.0.replace(None);
    }
    pub fn cancel(&self) {
        if let Some(s) = self.0.borrow_mut().as_mut() {
            s.cancel();
        }
    }
    pub fn busy(&self) -> bool {
        self.0
            .borrow()
            .as_ref()
            .is_some_and(|s| s.drag.is_some() || s.coast.is_some())
    }
    /// A temporary still to draw during a drag, without committing file
    /// actions or starting a movie as the finger passes over it.
    pub fn preview(&self) -> Option<usize> {
        let mut state = self.0.borrow_mut();
        let s = state.as_mut()?;
        if let Some(p) = s.coast {
            return Some(p.round() as usize);
        }
        s.drag.filter(|d| d.moved)?;
        Some(s.follow(motion::now()).round() as usize)
    }
    pub fn height(phone: bool) -> f32 {
        if phone { 76. } else { 68. }
    }
    pub fn contains(&self, p: skaera::Point<skaera::Pixels>) -> bool {
        self.0
            .borrow()
            .as_ref()
            .is_some_and(|s| s.bounds.contains(&p))
    }
    #[allow(clippy::too_many_arguments)]
    pub fn build(
        &self,
        selected: usize,
        count: usize,
        phone: bool,
        style: &Style,
        ring: &crate::focus::Ring,
        mut tile: impl FnMut(usize) -> Tile,
        select: impl Fn(usize, &mut Window, &mut App) + 'static,
        w: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        if count < 2 || selected >= count {
            self.reset();
            return div().into_any_element();
        }
        let select = Rc::new(select);
        let animate = motion::animate(cx);
        let now = motion::now();
        let mut state = self.0.borrow_mut();
        let width = state
            .as_ref()
            .map_or(f32::from(w.viewport_size().width), |s| s.width)
            .max(1.);
        let pitch = if phone {
            (width / 8.).clamp(46., 54.)
        } else {
            76.
        };
        let extra = if phone { 18. } else { 8. };
        let edge_inset = (!phone).then_some(extra / 2. + crate::style::space::S);
        let max_width = match edge_inset {
            None => 770.,
            Some(inset) => count.min(7) as f32 * pitch + 2. * inset,
        };
        // Match the first frame to the rail before its layout callback runs.
        let width = width.min(max_width);
        let s = state.get_or_insert_with(|| State::new(count, selected, width, pitch));
        if s.count != count || s.pitch != pitch {
            *s = State::new(count, selected, width, pitch);
        }
        s.extra = extra;
        s.edge_inset = edge_inset;
        if s.active && !w.is_window_active() {
            s.cancel();
        }
        s.active = w.is_window_active();
        if selected != s.selected {
            s.coast = None;
            s.pad = None;
            s.drag = None;
            s.selected = selected;
        }
        // If the pointer left the window, its lift can go elsewhere. Land
        // where the input stopped, without inventing a late fling.
        let landed = if s.pad.is_some_and(|(_, last)| {
            now.saturating_duration_since(last) > std::time::Duration::from_millis(200)
        }) {
            s.lift_pad(now, false)
        } else {
            s.advance(now, animate)
        };
        if let Some(i) = landed.filter(|&i| i != selected) {
            let commit = select.clone();
            w.defer(cx, move |w, cx| commit(i, w, cx));
        }
        let target_index = landed.unwrap_or(selected);
        if let Some(p) = s.coast {
            s.position.head_for(p, false);
            w.request_animation_frame();
        } else if let Some(d) = s.drag {
            s.moved(d.x, now);
            let p = s.follow(now);
            s.position.head_for(p, false);
            w.request_animation_frame();
        } else {
            s.position.head_for(target_index as f32, animate);
        }
        let (pos, moving) = s.position.sample(now);
        let p = s.limit(pos);
        s.tail.head_for(p, animate);
        let (tail, stretching) = s.tail.sample(now);
        if moving || stretching {
            w.request_animation_frame();
        }
        // A direct drag leaves the frame under the pointer. On release the
        // contents and frame settle together from their actual positions.
        let target = s.drag.map_or_else(
            || s.offset(s.coast.unwrap_or(target_index as f32)),
            |d| {
                if d.direct || !d.moved {
                    d.scroll
                } else {
                    s.offset(p)
                }
            },
        );
        let scroll = s.scroll.get_or_insert_with(|| Glide::new(target));
        scroll.head_for(target, animate && s.drag.is_none() && s.coast.is_none());
        let (off, travelling) = scroll.sample(now);
        if travelling {
            w.request_animation_frame();
        }
        let x = |i: f32| (i + 0.5) * pitch - off;
        let first = (off / pitch).floor().max(0.) as usize;
        let last = (((off + width) / pitch).ceil() as usize).min(count);
        let tall = Self::height(phone);
        let h = if phone { 42. } else { 46. };
        let tail = ((p - tail) * pitch).clamp(-pitch * 0.44, pitch * 0.44);
        let wide = (pitch + extra + tail.abs()).min(width);
        let left = (x(p) - (pitch + extra) / 2. - tail.max(0.)).clamp(0., width - wide);
        let high = (h + 10.) * (1. - 0.18 * tail.abs() / pitch);
        let [measure, down, moved, up, wheel] = std::array::from_fn(|_| self.clone());
        let next = select.clone();
        let mut rail = div()
            .id("media-filmstrip")
            .debug_selector(|| "media-filmstrip".into())
            .relative()
            .w_full()
            .max_w(px(max_width))
            .when(!phone, |rail| {
                let rail = rail.rounded(px(crate::style::radius::SURFACE));
                if style.high_contrast {
                    rail.bg(style.main)
                } else {
                    crate::style::frost(rail.bg(style.main.opacity(0.33)), 1.)
                }
            })
            .flex_none()
            .h(px(tall))
            .overflow_hidden()
            .child(
                canvas(
                    move |bounds, _, _| {
                        let mut a = measure.0.borrow_mut();
                        let Some(s) = a.as_mut() else { return false };
                        s.bounds = bounds;
                        s.origin = f32::from(bounds.left());
                        let width = f32::from(bounds.size.width).max(1.);
                        let changed = (s.width - width).abs() > 0.1;
                        if changed {
                            s.cancel();
                            s.width = width;
                            s.scroll = None;
                        }
                        changed
                    },
                    |_, changed, w, _| {
                        if changed {
                            w.refresh()
                        }
                    },
                )
                .absolute()
                .inset_0(),
            )
            .child(
                div()
                    .absolute()
                    .left(px(left))
                    .top(px((tall - high) / 2.))
                    .w(px(wide))
                    .h(px(high))
                    .rounded(px(crate::style::radius::HIGHLIGHT))
                    .bg(style.pressed),
            )
            .on_mouse_down(MouseButton::Left, move |e, w, cx| {
                if let Some(s) = down.0.borrow_mut().as_mut() {
                    s.begin(f32::from(e.position.x) - s.origin, motion::now());
                }
                cx.stop_propagation();
                w.refresh();
            })
            .child(
                canvas(
                    |_, _, _| (),
                    move |_, _, window, _| {
                        // Keep ownership across the strip boundary. A diagonal finger
                        // stroke can end above the rail, over the displayed picture.
                        window.on_mouse_event(move |e: &skaera::MouseMoveEvent, phase, w, cx| {
                            if phase == skaera::DispatchPhase::Capture
                                && e.dragging()
                                && let Some(s) = moved.0.borrow_mut().as_mut()
                                && s.drag.is_some()
                                && s.pad.is_none()
                            {
                                if skaera::platform::touch::cancelled(e.position) {
                                    s.cancel();
                                } else {
                                    s.moved(f32::from(e.position.x) - s.origin, motion::now());
                                }
                                w.prevent_default();
                                cx.stop_propagation();
                                w.refresh();
                            }
                        });
                        window.on_mouse_event(move |e: &skaera::MouseUpEvent, phase, w, cx| {
                            if phase != skaera::DispatchPhase::Capture
                                || e.button != MouseButton::Left
                            {
                                return;
                            }
                            let to = {
                                let mut state = up.0.borrow_mut();
                                let Some(s) = state.as_mut() else { return };
                                if s.drag.is_none() || s.pad.is_some() {
                                    return;
                                }
                                let now = motion::now();
                                s.moved(f32::from(e.position.x) - s.origin, now);
                                if skaera::platform::touch::cancelled(e.position)
                                    || (!s.bounds.contains(&e.position)
                                        && !s.drag.is_some_and(|d| d.moved))
                                {
                                    s.cancel();
                                    None
                                } else {
                                    s.end(now, animate)
                                }
                            };
                            if let Some(i) = to
                                && i != selected
                            {
                                next(i, w, cx);
                            }
                            cx.stop_propagation();
                            w.refresh();
                        });
                    },
                )
                .absolute()
                .inset_0(),
            );
        let next = select.clone();
        rail = rail.on_scroll_wheel(move |e, w, cx| {
            let now = motion::now();
            let delta = e.delta.pixel_delta(px(pitch));
            let by = f32::from(if delta.x.abs() > delta.y.abs() {
                delta.x
            } else {
                delta.y
            });
            let to = wheel
                .0
                .borrow_mut()
                .as_mut()
                .and_then(|s| match e.touch_phase {
                    // Both iOS and Wayland send Started before TouchHold::Touched
                    // marks the pointer as a finger. Claim it on that first event.
                    skaera::TouchPhase::Started => {
                        w.take_finger();
                        let stopped = s.coast.take();
                        s.cancel();
                        stopped.map(|p| p.round() as usize)
                    }
                    skaera::TouchPhase::Ended if skaera::platform::touch::pan_cancelled() => {
                        s.cancel();
                        None
                    }
                    skaera::TouchPhase::Ended => s.lift_pad(now, animate),
                    skaera::TouchPhase::Moved
                        if matches!(e.delta, skaera::ScrollDelta::Pixels(_))
                            && (s.drag.is_none() || s.pad.is_some()) =>
                    {
                        if by != 0. {
                            s.precise(by, now);
                        }
                        None
                    }
                    skaera::TouchPhase::Moved if s.drag.is_none() => {
                        s.coast = None;
                        let base = s
                            .wheel
                            .filter(|(_, t)| now.saturating_duration_since(*t).as_millis() < 160)
                            .map_or(selected as f32, |(p, _)| p);
                        let p = s.limit(base - by / pitch);
                        s.wheel = Some((p, now));
                        Some(p.round() as usize)
                    }
                    _ => None,
                });
            w.refresh();
            if let Some(i) = to
                && i != selected
            {
                next(i, w, cx);
            }
            cx.stop_propagation();
        });
        for i in first..last {
            let Tile {
                label,
                thumbnail,
                duration,
            } = tile(i);
            let next = select.clone();
            let active = (1. - (i as f32 - p).abs()).max(0.);
            let active = active * active * (3. - 2. * active);
            let width = pitch + extra * active;
            let shift = (i as f32 - p).signum() * (1. - active) * extra / 2.;
            let item = div()
                .id(("media-thumbnail", i))
                .absolute()
                .left(px(x(i as f32) + shift - width / 2.))
                .top(px((tall - h - 10.) / 2.))
                .w(px(width))
                .h(px(h + 10.))
                .flex()
                .items_center()
                .justify_center()
                .tab_index(0)
                .role(skaera::Role::Button)
                .aria_label(label)
                .aria_selected(i == selected)
                .on_click(move |event, w, cx| {
                    if matches!(event, ClickEvent::Keyboard(_)) {
                        next(i, w, cx);
                    }
                })
                .child(
                    div()
                        .relative()
                        .w(px(width - 10.))
                        .h(px(h))
                        .overflow_hidden()
                        .rounded(px(crate::style::radius::HIGHLIGHT - 3.))
                        .opacity(if phone { 0.82 + 0.18 * active } else { 0.96 + 0.04 * active })
                        .hover(|d| d.opacity(1.))
                        .child(thumbnail)
                        .children(duration.map(|time| {
                            div()
                                .absolute()
                                .bottom(px(2.))
                                .right(px(2.))
                                .px(px(3.))
                                .rounded(px(5.))
                                .bg(skaera::black().opacity(0.72))
                                .text_color(skaera::white())
                                .text_size(px(10.))
                                .child(time)
                        })),
                );
            rail = rail.child(ring.control(
                item,
                ("media-thumbnail", i).into(),
                crate::style::radius::HIGHLIGHT,
                cx,
            ));
        }
        div()
            .w_full()
            .flex_none()
            .flex()
            .justify_center()
            .child(rail)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    #[skaera::test]
    fn first_touch_claims_the_strip_and_an_abandoned_drag_never_selects(
        cx: &mut skaera::TestAppContext,
    ) {
        use skaera::platform::touch::{Gesture, give};
        use skaera::{Context, Modifiers, ScrollWheelEvent, TouchPhase, point};
        struct Gallery(Filmstrip);
        impl skaera::Render for Gallery {
            fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                let style = Style::for_scheme("Inter".into(), false, crate::style::DEFAULT_ACCENT);
                self.0.build(
                    5,
                    12,
                    true,
                    &style,
                    &Default::default(),
                    |i| Tile {
                        label: i.to_string(),
                        thumbnail: div().into_any_element(),
                        duration: None,
                    },
                    |_, _, _| panic!("a cancelled drag committed"),
                    window,
                    cx,
                )
            }
        }
        let film = Filmstrip::default();
        let (_, w) = cx.add_window_view(|_, _| Gallery(film.clone()));
        w.run_until_parked();
        let start = w.debug_bounds("media-filmstrip").unwrap().center();
        w.simulate_event(ScrollWheelEvent {
            position: start,
            touch_phase: TouchPhase::Started,
            ..Default::default()
        });
        let mut send = |gesture| {
            let target = RefCell::new(&mut *w);
            give(gesture, Modifiers::default(), |input| {
                target
                    .borrow_mut()
                    .update(|window, cx| window.dispatch_event(input, cx))
            })
        };
        assert!(send(Gesture::Touch { position: start }));
        assert!(send(Gesture::Pull {
            start,
            position: start - point(px(90.), px(6.))
        }));
        assert!(film.preview().is_some_and(|i| i > 5));
        send(Gesture::Abandon);
        w.run_until_parked();
        assert!(!film.busy());
        assert_eq!(film.preview(), None);
    }
    #[test]
    fn desktop_strip_fills_the_ends_and_centers_the_middle() {
        let mut s = State::new(10, 0, 556., 76.);
        s.edge_inset = Some(12.);
        assert_eq!(s.offset(0.), -12.);
        assert_eq!(s.offset(4.), 64.);
        assert_eq!(s.offset(9.), 216.);
        s.count = 3;
        assert_eq!(s.offset(0.), s.offset(2.));
        assert_eq!(s.offset(1.), -164.);
    }
    #[test]
    fn end_tiles_center_and_reverse_without_committing() {
        let t = motion::now();
        let mut s = State::new(3, 0, 400., 50.);
        for i in 0..3 {
            assert_eq!((i as f32 + 0.5) * s.pitch - s.offset(i as f32), 200.);
        }
        s.begin(200., t);
        s.moved(100., t + Duration::from_millis(100));
        assert_eq!(s.follow(t), 2.);
        s.moved(205., t + Duration::from_millis(150));
        assert_eq!(s.follow(t), 0.);
        assert_eq!(s.selected, 0);
    }
    #[test]
    fn centred_pair_and_long_collection_cancel_without_selecting() {
        let now = motion::now();
        let mut pair = State::new(2, 0, 740., 56.);
        pair.extra = 24.;
        pair.begin(406., now);
        assert_eq!(pair.end(now, true), Some(0));
        pair.begin(418., now);
        assert_eq!(pair.end(now, true), Some(1));
        let mut many = State::new(10000, 5000, 300., 60.);
        many.begin(150., now);
        many.moved(210., now + Duration::from_millis(20));
        let film = Filmstrip(Rc::new(RefCell::new(Some(many))));
        assert!(film.busy());
        film.cancel();
        assert!(!film.busy());
        assert_eq!(film.0.borrow_mut().as_mut().unwrap().end(now, true), None);
    }
    #[test]
    fn hold_is_stable_and_edges_travel_both_ways() {
        let mut s = State::new(100, 50, 500., 100.);
        let now = motion::now();
        let at = |ms| now + Duration::from_millis(ms);
        s.begin(350., now);
        s.moved(350., at(250));
        assert_eq!(s.follow(at(250)), 51.);
        s.position.head_for(51., false);
        assert_eq!(s.follow(at(300)), 51.);
        s.moved(500., at(350));
        let right = s.follow(at(350));
        assert!(s.follow(at(400)) > right);
        s.moved(0., at(450));
        let left = s.follow(at(450));
        assert!(s.follow(at(500)) < left);
        assert_eq!(s.selected, 50);
    }
    #[test]
    fn a_coast_can_be_caught_and_reversed_and_respects_reduced_motion() {
        let mut s = State::new(100, 30, 500., 50.);
        let start = motion::now();
        let at = |ms| start + Duration::from_millis(ms);
        s.begin(250., start);
        s.moved(190., at(40));
        assert_eq!(s.end(at(45), true), None);
        assert_eq!(s.advance(at(85), true), None);
        let here = s.coast.unwrap();
        assert!(here > 31.2);
        s.begin(150., at(86));
        assert_eq!(s.follow(at(86)), here);
        s.moved(250., at(116));
        assert_eq!(s.end(at(120), false), Some((here - 2.).round() as usize));
        assert!(s.coast.is_none());
        assert_eq!(s.advance(at(150), true), None);
    }
    #[test]
    fn touchpad_without_a_start_coasts_and_cancellation_discards_the_lift() {
        let t = motion::now();
        let mut s = State::new(50, 10, 400., 50.);
        s.precise(-25., t);
        s.precise(-30., t + Duration::from_millis(20));
        assert_eq!(s.lift_pad(t + Duration::from_millis(24), true), None);
        assert!(s.coast.unwrap() > 11.);
        s.cancel();
        assert_eq!(s.advance(t + Duration::from_millis(60), true), None);
        assert!(s.coast.is_none());
        s.precise(-60., t + Duration::from_millis(100));
        s.cancel();
        assert_eq!(s.lift_pad(t + Duration::from_millis(120), false), None);
    }
    #[test]
    fn tap_commits_at_once_and_a_flick_settles_at_the_edge() {
        let mut s = State::new(5, 2, 500., 100.);
        let t = motion::now();
        let at = |ms| t + Duration::from_millis(ms);
        s.begin(50., t);
        assert_eq!(s.end(t, true), Some(0));
        s.begin(250., t);
        s.moved(175., at(20));
        assert_eq!(s.end(at(25), true), None);
        assert_eq!(s.advance(at(145), true), Some(4));
        s.begin(250., t);
        s.moved(175., at(20));
        s.moved(315., at(50));
        assert_eq!(s.end(at(51), true), None);
        assert_eq!(s.advance(at(171), true), Some(0));
        assert_eq!(s.end(at(55), true), None);
    }
}
