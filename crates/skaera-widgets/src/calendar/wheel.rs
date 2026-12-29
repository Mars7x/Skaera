//! A wheel of rows, one of them chosen: what times, months and years are turned to on.

use crate::focus::Ring;
use crate::navigation::PagerState;
use crate::style::{Style, radius, space, text};
use skaera::prelude::*;
use skaera::{
    AccessibleAction, App, Axis, Div, FocusDirection, FontWeight, Haptic, Role, SharedString, Stateful,
    Window, div, px,
};
use std::rc::Rc;

/// How far a finger goes for each row, which is how tall the one in the middle is.
pub(super) const ROW: f32 = 36.;
/// How far round the wheel each row is from the next, in radians: it's this that makes it
/// look round.
const TURN: f32 = 0.42;
/// How many rows show either side of the middle one.
const BESIDE: i32 = 3;
/// How much smaller the letters are at the wheel's edge.
const SMALLER: f32 = 0.3;

/// One wheel, among others [side by side](side_by_side).
pub(super) struct Wheel<'a> {
    pub id: SharedString,
    pub label: &'static str,
    pub state: &'a PagerState,
    /// How many rows there are before and after the one chosen; `None` goes on without end.
    pub back: Option<usize>,
    pub on: Option<usize>,
    pub width: f32,
    /// What the row so many on from the one chosen says.
    pub words: &'a dyn Fn(i32) -> SharedString,
    /// What turning it on by so many rows does.
    pub turn: Rc<dyn Fn(i32, &mut Window, &mut App)>,
    pub ring: Option<&'a Ring>,
}

impl Wheel<'_> {
    pub fn build(self, style: &Style, cx: &App) -> Stateful<Div> {
        let (state, back, on) = (self.state, self.back, self.on);
        let row = row();
        state.ends(back, on);
        let has = move |at: i32| {
            let end = if at < 0 { back } else { on };
            end.is_none_or(|end| at.unsigned_abs() as usize <= end)
        };
        let offset = state.offset();
        let turned = self.turn.clone();
        let swipes = state.listen(
            Axis::Vertical,
            move |_| row,
            move |&by, window, cx| turned(by, window, cx),
        );
        // By a tap or a key: it slides there.
        let (slides, turn) = (state.clone(), self.turn);
        let go = move |by: i32, window: &mut Window, cx: &mut App| {
            window.haptic(Haptic::Tick);
            slides.slide_through(by);
            turn(by, window, cx);
        };
        let (keys, up, down, selector) = (go.clone(), go.clone(), go.clone(), self.id.clone());
        let near = offset.round() as i32;
        let rows = (near - BESIDE..=near + BESIDE).filter(|at| has(*at)).map(|at| {
            let round = (at as f32 - offset) * TURN;
            let facing = round.cos().max(0.);
            // In quarters of a point, to make no more sizes of its letters than show.
            let size = f32::from(text::TITLE_4.px()) * (1. - SMALLER * (1. - facing));
            let size = (size * 4.).round() / 4.;
            let go = go.clone();
            let pulled = state.clone();
            let chosen = (at as f32 - offset).abs() < 0.5;
            div()
                .id(("row", at.rem_euclid(1 << 16) as usize))
                .absolute()
                .left_0()
                .right_0()
                .top(px(row_top(row, round)))
                .h(px(row))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(size))
                .font_weight(FontWeight::MEDIUM)
                .text_color(if chosen { style.text } else { style.muted })
                // Fainter the further round, and gone at the edge.
                .opacity(facing.powi(2))
                .child((self.words)(at))
                .when(at != 0, |element| {
                    element.on_click(move |_, window, cx| {
                        if !pulled.was_pulled() {
                            go(at, window, cx)
                        }
                    })
                })
        });
        let element = div()
            .id(self.id.clone())
            .debug_selector(move || selector.to_string())
            .relative()
            .flex_none()
            .w(px(self.width * text::scale().max(1.)))
            .h_full()
            .overflow_hidden()
            .tab_index(0)
            .role(Role::SpinButton)
            .aria_label(self.label)
            .aria_value((self.words)(0))
            .on_a11y_action(AccessibleAction::Increment, move |_, window, cx| {
                if has(1) {
                    up(1, window, cx)
                }
            })
            .on_a11y_action(AccessibleAction::Decrement, move |_, window, cx| {
                if has(-1) {
                    down(-1, window, cx)
                }
            })
            .on_key_down(move |event, window, cx| {
                let key = event.keystroke.key.as_str();
                let by = match key {
                    "up" => -1,
                    "down" => 1,
                    _ => return,
                };
                cx.stop_propagation();
                match has(by) {
                    true => keys(by, window, cx),
                    false => {
                        if let Some(direction) = FocusDirection::from_key(key) {
                            window.stop_focus(direction);
                        }
                    }
                }
            })
            .child(swipes)
            .child(state.pulled_by_mouse(Axis::Vertical))
            .children(rows);
        match self.ring {
            Some(ring) => ring.control(element, self.id.into(), radius::CONTROL, cx),
            None => element,
        }
    }
}

/// What wheels are put in, with a band across them: what's chosen is what's in it.
pub(super) fn side_by_side(style: &Style) -> Div {
    let row = row();
    div()
        .relative()
        .w_full()
        .h(px(middle(row) * 2.))
        .flex()
        .justify_center()
        .gap(px(space::XS))
        .child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .top(px(middle(row) - row / 2.))
                .h(px(row))
                .rounded(px(radius::CONTROL))
                .bg(style.hover),
        )
}

fn row() -> f32 {
    ROW * text::scale().max(1.)
}

/// A label's centre travels one radius. Leave the rest of the row
/// inside the clip too, including between stops and at large text sizes.
fn middle(row: f32) -> f32 {
    row / TURN + row / 2.
}

fn row_top(row: f32, angle: f32) -> f32 {
    middle(row) + row / TURN * angle.sin() - row / 2.
}

#[test]
fn fading_rows_fit_at_both_edges_throughout_a_turn() {
    for row in [ROW, ROW * 1.25, ROW * 2.] {
        for step in -350..=350 {
            let top = row_top(row, step as f32 * TURN / 100.);
            assert!(top >= 0. && top + row <= middle(row) * 2.);
        }
        assert!((row_top(row, 0.) + row / 2. - middle(row)).abs() < 0.001);
    }
}
