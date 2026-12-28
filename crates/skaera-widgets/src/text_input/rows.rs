//! Text laid out over several rows, for a field of several lines: which row
//! a place in the text is on, and what's under a point.

use skaera::{Pixels, Point, SharedString, TextRun, Window, WrappedLine, point, px};
use std::ops::Range;

/// One row as it's drawn: a line of the text, or as much of it as fits.
struct Row {
    /// Its part of the text. Where a line wraps, a row ends where the next
    /// starts, and that place is the next one's.
    text: Range<usize>,
    /// Its line, and how far into that line's length it starts.
    line: usize,
    from: Pixels,
}

pub(super) struct Rows {
    /// Each line of the text, and where in it that starts.
    lines: Vec<(usize, WrappedLine)>,
    rows: Vec<Row>,
    pub height: Pixels,
}

impl Rows {
    pub fn shape(
        text: SharedString,
        runs: &[TextRun],
        size: Pixels,
        height: Pixels,
        width: Pixels,
        window: &Window,
    ) -> Rows {
        let shaped = window
            .text_system()
            .shape_text(text, size, runs, Some(width.max(px(1.))), None)
            .unwrap_or_default();
        let mut rows = Vec::new();
        let mut lines = Vec::new();
        let mut start = 0;
        for line in shaped {
            let mut row = Row {
                text: start..start,
                line: lines.len(),
                from: px(0.),
            };
            for wrap in line.wrap_boundaries() {
                let glyph = &line.runs()[wrap.run_ix].glyphs[wrap.glyph_ix];
                row.text.end = start + glyph.index;
                let next = Row {
                    text: row.text.end..row.text.end,
                    line: lines.len(),
                    from: glyph.position.x,
                };
                rows.push(std::mem::replace(&mut row, next));
            }
            row.text.end = start + line.len();
            rows.push(row);
            // Past its line break.
            let next = start + line.len() + 1;
            lines.push((start, line));
            start = next;
        }
        Rows {
            lines,
            rows,
            height,
        }
    }

    pub fn count(&self) -> usize {
        self.rows.len()
    }

    /// How tall they all are.
    pub fn total(&self) -> Pixels {
        self.height * self.rows.len().max(1) as f32
    }

    /// The row the caret is on at `offset`.
    pub fn row_of(&self, offset: usize) -> usize {
        let after = self.rows.partition_point(|row| row.text.start <= offset);
        after.saturating_sub(1)
    }

    /// Where in the text `row` starts, and where the caret goes at its end:
    /// before what it wrapped at, as past that is the next row.
    pub fn ends(&self, row: usize) -> (usize, usize) {
        let Some(Row { text, line, .. }) = self.rows.get(row) else {
            return (0, 0);
        };
        let wraps = self.rows.get(row + 1).is_some_and(|next| next.line == *line);
        let last = |text: &Range<usize>| {
            let (start, shaped) = &self.lines[*line];
            let within = &shaped.text[text.start - start..text.end - start];
            within.char_indices().next_back().map_or(0, |(at, _)| at)
        };
        match wraps {
            true => (text.start, text.start + last(text)),
            false => (text.start, text.end),
        }
    }

    /// How far along its row `offset` is, on `row`.
    fn along(&self, row: &Row, offset: usize) -> Pixels {
        let (start, line) = &self.lines[row.line];
        line.unwrapped_layout
            .x_for_index(offset.clamp(row.text.start, row.text.end) - start)
            - row.from
    }

    /// Where the caret is drawn at `offset`: the top of it.
    pub fn place(&self, offset: usize) -> Point<Pixels> {
        let at = self.row_of(offset);
        match self.rows.get(at) {
            Some(row) => point(self.along(row, offset), self.height * at as f32),
            None => Point::default(),
        }
    }

    /// The row the caret is on at `offset`, and how far along it. For the `end`
    /// of what's selected, where a line wraps, that's the end of the row
    /// before.
    pub fn edge(&self, offset: usize, end: bool) -> (usize, Pixels) {
        let mut at = self.row_of(offset);
        let wrapped = |at: usize| {
            let (row, before) = (self.rows.get(at)?, self.rows.get(at.checked_sub(1)?)?);
            (row.text.start == offset && before.line == row.line).then_some(at - 1)
        };
        if let Some(before) = wrapped(at).filter(|_| end) {
            at = before;
        }
        let x = self.rows.get(at).map_or(px(0.), |row| self.along(row, offset));
        (at, x)
    }

    /// How wide `row` is, without the space it wrapped at.
    pub fn width(&self, row: usize) -> Pixels {
        let last = self.ends(row).1;
        self.rows.get(row).map_or(px(0.), |row| self.along(row, last))
    }

    /// The place in the text nearest `x` along `row`.
    pub fn nearest(&self, row: usize, x: Pixels) -> usize {
        let Some(found) = self.rows.get(row) else {
            return 0;
        };
        let (start, line) = &self.lines[found.line];
        let at = start + line.unwrapped_layout.closest_index_for_x(x + found.from);
        let (first, last) = self.ends(row);
        at.clamp(first, last.max(first))
    }

    /// The row at `y`, the first or last past them.
    pub fn row_at(&self, y: Pixels) -> usize {
        let row = (y / self.height).floor().max(0.) as usize;
        row.min(self.rows.len().saturating_sub(1))
    }

    /// The character at `at`, or the nearest place.
    pub fn under(&self, at: Point<Pixels>) -> usize {
        let index = self.row_at(at.y);
        let Some(row) = self.rows.get(index) else {
            return 0;
        };
        let (start, line) = &self.lines[row.line];
        match line.unwrapped_layout.index_for_x(at.x + row.from) {
            Some(found) if row.text.contains(&(start + found)) => start + found,
            _ => self.nearest(index, at.x),
        }
    }

    /// The room above a row's letters, and below them.
    pub fn spare(&self) -> Pixels {
        self.lines.first().map_or(px(0.), |(_, line)| {
            super::spare_height(self.height, line.ascent(), line.descent())
        })
    }

    /// The part of each row that `selected` covers: the row, and from where
    /// to where along it. A line break that's selected shows as a little past
    /// its row's end.
    pub fn covered(&self, selected: &Range<usize>) -> Vec<(usize, Pixels, Pixels)> {
        let rows = self.rows.iter().enumerate();
        rows.filter(|(_, row)| {
            row.text.start < selected.end
                && (row.text.end > selected.start || row.text.end >= selected.start)
        })
        .filter_map(|(at, row)| {
            let from = self.along(row, selected.start);
            let to = self.along(row, selected.end);
            let breaks = selected.end > row.text.end
                && self.rows.get(at + 1).is_none_or(|next| next.line != row.line);
            let to = if breaks { to + px(4.) } else { to };
            (to > from).then_some((at, from, to))
        })
        .collect()
    }

    /// The lines to draw, and the first row of each.
    pub fn drawn(&self) -> impl Iterator<Item = (usize, &WrappedLine)> {
        let mut row = 0;
        self.lines.iter().map(move |(_, line)| {
            let first = row;
            row += line.wrap_boundaries().len() + 1;
            (first, line)
        })
    }
}
