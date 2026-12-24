//! A frame drawn while part of the last is in use, and frames that reuse
//! parts of the last.

use crate::{
    self as skaera, AnyElement, AnyView, App, AppContext as _, AvailableSpace, Bounds, Context,
    Element, ElementId, Entity, FocusHandle, GlobalElementId, InteractiveElement, IntoElement,
    LayoutId, Modifiers, MouseButton, ParentElement, PinchEvent, Pixels, Point, Render, Role,
    StatefulInteractiveElement, StyleRefinement, Styled, TestAppContext, TouchPhase,
    VisualTestContext, Window, div, point, px, size,
};
use std::{cell::RefCell, rc::Rc};

/// A box whose press notes which of its renders made the listener, and
/// draws the window again from inside it.
struct Redraws {
    renders: Rc<RefCell<u32>>,
    heard: Rc<RefCell<Vec<u32>>>,
}

impl Render for Redraws {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        *self.renders.borrow_mut() += 1;
        let render = *self.renders.borrow();
        let heard = self.heard.clone();
        div().size_full().child(
            div()
                .id("box")
                .debug_selector(|| "box".into())
                .size(px(40.))
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    heard.borrow_mut().push(render);
                    window.draw(cx).clear();
                }),
        )
    }
}

#[skaera::test]
fn a_listener_drawing_the_window_keeps_the_new_frames_listeners(cx: &mut TestAppContext) {
    let renders = Rc::new(RefCell::new(0));
    let heard = Rc::new(RefCell::new(Vec::new()));
    let (_, cx) = cx.add_window_view(|_, _| Redraws {
        renders: renders.clone(),
        heard: heard.clone(),
    });
    cx.run_until_parked();
    let at = cx.debug_bounds("box").unwrap().center();
    cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
    let first = heard.borrow()[0];
    let latest = *renders.borrow();
    assert!(latest > first, "drawn from the listener");
    cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
    // The second press reaches the listener the latest frame made, not
    // the first frame's put back over it.
    assert_eq!(*heard.borrow(), [first, latest]);
}

#[test]
fn a_global_element_id_is_a_number_or_two() {
    // Copied for every element with an id, several times a frame.
    assert!(std::mem::size_of::<GlobalElementId>() <= 16);
    let root = GlobalElementId::default();
    let a = root.child(&ElementId::from("a"));
    assert_eq!(a, root.child(&ElementId::from("a")));
    assert_ne!(a, root.child(&ElementId::from("b")));
    assert_ne!(a.child(&ElementId::from("b")), root.child(&ElementId::from("b")));
}

/// A button with a name, a focus handle and a screen reader's click.
fn button(name: &'static str, focus: &FocusHandle, clicks: Rc<RefCell<u32>>) -> AnyElement {
    div()
        .id(name)
        .role(Role::Button)
        .aria_label(name)
        .track_focus(focus)
        .size(px(20.))
        .on_a11y_action(accesskit::Action::Click, move |_, _, _| {
            *clicks.borrow_mut() += 1;
        })
        .into_any_element()
}

/// A view drawn from its cache while it doesn't change.
struct Inner {
    renders: Rc<RefCell<u32>>,
    clicks: Rc<RefCell<u32>>,
    focus: FocusHandle,
}

impl Render for Inner {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        *self.renders.borrow_mut() += 1;
        div()
            .size_full()
            .child(button("cached", &self.focus, self.clicks.clone()))
    }
}

struct Outer {
    inner: Entity<Inner>,
}

impl Render for Outer {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let mut style = StyleRefinement::default();
        style.size.width = Some(px(100.).into());
        style.size.height = Some(px(100.).into());
        div()
            .size_full()
            .child(AnyView::from(self.inner.clone()).cached(style))
    }
}

fn labels(cx: &mut VisualTestContext) -> Vec<String> {
    let mut labels: Vec<String> = cx
        .a11y_tree()
        .iter()
        .filter_map(|node| node.label().map(str::to_owned))
        .collect();
    labels.sort();
    labels
}

fn focused_label(cx: &mut VisualTestContext) -> Option<String> {
    cx.a11y_focused()
        .and_then(|node| node.label().map(str::to_owned))
}

#[skaera::test]
fn a_cached_views_a11y_nodes_stay_when_its_drawn_from_its_cache(cx: &mut TestAppContext) {
    let renders = Rc::new(RefCell::new(0));
    let clicks = Rc::new(RefCell::new(0));
    let (outer, cx) = cx.add_window_view(|_, cx| {
        let inner = cx.new(|cx| Inner {
            renders: renders.clone(),
            clicks: clicks.clone(),
            focus: cx.focus_handle(),
        });
        Outer { inner }
    });
    cx.run_until_parked();
    assert_eq!(labels(cx), ["cached"]);

    // Focus on its button, then the outer view draws again and the inner
    // from its cache.
    let focus = outer.read_with(cx, |outer, cx| outer.inner.read(cx).focus.clone());
    cx.update(|window, cx| {
        window.focus(&focus);
        window.draw(cx).clear();
    });
    let drawn = *renders.borrow();
    outer.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    outer.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    assert_eq!(*renders.borrow(), drawn, "drawn from its cache");
    assert_eq!(labels(cx), ["cached"]);
    assert_eq!(focused_label(cx).as_deref(), Some("cached"));

    // A screen reader's click still reaches it, and its focus action.
    let id = cx
        .a11y_tree_with_ids()
        .into_iter()
        .find(|(_, node)| node.label() == Some("cached"))
        .map(|(id, _)| id)
        .unwrap();
    cx.update(|window, cx| {
        window.blur();
        for action in [accesskit::Action::Click, accesskit::Action::Focus] {
            window.handle_a11y_action(
                accesskit::ActionRequest {
                    action,
                    target_tree: accesskit::TreeId::ROOT,
                    target_node: id,
                    data: None,
                },
                cx,
            );
        }
        assert!(focus.is_focused(window));
    });
    assert_eq!(*clicks.borrow(), 1);
}

/// Prepaints a button, undoes it as a list does to scroll, and prepaints
/// it again.
struct Retried {
    focus: FocusHandle,
}

impl IntoElement for Retried {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

impl Element for Retried {
    type RequestLayoutState = ();
    type PrepaintState = AnyElement;
    fn id(&self) -> Option<ElementId> {
        None
    }
    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (window.request_layout(Default::default(), None, cx), ())
    }
    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let space = size(AvailableSpace::MinContent, AvailableSpace::MinContent);
        let _ = window.transact(|window| {
            let mut first = button("retried", &self.focus, Rc::default());
            first.layout_as_root(space, window, cx);
            first.prepaint_at(bounds.origin, window, cx);
            Err::<(), ()>(())
        });
        let mut second = button("retried", &self.focus, Rc::default());
        second.layout_as_root(space, window, cx);
        second.prepaint_at(bounds.origin, window, cx);
        second
    }
    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        second: &mut AnyElement,
        window: &mut Window,
        cx: &mut App,
    ) {
        second.paint(window, cx);
    }
}

struct RetriedView(FocusHandle);

impl Render for RetriedView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(Retried {
            focus: self.0.clone(),
        })
    }
}

#[skaera::test]
fn a_prepaint_undone_leaves_no_a11y_nodes(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(|_, cx| RetriedView(cx.focus_handle()));
    cx.run_until_parked();
    // Focused, so the undone prepaint set the tree's focus too.
    let focus = view.read_with(cx, |view, _| view.0.clone());
    cx.update(|window, _| window.focus(&focus));
    view.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    assert_eq!(labels(cx), ["retried"]);
    assert_eq!(focused_label(cx).as_deref(), Some("retried"));
}

skaera::actions!(frame_tests, [CloseWindow]);

/// A window whose own shortcut sits on its outermost element, with a button
/// inside that goes away when pressed, as Cubby's Play turns into Stop.
struct Shortcuts {
    root: FocusHandle,
    button: FocusHandle,
    button_shown: bool,
    closed: Rc<RefCell<u32>>,
}

impl Render for Shortcuts {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let closed = self.closed.clone();
        div()
            .key_context("Shortcuts")
            .track_focus(&self.root)
            .size_full()
            .on_action(cx.listener(move |_, _: &CloseWindow, _, _| *closed.borrow_mut() += 1))
            .children(
                self.button_shown
                    .then(|| div().track_focus(&self.button).size(px(40.))),
            )
    }
}

#[skaera::test]
fn the_windows_shortcuts_work_after_the_focused_element_is_gone(cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.bind_keys([crate::KeyBinding::new(
            "ctrl-q",
            CloseWindow,
            Some("Shortcuts"),
        )])
    });
    let closed = Rc::new(RefCell::new(0));
    let (view, cx) = cx.add_window_view(|window, cx| {
        let view = Shortcuts {
            root: cx.focus_handle(),
            button: cx.focus_handle(),
            button_shown: true,
            closed: closed.clone(),
        };
        window.focus(&view.button);
        view
    });
    cx.run_until_parked();
    view.update(cx, |view, cx| {
        view.button_shown = false;
        cx.notify();
    });
    cx.run_until_parked();
    // The focus is still the button's, which isn't drawn: Ctrl+Q goes to
    // the element around it, not to the root view's node outside the
    // window's key context, where it reached nothing until a click.
    cx.simulate_keystrokes("ctrl-q");
    assert_eq!(*closed.borrow(), 1);
}

/// A box a fraction into a pixel is drawn with both edges on whole ones,
/// alike on either side; a hairline keeps its pixel.
#[test]
fn a_box_is_drawn_on_whole_pixels() {
    use crate::{ScaledPixels, point, size};
    let at = |x: f32, y: f32, w: f32, h: f32| crate::Bounds {
        origin: point(ScaledPixels(x), ScaledPixels(y)),
        size: size(ScaledPixels(w), ScaledPixels(h)),
    };
    assert_eq!(
        super::snap_to_pixels(at(9.6, 12.3, 97.4, 39.5)),
        at(10., 12., 97., 40.)
    );
    assert_eq!(
        super::snap_to_pixels(at(4.4, 0., 0.3, 8.)),
        at(4., 0., 1., 8.)
    );
    assert_eq!(super::snap_to_pixels(at(3., 3., 0., 0.)), at(3., 3., 0., 0.));
}

/// Two boxes side by side, the left one zoomed by pinches.
struct Zooms {
    heard: Rc<RefCell<Vec<(TouchPhase, f32)>>>,
    behind: Rc<RefCell<u32>>,
}

impl Render for Zooms {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let (heard, behind) = (self.heard.clone(), self.behind.clone());
        div()
            .size_full()
            .flex()
            .child(
                div()
                    .size(px(40.))
                    .on_pinch(move |_, _, _| *behind.borrow_mut() += 1)
                    .child(div().size_full().on_pinch(move |event, _, _| {
                        heard.borrow_mut().push((event.phase, event.scale));
                    })),
            )
            .child(div().size(px(40.)))
    }
}

#[skaera::test]
fn a_pinch_stays_with_what_it_began_on(cx: &mut TestAppContext) {
    let heard = Rc::new(RefCell::new(Vec::new()));
    let behind = Rc::new(RefCell::new(0));
    let (_, cx) = cx.add_window_view(|_, _| Zooms {
        heard: heard.clone(),
        behind: behind.clone(),
    });
    // Whether it was taken, which is what lets two fingers on a touchscreen pinch.
    let mut pinch = |x, scale, phase| {
        let event = PinchEvent {
            position: point(px(x), px(20.)),
            scale,
            delta: Point::default(),
            phase,
            modifiers: Modifiers::default(),
        };
        cx.update(|window, cx| {
            let event = crate::PlatformInput::Pinch(event);
            window.dispatch_event(event, cx).default_prevented
        })
    };
    assert!(pinch(20., 1., TouchPhase::Started));
    // The fingers go over the other box.
    assert!(pinch(60., 1.5, TouchPhase::Moved));
    assert!(pinch(60., 1., TouchPhase::Ended));
    let whole = [
        (TouchPhase::Started, 1.),
        (TouchPhase::Moved, 1.5),
        (TouchPhase::Ended, 1.),
    ];
    assert_eq!(*heard.borrow(), whole);
    // Begun on the other, it's nobody's, wherever it goes.
    assert!(!pinch(60., 1., TouchPhase::Started));
    assert!(!pinch(20., 1.5, TouchPhase::Moved));
    assert_eq!(*heard.borrow(), whole);
    // What's in front has it alone.
    assert_eq!(*behind.borrow(), 0);
}
