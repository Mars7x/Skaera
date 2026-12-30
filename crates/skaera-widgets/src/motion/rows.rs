//! Rows that come and go in a form or a dialog: a new one opens as tall as it is, and the
//! room of one that has gone closes. What they're in grows and shrinks with them.

use super::{Glide, Room, animate, moving_frame, now};
use crate::pixels;
use skaera::prelude::*;
use skaera::{AnyElement, App, ElementId, Window, canvas, div, px};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

struct Row {
    id: ElementId,
    /// How tall it is when it's all there, as last drawn.
    height: Rc<Cell<f32>>,
    /// How much of that it has, 0 to 1.
    open: Glide,
    /// When it went, if it has.
    gone: Option<Instant>,
}

/// Rows one under the other, each by an `id` of its own among them. One that wasn't there
/// the last time they were drawn opens, and one that no longer is leaves its room to close.
/// Drawn first, or with animations off, they simply are there.
#[derive(IntoElement)]
pub struct OpeningRows {
    id: ElementId,
    gap: f32,
    rows: Vec<(ElementId, AnyElement)>,
    room: Option<Room>,
}

impl OpeningRows {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            gap: 0.,
            rows: Vec::new(),
            room: None,
        }
    }

    /// The room between one and the next, which opens and closes with them.
    pub fn gap(mut self, gap: f32) -> Self {
        self.gap = gap;
        self
    }

    /// Tells what's under them how much more there'll be for it ([`super::steady`]).
    pub fn making_room(mut self, room: &Room) -> Self {
        self.room = Some(room.clone());
        self
    }

    pub fn row(mut self, id: impl Into<ElementId>, row: impl IntoElement) -> Self {
        self.rows.push((id.into(), row.into_any_element()));
        self
    }
}

/// `last` as `ids` are there now: those that have gone stay after what they were after.
fn go_on(last: Vec<Row>, ids: &[&ElementId], first: bool, animate: bool) -> Vec<Row> {
    let mut gone = Vec::new();
    let mut stay = Vec::new();
    let mut before = None;
    for mut row in last {
        let id = row.id.clone();
        if ids.contains(&&id) {
            stay.push(row);
        } else {
            row.open.head_for(0., animate);
            row.gone.get_or_insert_with(now);
            gone.push((before, row));
        }
        before = Some(id);
    }
    let mut rows: Vec<Row> = Vec::new();
    for &id in ids {
        let row = match stay.iter().position(|row| row.id == *id) {
            Some(at) => stay.swap_remove(at),
            None => Row {
                id: id.clone(),
                height: Rc::default(),
                open: Glide::new(if first { 1. } else { 0. }),
                gone: None,
            },
        };
        rows.push(row);
    }
    for row in &mut rows {
        row.open.head_for(1., animate);
        row.gone = None;
    }
    for (before, row) in gone {
        let after = rows.iter().position(|row| Some(&row.id) == before.as_ref());
        rows.insert(after.map_or(0, |at| at + 1), row);
    }
    rows
}

impl RenderOnce for OpeningRows {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let animate = animate(cx);
        let kept = window.use_keyed_state(self.id.clone(), cx, |_, _| None::<Vec<Row>>);
        let ids: Vec<_> = self.rows.iter().map(|(id, _)| id).collect();
        let mut moving = false;
        let mut open = Vec::new();
        kept.update(cx, |kept, _| {
            let first = kept.is_none();
            let mut rows = go_on(kept.take().unwrap_or_default(), &ids, first, animate);
            rows.retain_mut(|row| {
                let (share, on_its_way) = row.open.sample(now());
                moving |= on_its_way;
                let stays = share > 0. || on_its_way || row.open.target() > 0.;
                if stays {
                    if let Some(room) = &self.room && row.gone.is_some() {
                        let tall = row.height.get();
                        let now = pixels::whole(px(tall * share), window);
                        room.takes(now.into(), tall * row.open.target());
                    }
                    open.push((row.id.clone(), row.height.clone(), share, row.gone));
                }
                stays
            });
            *kept = Some(rows);
        });
        if moving {
            moving_frame(window);
        }
        let gap = self.gap;
        let (all, mut rows) = (self.id, self.rows);
        let drawn = open.into_iter().enumerate().map(move |(at, (id, height, share, gone))| {
            let name = format!("{all:?}-{id:?}");
            let own = rows.iter().position(|(row, _)| *row == id);
            let tall = height.get();
            // On whole pixels, so the text under it keeps its place in what it's in.
            let seen = pixels::whole(px(tall * share), window);
            // Its own height still, seen as far as it has opened.
            let part = || {
                div()
                    .relative()
                    .flex_none()
                    .w_full()
                    .h(seen)
                    .overflow_hidden()
                    .opacity(share.clamp(0., 1.))
            };
            let Some(own) = own.map(|own| rows.remove(own).1) else {
                // As it was: the app no longer says what's in it.
                let was = gone.map(|since| skaera::last_shown(name, since, div()));
                let was = div().absolute().top_0().left_0().w_full().h(px(tall)).children(was);
                return part().child(was);
            };
            let room = self.room.clone();
            let row = div()
                .relative()
                .w_full()
                .pt(px(if at > 0 { gap } else { 0. }))
                .child(
                    canvas(
                        move |bounds, _, _| {
                            let measured = f32::from(bounds.size.height);
                            height.set(measured);
                            // Account for a returning row before the page below
                            // is laid out, even on its first (zero-share) frame.
                            if share < 1. && let Some(room) = room {
                                room.takes(seen.into(), measured);
                            }
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .inset_0(),
                )
                .child(own);
            if share == 1. {
                return div().flex_none().w_full().child(skaera::shown(name, row));
            }
            part().child(div().absolute().top_0().left_0().w_full().child(skaera::shown(name, row)))
        });
        div().flex().flex_col().children(drawn.collect::<Vec<_>>())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::motion;
    use skaera::{Context, Render, TestAppContext};
    use std::time::Duration;

    struct Form(Vec<&'static str>);

    impl Render for Form {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let rows = self.0.iter().fold(OpeningRows::new("rows").gap(10.), |rows, name| {
                rows.row(*name, div().h(px(40.)).w_full())
            });
            div().flex().flex_col().child(
                div()
                    .debug_selector(|| "form".into())
                    .flex_none()
                    .w(px(200.))
                    .child(rows),
            )
        }
    }

    #[skaera::test]
    fn a_row_opens_and_its_room_closes(cx: &mut TestAppContext) {
        cx.update(|cx| cx.set_animations_enabled(true));
        motion::freeze_clock(Some(motion::now()));
        let (form, window) = cx.add_window_view(|_, _| Form(vec!["when", "alert"]));
        window.run_until_parked();
        let tall = |window: &mut skaera::VisualTestContext| {
            f32::from(window.debug_bounds("form").unwrap().size.height)
        };
        let frames = |window: &mut skaera::VisualTestContext| -> Vec<f32> {
            let frame = |_| {
                motion::advance(Duration::from_millis(16));
                window.update(|window, cx| window.run_next_frame(cx));
                window.run_until_parked();
                tall(window)
            };
            (0..60).map(frame).collect()
        };
        assert_eq!(tall(window), 90., "there from the first");
        for (rows, to) in [(vec!["when", "place", "alert"], 140.), (vec!["when", "alert"], 90.)] {
            let from = tall(window);
            form.update(window, |form, cx| {
                form.0 = rows;
                cx.notify();
            });
            window.run_until_parked();
            assert_eq!(tall(window), from, "no jump as it changes");
            let seen = frames(window);
            let between = seen.iter().filter(|tall| **tall > 92. && **tall < 138.).count();
            assert!(between > 3, "{seen:?}");
            let on = |pair: &[f32]| if to > from { pair[1] >= pair[0] } else { pair[1] <= pair[0] };
            assert!(seen.windows(2).all(on), "one way only: {seen:?}");
            assert_eq!(seen.last(), Some(&to));
        }
        motion::freeze_clock(None);
    }
}
