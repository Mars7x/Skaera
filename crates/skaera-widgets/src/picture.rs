//! Direct manipulation of a fitted picture. Only a drag begun and finished
//! at fit can leave the picture. A pinch cancels any single-finger swipe.
use skaera::{
    App, Div, MouseButton, Pixels, Point, ScrollDelta, TouchPhase, Window, canvas, div, prelude::*,
    px, relative,
};
use std::{cell::RefCell, rc::Rc};

/// Navigation requested by a completed gesture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Swipe {
    Previous,
    Next,
    Dismiss,
}

#[derive(Default)]
struct State {
    immersive: bool,
    tap: Option<skaera::Task<()>>,
    // Zero is the initial fit.
    zoom: f32,
    offset: Point<Pixels>,
    center: Point<Pixels>,
    half: Point<Pixels>,
    drag: Option<Point<Pixels>>,
    mouse: Option<Point<Pixels>>,
    travelled: bool,
}

impl State {
    fn limit(&mut self) {
        let bound = self.half * (self.zoom.max(1.) - 1.);
        self.offset.x = self.offset.x.clamp(-bound.x, bound.x);
        self.offset.y = self.offset.y.clamp(-bound.y, bound.y);
    }
    fn scale(&mut self, scale: f32, at: Point<Pixels>) {
        self.tap = None;
        let old = self.zoom.max(1.);
        self.zoom = (old * scale).clamp(1., 6.);
        self.offset += (self.center + self.offset - at) * (self.zoom / old - 1.);
        self.limit();
        self.drag = None;
        self.mouse = None;
    }
    fn begin(&mut self, mouse: Option<Point<Pixels>>) {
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
        if self.zoom > 1. {
            self.offset += delta;
            self.limit();
        }
    }
    fn end(&mut self) -> Option<Swipe> {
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

/// Keep one per viewer. Reset when changing the picture.
#[derive(Default, Clone)]
pub struct PictureView(Rc<RefCell<State>>);

impl PictureView {
    pub fn zoomed(&self) -> bool {
        self.0.borrow().zoom > 1.
    }
    pub fn reset(&self) {
        *self.0.borrow_mut() = State::default();
    }
    /// Change the media while preserving the user's choice of chrome.
    pub fn change(&self) {
        let immersive = self.immersive();
        *self.0.borrow_mut() = State {
            immersive,
            ..Default::default()
        };
    }
    pub fn immersive(&self) -> bool {
        self.0.borrow().immersive
    }
    pub fn reveal(&self) {
        let mut state = self.0.borrow_mut();
        state.tap = None;
        state.immersive = false;
    }
    pub fn toggle(&self) {
        let mut s = self.0.borrow_mut();
        let center = s.center;
        let scale = if s.zoom > 1. { 0.1 } else { 2. };
        s.scale(scale, center);
    }
    /// The child fills the viewport with its image fitted inside.
    pub fn build(
        &self,
        child: impl IntoElement,
        navigate: impl Fn(Swipe, &mut Window, &mut App) + 'static,
    ) -> Div {
        self.surface(child, navigate, false)
    }
    /// Tapping the surface toggles chrome only after a double tap is ruled out.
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
        let [measure, pinch, wheel, down, moved, up, outside] =
            std::array::from_fn(|_| self.0.clone());
        let s = self.0.borrow();
        let zoom = s.zoom.max(1.);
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
                    |_, changed, window, _| {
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
                            .left(s.offset.x)
                            .top(s.offset.y)
                            .child(child),
                    ),
            )
            .on_pinch(move |e, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
                let mut s = pinch.borrow_mut();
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
            .on_mouse_down(MouseButton::Left, move |e, _, _| {
                down.borrow_mut().begin(Some(e.position))
            })
            .on_mouse_move(move |e, window, _| {
                if !e.dragging() {
                    return;
                }
                let mut s = moved.borrow_mut();
                if let Some(last) = s.mouse {
                    s.mouse = Some(e.position);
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
                let Some(last) = s.mouse else {
                    return;
                };
                s.move_by(e.position - last);
                let action = s.end();
                if e.click_count == 2 && !s.travelled {
                    let scale = if s.zoom > 1. { 0.1 } else { 2. };
                    s.scale(scale, e.position);
                    window.refresh();
                } else if immersive && e.click_count == 1 && !s.travelled {
                    let active = window.is_window_active();
                    let state = Rc::downgrade(&up);
                    s.tap = Some(window.spawn(cx, async move |cx| {
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(280))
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
    use skaera::point;
    fn swipe(x: f32, y: f32) -> Option<Swipe> {
        let mut s = State::default();
        s.begin(None);
        s.move_by(point(px(x), px(y)));
        s.end()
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
