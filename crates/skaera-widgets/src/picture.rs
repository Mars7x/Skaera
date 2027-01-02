//! Direct manipulation of a fitted picture. Only a drag begun and finished
//! at fit can leave the picture. A pinch cancels any single-finger swipe.
use crate::motion::{self, Glide, Phase};
use skaera::{
    App, Bounds, Div, MouseButton, Pixels, Point, ScrollDelta, TouchPhase, Window, canvas, div,
    point, prelude::*, px, relative, size,
};
use std::{cell::RefCell, rc::Rc, time::Instant};

/// Give a quick second press priority, without holding back visible feedback
/// for the platform's entire double-click interval. Count from press on
/// desktop, or from the synthetic click at finger lift on touchscreens.
pub const MEDIA_TAP_DELAY: std::time::Duration = std::time::Duration::from_millis(120);

/// Soft contrast behind controls overlaid at the top of a dark media viewer.
/// Keep the media sharp and let the gradient fade into the picture.
pub fn toolbar(style: &crate::style::Style) -> Div {
    if style.high_contrast {
        div().bg(style.main)
    } else {
        div().bg(skaera::linear_gradient(
            180.,
            skaera::linear_color_stop(skaera::black().opacity(0.52), 0.),
            skaera::linear_color_stop(skaera::black().opacity(0.), 1.),
        ))
    }
}

/// Deliberate pointer movement reveals media controls, including over the
/// letterbox. Ignore touch emulation, drags and small tremors after a click.
pub fn reveals_controls(
    event: &skaera::MouseMoveEvent,
    window: &Window,
    hidden_at: Option<Point<Pixels>>,
) -> bool {
    event.pressed_button.is_none()
        && !window.pointer_is_finger()
        && !skaera::platform::touch::cancelled(event.position)
        && hidden_at.is_none_or(|at| (event.position - at).magnitude() >= 6.)
}

/// Navigation requested by a completed gesture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Swipe {
    Previous,
    Next,
    Dismiss,
}

struct ZoomMotion {
    progress: Glide,
    zoom: f32,
    offset: Point<Pixels>,
}

#[derive(Default)]
struct State {
    immersive: bool,
    before_tap: Option<bool>,
    hidden_at: Option<Point<Pixels>>,
    focus: Option<Glide>,
    zoom_motion: Option<ZoomMotion>,
    drawn: Option<(f32, Point<Pixels>)>,
    active: bool,
    tap: Option<skaera::Task<()>>,
    // Zero is the initial fit.
    zoom: f32,
    offset: Point<Pixels>,
    center: Point<Pixels>,
    half: Point<Pixels>,
    drag: Option<Point<Pixels>>,
    mouse: Option<(Point<Pixels>, Instant)>,
    travelled: bool,
}

const MAX_ZOOM: f32 = 6.;

impl State {
    fn limit(&mut self) {
        let bound = self.half * (self.zoom.max(1.) - 1.);
        self.offset.x = self.offset.x.clamp(-bound.x, bound.x);
        self.offset.y = self.offset.y.clamp(-bound.y, bound.y);
    }
    fn toggle_at(&mut self, at: Point<Pixels>) {
        self.animate_to(if self.zoom > 1. { 1. } else { 2. }, at);
    }
    fn animate_to(&mut self, target: f32, at: Point<Pixels>) {
        if target == self.zoom.max(1.) {
            return;
        }
        let (zoom, offset) = self.drawn.unwrap_or((self.zoom.max(1.), self.offset));
        self.zoom_to(target, at);
        self.drawn = Some((zoom, offset));
        self.zoom_motion = Some(ZoomMotion {
            progress: Glide::new(0.),
            zoom,
            offset,
        });
    }
    fn advance_zoom(&mut self, animate: bool, now: Instant) {
        let Some(motion) = &mut self.zoom_motion else {
            return;
        };
        motion.progress.head_for(1., animate);
        let (t, active) = motion.progress.sample(now);
        if active {
            // A pinch can leave any magnification. Both components must travel
            // the same fraction of the distance from the last rendered frame.
            self.drawn = Some((
                motion.zoom + (self.zoom.max(1.) - motion.zoom) * t,
                motion.offset + (self.offset - motion.offset) * t,
            ));
        } else {
            self.zoom_motion = None;
            self.drawn = None;
        }
    }
    fn interrupt_zoom(&mut self) {
        if let Some((zoom, offset)) = self.drawn.take() {
            self.zoom = zoom;
            self.offset = offset;
            self.zoom_motion = None;
        }
    }
    fn scale(&mut self, scale: f32, at: Point<Pixels>) {
        self.zoom_to((self.zoom.max(1.) * scale).clamp(1., MAX_ZOOM), at);
    }
    fn zoom_to(&mut self, target: f32, at: Point<Pixels>) {
        self.tap = None;
        self.before_tap = None;
        let old = self.zoom.max(1.);
        self.zoom = target;
        self.offset += (self.center + self.offset - at) * (self.zoom / old - 1.);
        self.limit();
        self.drag = None;
        self.mouse = None;
    }
    fn cancel_input(&mut self) {
        self.tap = None;
        self.before_tap = None;
        self.mouse = None;
        self.drag = None;
        self.travelled = false;
    }
    fn begin(&mut self, mouse: Option<(Point<Pixels>, Instant)>) {
        self.tap = None;
        self.mouse = mouse;
        self.drag = Some(Point::default());
        self.travelled = false;
    }
    fn move_by(&mut self, delta: Point<Pixels>) {
        if let Some(by) = &mut self.drag {
            *by += delta;
            self.travelled |= by.x.abs().max(by.y.abs()) > px(5.);
        }
        if self.travelled {
            self.interrupt_zoom();
        }
        if self.zoom > 1. {
            self.offset += delta;
            self.limit();
        }
    }
    fn end(&mut self) -> Option<Swipe> {
        if skaera::platform::touch::pan_cancelled() {
            self.cancel_input();
            return None;
        }
        self.mouse = None;
        let by = self.drag.take()?;
        if self.zoom > 1. {
            return None;
        }
        if by.x.abs() > px(60.) && by.y.abs() < by.x.abs() * 0.7 {
            Some(if by.x < px(0.) {
                Swipe::Next
            } else {
                Swipe::Previous
            })
        } else if by.y > px(84.) && by.x.abs() < by.y * 0.55 {
            Some(Swipe::Dismiss)
        } else {
            None
        }
    }
}

/// The moving picture and its controls, in window content coordinates.
pub struct ViewerFrame {
    pub bounds: Bounds<Pixels>,
    pub radius: Pixels,
    pub controls: f32,
}

fn frame(
    room: Bounds<Pixels>,
    origin: Option<Bounds<Pixels>>,
    ratio: f32,
    bars: [f32; 2],
    progress: f32,
    focus: f32,
) -> ViewerFrame {
    let [top, bottom] = bars;
    let w = f32::from(room.size.width);
    let h = f32::from(room.size.height);
    // Reserve only permanent insets. Visibility belongs to the overlay,
    // so even an interrupted fade leaves the media at the same coordinates.
    let width = w.min((h - top - bottom).max(1.) * ratio);
    let height = width / ratio;
    let end = Bounds::new(
        point(
            px((w - width) / 2.),
            px((h - height + top - bottom) / 2.),
        ),
        size(px(width), px(height)),
    );
    let start = origin
        .filter(|b| b.intersects(&room))
        .map(|b| Bounds::new(b.origin - room.origin, b.size))
        .unwrap_or(end);
    let between = |a: Pixels, b: Pixels| a + (b - a) * progress;
    let bounds = Bounds::from_corners(
        point(
            between(start.left(), end.left()),
            between(start.top(), end.top()),
        ),
        point(
            between(start.right(), end.right()),
            between(start.bottom(), end.bottom()),
        ),
    );
    ViewerFrame {
        bounds,
        radius: px(crate::style::radius::ROW * (1. - progress)),
        controls: motion::stage(progress, 0.32, 0.94) * (1. - motion::stage(focus, 0., 0.62)),
    }
}

/// Keep one per viewer. Reset when changing the picture.
#[derive(Default, Clone)]
pub struct PictureView(Rc<RefCell<State>>);

impl PictureView {
    /// Use with Presence::sync_page and Dialog::media_viewer. Start from
    /// the visible thumbnail, then fit the picture within permanent top and
    /// bottom insets. Pass [0., 0.] for controls overlaid on the picture.
    pub fn frame(
        &self,
        phase: Phase,
        origin: Option<Bounds<Pixels>>,
        dimensions: Option<(u32, u32)>,
        bars: [f32; 2],
        window: &Window,
        cx: &App,
    ) -> ViewerFrame {
        let inset = window.client_inset().unwrap_or_default();
        let room = Bounds::new(
            point(inset, inset),
            window.viewport_size().map(|n| n - inset * 2.),
        );
        let ratio = dimensions
            .filter(|&(w, h)| w > 0 && h > 0)
            .map_or(room.size.width / room.size.height, |(w, h)| {
                w as f32 / h as f32
            });
        let mut s = self.0.borrow_mut();
        let active = window.is_window_active();
        if phase.leaving || (s.active && !active) {
            s.cancel_input();
        }
        s.active = active;
        let target = if s.immersive { 1. } else { 0. };
        let focus = s.focus.get_or_insert_with(|| Glide::new(0.));
        focus.head_for(target, motion::animate(cx));
        let (f, moving) = focus.sample(motion::now());
        let mut result = frame(room, origin, ratio, bars, phase.t, f);
        s.advance_zoom(motion::animate(cx), motion::now());
        if moving || phase.moving() || s.drawn.is_some() {
            motion::next_frame(window)
        }
        result.radius *= (2. - s.drawn.map_or(s.zoom, |v| v.0)).clamp(0., 1.);
        result
    }

    pub fn zoomed(&self) -> bool {
        self.0.borrow().zoom > 1.
    }
    pub fn reset(&self) {
        *self.0.borrow_mut() = State::default();
    }
    /// Change the media while preserving the user's choice of chrome.
    pub fn change(&self) {
        let immersive = self.immersive();
        let focus = self.0.borrow().focus;
        let hidden_at = self.0.borrow().hidden_at;
        *self.0.borrow_mut() = State {
            immersive,
            hidden_at,
            focus,
            ..Default::default()
        };
    }
    pub fn immersive(&self) -> bool {
        self.0.borrow().immersive
    }
    pub fn reveal(&self) {
        let mut state = self.0.borrow_mut();
        state.tap = None;
        state.before_tap = None;
        state.hidden_at = None;
        state.immersive = false;
    }
    pub fn toggle(&self) {
        let mut s = self.0.borrow_mut();
        let center = s.center;
        s.toggle_at(center);
    }
    /// Double magnification about the viewport centre, up to the pinch limit.
    pub fn zoom_in(&self) {
        self.zoom_by(2.);
    }
    /// Halve magnification without going below fit.
    pub fn zoom_out(&self) {
        self.zoom_by(0.5);
    }
    fn zoom_by(&self, scale: f32) {
        let mut state = self.0.borrow_mut();
        let center = state.center;
        let target = (state.zoom.max(1.) * scale).clamp(1., MAX_ZOOM);
        state.animate_to(target, center);
    }
    /// Return to fit while preserving the visibility of viewer controls.
    pub fn fit(&self) {
        let mut state = self.0.borrow_mut();
        let center = state.center;
        state.animate_to(1., center);
    }
    /// The child fills the viewport with its image fitted inside.
    pub fn build(
        &self,
        child: impl IntoElement,
        navigate: impl Fn(Swipe, &mut Window, &mut App) + 'static,
    ) -> Div {
        self.surface(child, navigate, false)
    }
    /// A tap toggles controls. A double tap zooms and preserves their previous state.
    pub fn immersive_surface(
        &self,
        child: impl IntoElement,
        navigate: impl Fn(Swipe, &mut Window, &mut App) + 'static,
    ) -> Div {
        self.surface(child, navigate, true)
    }
    fn surface(
        &self,
        child: impl IntoElement,
        navigate: impl Fn(Swipe, &mut Window, &mut App) + 'static,
        immersive: bool,
    ) -> Div {
        let navigate = Rc::new(navigate);
        let touch = navigate.clone();
        let hover = self.clone();
        let [measure, pinch, wheel, down, moved, up, outside] =
            std::array::from_fn(|_| self.0.clone());
        let s = self.0.borrow();
        let (zoom, offset) = s.drawn.unwrap_or((s.zoom.max(1.), s.offset));
        div()
            .relative()
            .overflow_hidden()
            .child(
                canvas(
                    move |bounds, _, _| {
                        let mut s = measure.borrow_mut();
                        s.center = bounds.center();
                        s.half = s.center - bounds.origin;
                        let old = s.offset;
                        s.limit();
                        old != s.offset
                    },
                    move |_, changed, window, _| {
                        if immersive {
                            window.on_mouse_event(
                                move |event: &skaera::MouseMoveEvent, phase, w, _| {
                                    if !phase.capture() {
                                        return;
                                    }
                                    let s = hover.0.borrow();
                                    if (s.immersive || s.tap.is_some())
                                        && reveals_controls(event, w, s.hidden_at)
                                    {
                                        drop(s);
                                        hover.reveal();
                                        w.refresh();
                                    }
                                },
                            );
                        }
                        if changed {
                            window.refresh();
                        }
                    },
                )
                .absolute()
                .inset_0(),
            )
            .child(
                div()
                    .absolute()
                    .size(relative(zoom))
                    .left(relative((1. - zoom) / 2.))
                    .top(relative((1. - zoom) / 2.))
                    .child(
                        div()
                            .relative()
                            .size_full()
                            .left(offset.x)
                            .top(offset.y)
                            .child(child),
                    ),
            )
            .on_pinch(move |e, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
                let mut s = pinch.borrow_mut();
                s.interrupt_zoom();
                s.offset += e.delta;
                s.scale(e.scale, e.position);
                window.refresh();
            })
            .on_scroll_wheel(move |e, window, cx| {
                let mut s = wheel.borrow_mut();
                match e.touch_phase {
                    TouchPhase::Started => s.begin(None),
                    TouchPhase::Moved => {
                        if let ScrollDelta::Pixels(delta) = e.delta {
                            s.move_by(delta);
                            if s.zoom > 1. {
                                window.refresh();
                            }
                        }
                    }
                    TouchPhase::Ended => {
                        let action = s.end();
                        drop(s);
                        if let Some(action) = action {
                            touch(action, window, cx);
                        }
                    }
                }
                cx.stop_propagation();
            })
            .on_mouse_down(MouseButton::Left, move |e, _, cx| {
                down.borrow_mut()
                    .begin(Some((e.position, cx.background_executor().now())))
            })
            .on_mouse_move(move |e, window, _| {
                if !e.dragging() {
                    return;
                }
                let mut s = moved.borrow_mut();
                if let Some((last, pressed)) = s.mouse {
                    s.mouse = Some((e.position, pressed));
                    s.move_by(e.position - last);
                    if s.zoom > 1. {
                        window.refresh();
                    }
                }
            })
            .on_mouse_up_out(MouseButton::Left, move |_, _, _| {
                outside.borrow_mut().end();
            })
            .on_mouse_up(MouseButton::Left, move |e, window, cx| {
                let mut s = up.borrow_mut();
                let Some((last, pressed)) = s.mouse else {
                    return;
                };
                s.move_by(e.position - last);
                let action = s.end();
                if e.click_count == 2 && !s.travelled {
                    // A slower pair can arrive after the first tap began an
                    // animation. Retarget its existing glide from the drawn frame.
                    if let Some(previous) = s.before_tap.take() {
                        s.immersive = previous;
                    }
                    s.toggle_at(e.position);
                    window.refresh();
                } else if immersive && e.click_count == 1 && !s.travelled {
                    s.hidden_at = Some(e.position);
                    s.before_tap = Some(s.immersive);
                    let deadline = pressed + MEDIA_TAP_DELAY;
                    let active = window.is_window_active();
                    let state = Rc::downgrade(&up);
                    s.tap = Some(window.spawn(cx, async move |cx| {
                        let executor = cx.background_executor();
                        executor
                            .timer(deadline.saturating_duration_since(executor.now()))
                            .await;
                        if let Some(state) = state.upgrade() {
                            let _ = cx.update(|window, _| {
                                if !active || window.is_window_active() {
                                    let mut s = state.borrow_mut();
                                    s.immersive = !s.immersive;
                                    window.refresh();
                                }
                            });
                        }
                    }));
                }
                drop(s);
                if let Some(action) = action {
                    navigate(action, window, cx);
                }
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn directional_zoom_stays_bounded_and_preserves_chrome() {
        let view = PictureView::default();
        view.0.borrow_mut().immersive = true;
        view.zoom_out();
        assert!(!view.zoomed());
        for expected in [2., 4., MAX_ZOOM, MAX_ZOOM] {
            view.zoom_in();
            assert_eq!(view.0.borrow().zoom, expected);
        }
        view.zoom_out();
        assert_eq!(view.0.borrow().zoom, MAX_ZOOM / 2.);
        view.fit();
        view.fit();
        assert!(!view.zoomed());
        assert!(view.immersive());
    }
    #[test]
    fn fit_and_reversal_start_from_the_visible_transform() {
        for zoom in [1.5, 2., 3., 6.] {
            let offset = point(px(40.), px(-25.));
            let mut s = State {
                zoom,
                offset,
                half: point(px(200.), px(200.)),
                ..Default::default()
            };
            s.toggle_at(Point::default());
            let now = motion::now();
            s.advance_zoom(true, now);
            assert_eq!(s.drawn, Some((zoom, offset)));
            s.advance_zoom(true, now + std::time::Duration::from_millis(40));
            let (z, pan) = s.drawn.unwrap();
            assert!(z > 1. && z < zoom);
            assert!((pan.x - offset.x * ((z - 1.) / (zoom - 1.))).abs() < px(0.001));
            s.toggle_at(point(px(70.), px(30.)));
            s.advance_zoom(true, motion::now());
            assert_eq!(s.drawn, Some((z, pan)));
            s.interrupt_zoom();
            assert_eq!((s.zoom, s.offset), (z, pan));
            s.toggle_at(Point::default());
            s.advance_zoom(false, motion::now());
            assert!(s.drawn.is_none());
            assert_eq!((s.zoom, s.offset), (1., Point::default()));
        }
    }

    #[skaera::test]
    fn quick_and_late_double_taps_zoom_without_changing_the_controls(
        cx: &mut skaera::TestAppContext,
    ) {
        use skaera::{Context, Modifiers, MouseDownEvent, MouseUpEvent, ScrollWheelEvent};
        use std::time::Duration;
        struct Viewer(PictureView);
        impl skaera::Render for Viewer {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                self.0
                    .immersive_surface(div(), |_, _, _| panic!("unexpected swipe"))
                    .size_full()
            }
        }
        let view = PictureView::default();
        let (_, w) = cx.add_window_view(|_, _| Viewer(view.clone()));
        let position = point(px(50.), px(50.));
        let down = |click_count| MouseDownEvent {
            button: MouseButton::Left,
            position,
            modifiers: Modifiers::default(),
            click_count,
            first_mouse: false,
        };
        let up = |click_count| MouseUpEvent {
            button: MouseButton::Left,
            position,
            modifiers: Modifiers::default(),
            click_count,
        };
        let wait = |w: &mut skaera::VisualTestContext, ms| {
            w.executor().advance_clock(Duration::from_millis(ms));
            w.run_until_parked();
        };
        w.run_until_parked();
        for (touch, gap, hidden) in [
            (true, 75, false),
            (false, 75, true),
            (true, 330, true),
            (false, 330, false),
        ] {
            view.reset();
            view.0.borrow_mut().immersive = hidden;
            w.simulate_event(down(1));
            w.simulate_event(up(1));
            wait(w, gap);
            assert_eq!(view.immersive(), hidden ^ (gap > 120));
            if touch {
                w.simulate_event(ScrollWheelEvent {
                    position,
                    touch_phase: TouchPhase::Started,
                    ..Default::default()
                });
            } else {
                w.simulate_event(down(2));
            }
            wait(w, 110);
            assert_eq!(view.immersive(), hidden ^ (gap > 120));
            if touch {
                w.simulate_event(down(2));
            }
            w.simulate_event(up(2));
            wait(w, 500);
            assert!(view.zoomed());
            assert_eq!(view.immersive(), hidden);
        }
        view.reset();
        w.simulate_event(down(1));
        wait(w, 80);
        w.simulate_event(up(1));
        wait(w, 41);
        assert!(view.immersive());
        for at in [
            position,
            position + point(px(2.), px(0.)),
            point(px(-10000.), px(-10000.)),
        ] {
            w.simulate_mouse_move(at, None, Modifiers::default());
            assert!(view.immersive());
        }
        w.simulate_mouse_move(
            position + point(px(20.), px(0.)),
            None,
            Modifiers::default(),
        );
        assert!(!view.immersive());
    }

    use skaera::point;
    #[test]
    fn thumbnail_and_immersive_endpoints() {
        let room = Bounds::new(point(px(8.), px(8.)), size(px(1000.), px(800.)));
        let origin = Bounds::new(point(px(30.), px(70.)), size(px(160.), px(90.)));
        let at = |p, f| frame(room, Some(origin), 2., [60., 86.], p, f);
        assert_eq!(at(0., 0.).bounds.origin, origin.origin - room.origin);
        assert_eq!(at(0., 0.).bounds.size, origin.size);
        assert_eq!(at(1., 1.).radius, px(0.));
        assert_eq!(at(1., 1.).bounds.size, size(px(1000.), px(500.)));
        assert_eq!(at(1., 0.).controls, 1.);
        assert_eq!(at(1., 1.).controls, 0.);
        assert_eq!(at(1., 0.5).radius, at(1., 0.).radius);
        for ratio in [0.6, 1., 1.6, 2.] {
            for bars in [[0., 0.], [60., 86.]] {
                for progress in [0.5, 1.] {
                    let visible = frame(room, Some(origin), ratio, bars, progress, 0.);
                    for focus in [0.2, 0.5, 1.] {
                        let faded = frame(room, Some(origin), ratio, bars, progress, focus);
                        assert_eq!(faded.bounds, visible.bounds);
                        assert_eq!(faded.radius, visible.radius);
                    }
                }
            }
        }
        assert_eq!(frame(room, None, 1.25, [0., 0.], 1., 0.).bounds.size, room.size);
        assert!(at(0.5, 0.).bounds.size.width > origin.size.width);
    }
    fn swipe(x: f32, y: f32) -> Option<Swipe> {
        let mut s = State::default();
        s.begin(None);
        s.move_by(point(px(x), px(y)));
        s.end()
    }
    #[test]
    fn interrupted_navigation_and_dismissal_do_not_commit() {
        use skaera::platform::touch::{Gesture, give};
        for (x, y) in [(-90., 0.), (0., 120.)] {
            let position = point(px(20.), px(30.));
            give(Gesture::Cancel { position }, Default::default(), |event| {
                if let skaera::PlatformInput::ScrollWheel(_) = event {
                    assert_eq!(swipe(x, y), None);
                }
                Default::default()
            });
            assert!(swipe(x, y).is_some());
        }
    }
    #[test]
    fn navigation_is_directional() {
        assert_eq!(swipe(-75., 10.), Some(Swipe::Next));
        assert_eq!(swipe(80., 0.), Some(Swipe::Previous));
        assert_eq!(swipe(70., 80.), None);
        assert_eq!(swipe(0., -120.), None);
        assert_eq!(swipe(0., 120.), Some(Swipe::Dismiss));
        assert_eq!(swipe(6., 1.), None);
    }
    #[test]
    fn zoom_clamps_pan_and_cancels_swipes_even_when_pinched_back_to_fit() {
        let mut s = State {
            half: point(px(120.), px(100.)),
            ..Default::default()
        };
        s.scale(2., Point::default());
        s.begin(None);
        s.move_by(point(px(-200.), px(0.)));
        assert_eq!(s.offset.x, px(-120.));
        assert_eq!(s.end(), None);
        s.begin(None);
        s.move_by(point(px(0.), px(170.)));
        s.scale(0.4, Point::default());
        assert_eq!(s.end(), None);
        assert_eq!(s.offset, Point::default());
    }
}
