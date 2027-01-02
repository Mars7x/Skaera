//! Rows a person puts in the order they want, in a
//! [`super::PreferencesGroup`].
//!
//! A row follows the pointer as it's dragged, its highlight long with its
//! speed, and the others move aside. Let go, it springs into its place, and
//! Escape puts it back where it was. Alt with Up or Down moves the one with the
//! focus. New ones fade in as the rest make room.

use super::CARD_PADDING;
use super::rows::{LIT_GAP, LIT_INSET, LIT_RADIUS};
use crate::icons::icon;
use crate::motion::{self, Fade, Glide, Spring};
use crate::style::Style;
use skaera::prelude::*;
use skaera::{
    AnyElement, App, Context, DragMoveEvent, Entity, Haptic, Pixels, Role, SharedString, Subscription,
    Window, canvas, div, px,
};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Instant;

type Move = Rc<dyn Fn(&(usize, usize), &mut Window, &mut App) + 'static>;

/// The line between two rows.
const LINE: f32 = 1.;

/// What a row that can be moved has before its title: put it first
/// ([`super::ActionRow::prefix`]).
pub fn row_grip(style: &Style) -> impl IntoElement {
    icon("grip", 16.).text_color(style.muted)
}

/// A row being dragged: whose it is, and which.
#[derive(Clone, PartialEq, Eq)]
struct DraggedRow {
    of: SharedString,
    name: SharedString,
}

/// The row itself follows the pointer, so nothing else does.
struct Nothing;

impl Render for Nothing {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

/// The row that was picked up, till it has come to rest again.
struct Held {
    name: SharedString,
    /// How far down the row it's held.
    grabbed: f32,
    pointer: f32,
    /// Let go, and on its way to its place.
    loose: bool,
    /// Escape was pressed: that's the place it was picked up from.
    back: bool,
    /// Hears Escape before the page does, while it's held.
    escape: Option<Subscription>,
    /// Where it was last, how fast it moved and when that was.
    at: f32,
    speed: f32,
    seen: Instant,
    /// How far its highlight trails behind it.
    stretch: Glide,
    /// How much the highlight gives as it lands.
    squash: Glide,
    /// How large it is: a little smaller while it's held.
    size: Glide,
    lit: Fade,
    /// Which place it has among the others.
    place: Option<usize>,
}

impl Held {
    fn new(name: SharedString, at: f32, grabbed: f32, pointer: f32) -> Self {
        Held {
            name,
            grabbed,
            pointer,
            loose: false,
            back: false,
            escape: None,
            at,
            speed: 0.,
            seen: motion::now(),
            stretch: Glide::on(0., Spring::lively(39.)),
            squash: Glide::on(0., Spring::lively(24.)),
            size: Glide::on(1., Spring::lively(25.)),
            lit: Fade::new(motion::QUICK, 1.),
            place: None,
        }
    }

    /// Follows the pointer to `at`.
    fn follow(&mut self, at: f32, now: Instant) {
        let past = now.saturating_duration_since(self.seen).as_secs_f32();
        if past > 0. {
            // The pointer comes in steps: smoothed over a few frames.
            let speed = (at - self.at) / past;
            let share = 1. - (-past * 25.).exp();
            self.speed += (speed.clamp(-FASTEST, FASTEST) - self.speed) * share;
            (self.at, self.seen) = (at, now);
        }
    }
}

/// How the rows make room, and the one let go lands.
const HOP: Spring = Spring::lively(18.);
/// What a held row shrinks to.
const SUNK: f32 = 0.985;
/// How fast a row can be, for its highlight, in points a second.
const FASTEST: f32 = 1600.;
/// How far the highlight trails for each point a second, and at most.
const TRAIL: f32 = 0.03;
const LONGEST: f32 = 22.;
/// How far past the first and the last place a row can be held.
const SLACK: f32 = 4.;
/// How small a new row comes in from.
const NEW_FROM: f32 = 0.94;

fn hop(at: f32) -> Glide {
    Glide::on(at, HOP)
}

/// Where the rows are, from the top of the first.
#[derive(Default)]
struct Kept {
    top: f32,
    heights: HashMap<SharedString, f32>,
    /// How they're ordered in what was drawn last.
    names: Vec<SharedString>,
    rows: HashMap<SharedString, Glide>,
    /// How high they are together, while rows come and go.
    whole: Option<Glide>,
    /// Those that have just come.
    new: HashMap<SharedString, Fade>,
    held: Option<Held>,
    moving: bool,
}

/// Where each of `order` starts, by how high they are.
fn tops(order: &[SharedString], heights: &HashMap<SharedString, f32>) -> Vec<f32> {
    let mut top = 0.;
    let each = order.iter().map(|name| {
        let at = top;
        top += heights.get(name).copied().unwrap_or(0.) + LINE;
        at
    });
    each.collect()
}

/// Which place a row held with its top at `at` has among the `others`: past
/// one once it covers half of it.
fn place(at: f32, others: &[SharedString], heights: &HashMap<SharedString, f32>) -> usize {
    let tops = tops(others, heights);
    let half = |name| heights.get(name).copied().unwrap_or(0.) / 2.;
    let past = others.iter().zip(tops).filter(|(name, top)| top + half(*name) < at);
    past.count()
}

/// Rows to put in order: `OrderedRows::new(id).row(name, label, row)
/// .on_move(..)`, then into a group as one ([`super::PreferencesGroup::row`]).
/// The app has the order, and changes it as it's told of a move.
pub struct OrderedRows {
    id: SharedString,
    rows: Vec<(SharedString, SharedString, AnyElement)>,
    on_move: Option<Move>,
}

impl OrderedRows {
    pub fn new(id: impl Into<SharedString>) -> Self {
        OrderedRows {
            id: id.into(),
            rows: Vec::new(),
            on_move: None,
        }
    }

    /// One more: `name` is its own, whatever its place, and `label` what a
    /// screen reader says.
    pub fn row(
        mut self,
        name: impl Into<SharedString>,
        label: impl Into<SharedString>,
        row: impl IntoElement,
    ) -> Self {
        self.rows.push((name.into(), label.into(), row.into_any_element()));
        self
    }

    /// What moving a row does: given which it was and where it goes, once
    /// it's out. The app's own order is to be that when it returns. Without
    /// this they stay where they are.
    pub fn on_move(
        mut self,
        handler: impl Fn(&(usize, usize), &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_move = Some(Rc::new(handler));
        self
    }

    /// The rows drawn in `style`.
    pub fn build(
        self,
        style: &Style,
        window: &mut Window,
        cx: &mut App,
    ) -> impl IntoElement + use<> {
        let OrderedRows { id, rows, on_move } = self;
        let state = window.use_keyed_state(id.clone(), cx, |_, _| Kept::default());
        let names: Vec<SharedString> = rows.iter().map(|(name, ..)| name.clone()).collect();
        let now = state.update(cx, |kept, cx| kept.step(&names, cx));
        // Let go, it's the app's to move, and springs the rest of the way.
        if let (Some(moved), Some(act)) = (now.moved, on_move.clone()) {
            window.defer(cx, move |window, cx| act(&moved, window, cx));
        }
        if now.passed {
            window.haptic(Haptic::Tick);
        }
        let (moving, count) = (now.moving, rows.len());
        let lines = now.lines.iter().map(|top| {
            div()
                .absolute()
                .left_0()
                .right_0()
                .top(px(*top))
                .h(px(LINE))
                .bg(style.card_rule())
        });
        let lines: Vec<_> = lines.collect();
        let mut over = None;
        let each: Vec<AnyElement> = rows
            .into_iter()
            .enumerate()
            .map(|(index, (name, label, row))| {
                let held = now.held.as_ref().filter(|held| held.name == name);
                let new = now.new.get(index).copied().flatten();
                let shift = now.shifts.get(index).copied().unwrap_or(0.);
                let measure = {
                    let (state, name) = (state.clone(), name.clone());
                    canvas(
                        move |bounds, _, cx| {
                            state.update(cx, |kept, _| {
                                kept.heights.insert(name, bounds.size.height.into());
                            });
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .inset_0()
                };
                let row = div()
                    .id(SharedString::from(format!("{id}-{name}")))
                    .role(Role::ListItem)
                    .aria_label(label)
                    .aria_position_in_set(index + 1)
                    .aria_size_of_set(count)
                    .relative()
                    .when_some(held, |row, held| row.child(held.highlight(style)))
                    .child(measure)
                    .child(row)
                    .when_some(on_move.clone(), |row, act| {
                        let pressed = (state.clone(), name.clone());
                        let dragged = DraggedRow {
                            of: id.clone(),
                            name: name.clone(),
                        };
                        let state = state.clone();
                        row.aria_keyboard_shortcut("Alt+Up Alt+Down")
                            .on_key_down(move |event, window, cx| {
                                let modifiers = event.keystroke.modifiers;
                                if !modifiers.alt || modifiers.number_of_modifiers() != 1 {
                                    return;
                                }
                                let to = match event.keystroke.key.as_str() {
                                    "up" => index.checked_sub(1),
                                    "down" => Some(index + 1).filter(|to| *to < count),
                                    _ => return,
                                };
                                cx.stop_propagation();
                                if let Some(to) = to {
                                    let (state, name) = &pressed;
                                    state.update(cx, |kept, cx| kept.hand_on(name, cx));
                                    act(&(index, to), window, cx);
                                }
                            })
                            .on_drag(dragged, move |dragged, grabbed, window, cx| {
                                state.update(cx, |kept, cx| {
                                    let pointer: f32 = window.mouse_position().y.into();
                                    let grabbed: f32 = grabbed.y.into();
                                    let at = pointer - grabbed - kept.top;
                                    let name = dragged.name.clone();
                                    let mut held = Held::new(name, at, grabbed, pointer);
                                    held.escape = Some(back_on_escape(cx));
                                    kept.held = Some(held);
                                    cx.notify();
                                });
                                cx.new(|_| Nothing)
                            })
                    });
                if let Some(held) = held {
                    over = Some(
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .top(px(held.at))
                            .child(motion::layer(row.occlude()).scaled(held.size).unlit(held.whole)),
                    );
                    return div()
                        .flex_none()
                        .h(px(held.height + if index > 0 { LINE } else { 0. }))
                        .into_any_element();
                }
                let row = match new {
                    Some(come) => motion::layer(row)
                        .opacity(come)
                        .scaled(NEW_FROM + (1. - NEW_FROM) * come)
                        .into_any_element(),
                    None => row.into_any_element(),
                };
                // At rest the line is the row's own. As they move, the lines
                // stay between the places.
                div()
                    .when(index > 0 && !moving, |row| {
                        row.border_t_1().border_color(style.card_rule())
                    })
                    .when(index > 0 && moving, |row| row.pt(px(LINE)))
                    .when(shift != 0., |row| row.relative().top(px(shift)))
                    .child(row)
                    .into_any_element()
            })
            .collect();
        let drive = {
            let state = state.clone();
            canvas(
                move |bounds, window, cx| {
                    state.update(cx, |kept, _| kept.top = bounds.top().into());
                    if moving {
                        motion::next_frame(window);
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0()
        };
        let of = id.clone();
        div()
            .id(id)
            .relative()
            .flex()
            .flex_col()
            .when_some(now.whole, |rows, high| rows.h(px(high)))
            .child(drive)
            .children(lines)
            .children(each)
            .children(over)
            .when(on_move.is_some(), |rows| {
                rows.on_drag_move(move |event: &DragMoveEvent<DraggedRow>, _, cx| {
                    if event.drag(cx).of == of {
                        follow(&state, event.event.position.y, cx);
                    }
                })
            })
    }
}

/// Escape puts the row in hand back, and does nothing else.
fn back_on_escape(cx: &mut Context<Kept>) -> Subscription {
    let state = cx.weak_entity();
    cx.intercept_keystrokes(move |event, window, cx| {
        let key = &event.keystroke;
        if key.key != "escape" || key.modifiers.modified() {
            return;
        }
        let back = state.update(cx, |kept, cx| {
            let held = kept.held.as_mut().filter(|held| !held.loose);
            held.map(|held| held.back = true).map(|()| cx.notify()).is_some()
        });
        if back.unwrap_or(false) {
            cx.stop_active_drag(window);
            cx.stop_propagation();
        }
    })
}

fn follow(state: &Entity<Kept>, pointer: Pixels, cx: &mut App) {
    state.update(cx, |kept, cx| {
        if let Some(held) = &mut kept.held {
            held.pointer = pointer.into();
            cx.notify();
        }
    });
}

/// How a frame is to be drawn.
#[derive(Default)]
struct Now {
    moving: bool,
    /// How far each is from where it's laid out.
    shifts: Vec<f32>,
    lines: Vec<f32>,
    /// How far each has come in, if it's new.
    new: Vec<Option<f32>>,
    /// How high they are together, if that's changing.
    whole: Option<f32>,
    held: Option<Lifted>,
    /// It was let go in another place: which it was, and which it's to be.
    moved: Option<(usize, usize)>,
    /// The one held has just gone to another place.
    passed: bool,
}

/// How the row that's held, or was till now, is to be drawn.
struct Lifted {
    name: SharedString,
    at: f32,
    height: f32,
    size: f32,
    stretch: f32,
    squash: f32,
    lit: f32,
    /// Lit as a whole still, rather than as it is where it's going.
    whole: bool,
}

impl Lifted {
    /// What's behind its words: long with its speed, and giving a little as
    /// it lands. The words stay as they are.
    fn highlight(&self, style: &Style) -> impl IntoElement + use<> {
        let give = self.squash / 2.;
        let narrow = self.stretch.abs() * 0.28;
        let side = LIT_INSET - CARD_PADDING + narrow - give;
        div()
            .absolute()
            .top(px(LIT_GAP - self.stretch.max(0.) + give))
            .bottom(px(LIT_GAP + self.stretch.min(0.) + give))
            .left(px(side))
            .right(px(side))
            .rounded(px(LIT_RADIUS))
            .overflow_hidden()
            .opacity(self.lit)
            .bg(style.card)
            .child(
                div()
                    .size_full()
                    .rounded(px(LIT_RADIUS))
                    .bg(style.on(style.card).selected),
            )
    }
}

impl Kept {
    /// The keyboard moves `name`: it goes over the others as one let go does.
    fn hand_on(&mut self, name: &SharedString, cx: &App) {
        let laid = tops(&self.names, &self.heights);
        let at = self.names.iter().position(|one| one == name);
        let Some(at) = at.map(|at| laid[at]).filter(|_| motion::animate(cx)) else {
            return;
        };
        let at = match self.rows.get_mut(name) {
            Some(row) => row.sample(motion::now()).0,
            None => at,
        };
        // Moved again on its way, it goes on as it is.
        if self.held.as_ref().is_none_or(|held| held.name != *name) {
            self.held = Some(Held::new(name.clone(), at, 0., 0.));
        }
        if let Some(held) = &mut self.held {
            held.loose = true;
            held.lit.retarget(1.);
        }
    }

    fn step(&mut self, names: &[SharedString], cx: &App) -> Now {
        let (time, now_moves) = (motion::now(), motion::animate(cx));
        let changed = self.names != names;
        let was = std::mem::replace(&mut self.names, names.to_vec());
        if self.heights.is_empty() {
            return Now::default();
        }
        // Where they were, for those that haven't moved yet.
        for (name, top) in was.iter().zip(tops(&was, &self.heights)) {
            self.rows.entry(name.clone()).or_insert_with(|| hop(top));
        }
        let high = |names: &[SharedString], heights: &HashMap<SharedString, f32>| {
            let last = tops(names, heights).last().copied().unwrap_or(0.);
            last + names.last().and_then(|name| heights.get(name)).copied().unwrap_or(0.)
        };
        let before = high(&was, &self.heights);
        let usual = self.heights.values().sum::<f32>() / self.heights.len() as f32;
        self.heights.retain(|name, _| names.contains(name));
        self.rows.retain(|name, _| names.contains(name));
        self.new.retain(|name, _| names.contains(name));
        self.held.take_if(|held| !names.contains(&held.name));
        for name in names.iter().filter(|name| !was.contains(name)) {
            // As high as the others, till it's measured.
            self.heights.insert(name.clone(), usual);
            if now_moves {
                let mut come = Fade::new(motion::MOVE, 0.);
                come.retarget(1.);
                self.new.insert(name.clone(), come);
            }
        }
        let laid = tops(names, &self.heights);
        let after = high(names, &self.heights);
        let mut order = names.to_vec();
        let (mut moved, mut passed) = (None, false);
        if let Some(held) = &mut self.held
            && !held.loose
            && let Some(from) = names.iter().position(|name| *name == held.name)
        {
            let last = after - self.heights[&held.name];
            let at = (held.pointer - held.grabbed - self.top).clamp(-SLACK, last + SLACK);
            held.follow(at, time);
            held.size.head_for(SUNK, now_moves);
            let name = order.remove(from);
            let to = if held.back { from } else { place(at, &order, &self.heights) };
            passed = held.place.replace(to).is_some_and(|last| last != to);
            order.insert(to, name.clone());
            let row = self.rows.entry(name).or_insert_with(|| hop(at));
            row.carry(at, if now_moves { held.speed } else { 0. });
            if held.back || !cx.is_dragging::<DraggedRow>() {
                moved = (from != to).then_some((from, to));
                held.loose = true;
                held.escape = None;
                held.size.head_for(1., now_moves);
                if now_moves {
                    held.squash.carry(0., (60. + held.speed.abs() / 4.).min(260.));
                }
            }
        }
        let targets = tops(&order, &self.heights);
        // Only their order moves them: rows as wide as the window follow it
        // at once.
        let glides = now_moves && (changed || self.moving || self.held.is_some());
        let in_hand = self.held.as_ref().filter(|held| !held.loose).map(|held| held.name.clone());
        let mut moving = in_hand.is_some() || moved.is_some();
        for (name, to) in order.iter().zip(&targets) {
            let row = self.rows.entry(name.clone()).or_insert_with(|| hop(*to));
            if in_hand.as_ref() != Some(name) {
                row.head_for(*to, glides);
            }
        }
        let mut places = Vec::new();
        for (name, laid) in names.iter().zip(&laid) {
            let row = self.rows.get_mut(name).expect("each has one by now");
            let (at, still) = match in_hand.as_ref() == Some(name) {
                true => (self.held.as_ref().map_or(*laid, |held| held.at), true),
                false => row.sample(time),
            };
            moving |= still;
            places.push(at);
        }
        let shifts = places.iter().zip(&laid).map(|(at, laid)| at - laid).collect();
        let held = self.lifted(names, &places, now_moves, time);
        moving |= held.is_some();
        let mut new = Vec::new();
        for name in names {
            let come = self.new.get(name).map(Fade::sample);
            if let Some((_, false)) = come {
                self.new.remove(name);
            }
            moving |= come.is_some();
            new.push(come.map(|(come, _)| come));
        }
        if changed && before != after {
            self.whole.get_or_insert_with(|| hop(before));
        }
        let mut whole = None;
        if let Some(glide) = &mut self.whole {
            glide.head_for(after, now_moves);
            let (high, still) = glide.sample(time);
            match still {
                true => whole = Some(high),
                false => self.whole = None,
            }
            moving |= still;
        }
        self.moving = moving;
        let lines = targets.iter().skip(1).map(|top| top - LINE);
        let lines = lines.filter(|top| whole.is_none_or(|high| *top < high));
        Now {
            moving,
            shifts,
            lines: if moving { lines.collect() } else { Vec::new() },
            new,
            whole,
            held,
            moved,
            passed,
        }
    }

    /// The row that's held or landing, at its place among `places`. It's one
    /// of the others again once it has come to rest.
    fn lifted(
        &mut self,
        names: &[SharedString],
        places: &[f32],
        animate: bool,
        time: Instant,
    ) -> Option<Lifted> {
        let held = self.held.as_mut()?;
        let at = places[names.iter().position(|name| *name == held.name)?];
        let row = self.rows.get(&held.name)?;
        if held.loose {
            held.speed = row.speed();
            // Its highlight goes once it's all but there.
            if (at - row.target()).abs() < 0.5 && held.speed.abs() < 10. {
                held.lit.head_for(0., animate);
            }
        }
        let trail = (held.speed * TRAIL).clamp(-LONGEST, LONGEST);
        held.stretch.head_for(if animate { trail } else { 0. }, animate);
        let (lit, fading) = held.lit.sample();
        let lifted = Lifted {
            name: held.name.clone(),
            at,
            height: self.heights[&held.name],
            size: held.size.sample(time).0,
            stretch: held.stretch.sample(time).0,
            squash: held.squash.sample(time).0,
            lit,
            whole: held.lit.to() == 1.,
        };
        if held.loose && !fading && held.lit.to() == 0. {
            self.held = None;
            return None;
        }
        Some(lifted)
    }
}
