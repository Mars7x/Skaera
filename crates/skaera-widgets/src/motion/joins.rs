//! Rows that join a list and leave it, for a list the app draws itself: what's
//! around one makes room, or closes up, as it comes or goes.

use super::{MOVE, QUICK, Track, layer, stage};
use skaera::prelude::*;
use skaera::{AnyElement, div, px};
use std::cell::Cell;
use std::rc::Rc;

/// How long a row takes to join: its gap opening, then it fading in.
const JOIN: f32 = MOVE + QUICK;
/// Where in joining the gap is open and the fade begins.
const OPEN: f32 = MOVE / JOIN;

/// A list's rows as drawn, frame to frame: a row that joins opens a gap
/// for itself, then fades in; one that leaves fades, then closes its gap,
/// drawn from what it last was where it last was. Kept by the view:
///
/// ```ignore
/// if self.joins.sync(rows, animate(cx)) {
///     next_frame(window);
/// }
/// let rows = self.joins.rows().map(|row| gap(&row, draw(row.key, row.value)));
/// ```
pub struct Joins<K, T> {
    rows: Vec<JoinRow<K, T>>,
    /// Whether it has been synced: the rows there at first are simply there.
    primed: bool,
}

struct JoinRow<K, T> {
    key: K,
    value: T,
    track: Track,
    /// Its height as laid out, for its gap.
    natural: Rc<Cell<Option<f32>>>,
}

/// One row as drawn ([`Joins::rows`]), to draw with [`gap`].
pub struct Joining<'a, K, T> {
    pub key: &'a K,
    /// As it is now, or, leaving, as it last was.
    pub value: &'a T,
    /// Linear, 0 gone to 1 here.
    t: f32,
    leaving: bool,
    natural: Rc<Cell<Option<f32>>>,
}

/// One thing shown or not, joining and leaving as a list's rows do: a bar
/// or a notice.
pub type Joined<T> = Joins<(), T>;

impl<K, T> Default for Joins<K, T> {
    fn default() -> Self {
        Joins {
            rows: Vec::new(),
            primed: false,
        }
    }
}

impl<K: PartialEq + Clone, T: Clone> Joins<K, T> {
    /// A list that hasn't been drawn: what it's first given is simply there.
    pub fn new() -> Self {
        Self::default()
    }

    /// Takes the list as it is now, once a frame before drawing. Whether a
    /// row is joining or leaving, so another frame is wanted.
    pub fn sync(&mut self, now: impl IntoIterator<Item = (K, T)>, animate: bool) -> bool {
        let now: Vec<(K, T)> = now.into_iter().collect();
        let keys: Vec<K> = now.iter().map(|(key, _)| key.clone()).collect();
        // New rows join from nothing, once the list has been drawn.
        let from = if self.primed && animate { 0. } else { 1. };
        let mut old = std::mem::take(&mut self.rows);
        let mut rows: Vec<JoinRow<K, T>> = Vec::with_capacity(now.len());
        for (key, value) in now {
            let row = if let Some(found) = old.iter().position(|row| row.key == key) {
                // Those before it that aren't here now stay where they were,
                // leaving (or, found further down the list, move there).
                rows.extend(old.drain(..found));
                Some(old.remove(0))
            } else {
                rows.iter()
                    .position(|row| row.key == key)
                    .map(|moved| rows.remove(moved))
            };
            let mut row = row.unwrap_or_else(|| JoinRow {
                key,
                value: value.clone(),
                track: Track::new(JOIN, JOIN, from),
                natural: Default::default(),
            });
            row.value = value;
            rows.push(row);
        }
        rows.extend(old);
        for row in &mut rows {
            row.track.set(keys.contains(&row.key), animate);
        }
        // Those that have left go.
        rows.retain(|row| !row.track.leaving() || row.track.sample().0 > 0.);
        self.primed = true;
        let moving = rows.iter().any(|row| row.track.sample().1);
        self.rows = rows;
        moving
    }

    /// Starts again with whatever comes next simply there: another
    /// conversation, another game.
    pub fn reset(&mut self) {
        self.rows.clear();
        self.primed = false;
    }

    /// The rows to draw, in order: those here, joining and leaving.
    pub fn rows(&self) -> impl Iterator<Item = Joining<'_, K, T>> {
        self.rows.iter().map(|row| Joining {
            key: &row.key,
            value: &row.value,
            t: row.track.sample().0,
            leaving: row.track.leaving(),
            natural: row.natural.clone(),
        })
    }
}

/// A row joining or leaving ([`Joins`]): its gap opening then it fading in,
/// or it fading then its gap closing; at rest, just `child`. The gap is the
/// height `child` was laid out at, measured as it's drawn.
pub fn gap<K, T>(row: &Joining<'_, K, T>, child: impl IntoElement) -> AnyElement {
    let open = stage(row.t, 0., OPEN);
    let shown = stage(row.t, OPEN, 1.);
    let natural = row.natural.clone();
    let child = layer(child).opacity(shown).inert(row.leaving);
    let measured = div().on_children_prepainted(move |bounds, _, _| {
        if let Some(bounds) = bounds.first() {
            natural.set(Some(f32::from(bounds.size.height)));
        }
    });
    if open >= 1. {
        return measured.child(child).into_any_element();
    }
    // Until it has been measured, it opens from nothing.
    let height = row.natural.get().map_or(0., |natural| natural * open);
    measured
        .h(px(height))
        .overflow_hidden()
        .child(div().flex_none().child(child))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::motion::{advance, freeze_clock, now};
    use std::time::Duration;

    #[test]
    fn rows_join_and_leave_in_their_places() {
        freeze_clock(Some(now()));
        let shown = |joins: &Joins<u32, &str>| -> Vec<(u32, bool, f32)> {
            joins
                .rows()
                .map(|row| (*row.key, row.leaving, row.t))
                .collect()
        };
        let mut joins: Joins<u32, &str> = Joins::new();
        // The rows there at first are simply there.
        assert!(!joins.sync([(1, "a"), (2, "b")], true));
        assert_eq!(shown(&joins), [(1, false, 1.), (2, false, 1.)]);

        // A new row joins from nothing, between the others.
        assert!(joins.sync([(1, "a"), (3, "c"), (2, "b")], true));
        let (key, leaving, t) = shown(&joins)[1];
        assert!(key == 3 && !leaving && t < 0.01, "{t}");
        advance(Duration::from_secs(1));
        assert!(!joins.sync([(1, "a"), (3, "c"), (2, "b")], true));

        // One that goes stays where it was while it leaves, then is gone.
        assert!(joins.sync([(1, "a"), (2, "b")], true));
        let rows = shown(&joins);
        assert_eq!(rows.iter().map(|row| row.0).collect::<Vec<_>>(), [1, 3, 2]);
        assert!(rows[1].1, "leaving");
        advance(Duration::from_secs(1));
        assert!(!joins.sync([(1, "a"), (2, "b")], true));
        assert_eq!(shown(&joins).len(), 2);

        // With animations off, at once.
        joins.sync([(1, "a"), (2, "b"), (4, "d")], false);
        assert_eq!(shown(&joins)[2], (4, false, 1.));
        joins.sync([(1, "a")], false);
        assert_eq!(shown(&joins), [(1, false, 1.)]);
        freeze_clock(None);
    }
}
