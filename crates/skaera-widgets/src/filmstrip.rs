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
    scroll: Option<Glide>,
    position: Glide,
    tail: Glide,
    drag: Option<Drag>,
    momentum: skaera::ScrollMomentum,
    coast: Option<f32>,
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
            scroll: None,
            position: Glide::new(selected as f32),
            tail: Glide::page(selected as f32),
            drag: None,
            momentum: Default::default(),
            coast: None,
            wheel: None,
            tick: motion::now(),
        }
    }
    fn limit(&self, p: f32) -> f32 {
        p.clamp(0., self.count.saturating_sub(1) as f32)
    }
    fn offset(&self, p: f32) -> f32 {
        (p + 0.5) * self.pitch - self.width / 2.
    }
    fn begin(&mut self, x: f32, now: Instant) {
        let from = self
            .coast
            .take()
            .unwrap_or_else(|| self.position.sample(now).0);
        self.momentum.begin(now);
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
            if dx.abs() < 4. && (elapsed < 0.205 || self.wheel.is_some()) {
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
    fn cancel(&mut self) {
        self.drag = None;
        self.coast = None;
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
        if phone { 76. } else { 86. }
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
            56.
        };
        let s = state.get_or_insert_with(|| State::new(count, selected, width, pitch));
        if s.count != count || s.pitch != pitch {
            *s = State::new(count, selected, width, pitch);
        }
        if s.active && !w.is_window_active() {
            s.cancel();
        }
        s.active = w.is_window_active();
        if selected != s.selected {
            s.coast = None;
            s.drag = None;
            s.selected = selected;
        }
        let landed = s.advance(now, animate);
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
        let h = if phone { 42. } else { 52. };
        let tail = ((p - tail) * pitch).clamp(-pitch * 0.44, pitch * 0.44);
        let extra = if phone { 18. } else { 24. };
        s.extra = extra;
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
            .max_w(px(770.))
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
                    .rounded(px(crate::style::radius::BUTTON))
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
                            {
                                s.moved(f32::from(e.position.x) - s.origin, motion::now());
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
                                let Some(d) = s.drag else { return };
                                let now = motion::now();
                                s.moved(f32::from(e.position.x) - s.origin, now);
                                if !d.moved
                                    && !s.bounds.contains(&e.position)
                                    && !s.drag.is_some_and(|d| d.moved)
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
                    skaera::TouchPhase::Started if w.pointer_is_finger() => {
                        w.take_finger();
                        None
                    }
                    skaera::TouchPhase::Started => {
                        s.begin(s.width / 2., now);
                        s.wheel = Some((s.width / 2., now));
                        None
                    }
                    skaera::TouchPhase::Ended => {
                        s.wheel.take()?;
                        if !s.drag.is_some_and(|d| d.moved) {
                            s.cancel();
                            return None;
                        }
                        s.end(now, animate)
                    }
                    skaera::TouchPhase::Moved if s.wheel.is_some() && s.drag.is_some() => {
                        let x = s.wheel.unwrap().0 + by;
                        s.wheel = Some((x, now));
                        s.moved(x, now);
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
                        .rounded(px(9.))
                        .opacity(0.82 + 0.18 * active)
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
                crate::style::radius::BUTTON,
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
