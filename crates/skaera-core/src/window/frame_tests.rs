//! A frame drawn while part of the last is in use, and frames that reuse
//! parts of the last.

use crate::{
    self as skaera, Context, InteractiveElement, IntoElement, Modifiers, MouseButton,
    ParentElement, Render, Styled, TestAppContext, Window, div, px,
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
