use crate::collections::FxHashMap;
use crate::{FontId, GlyphId, Pixels, PlatformTextSystem, Point, SharedString, Size, point, px};
use parking_lot::{Mutex, RwLock, RwLockUpgradableReadGuard};
use smallvec::SmallVec;
use std::{
    borrow::Borrow,
    hash::{Hash, Hasher},
    ops::Range,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
};

/// A laid out and styled line of text
#[derive(Default, Debug)]
pub struct LineLayout {
    /// The font size for this line
    pub font_size: Pixels,
    /// The width of the line
    pub width: Pixels,
    /// The ascent of the line
    pub ascent: Pixels,
    /// The descent of the line
    pub descent: Pixels,
    /// The shaped runs that make up this line
    pub runs: Vec<ShapedRun>,
    /// The length of the line in utf-8 bytes
    pub len: usize,
}

/// A run of text that has been shaped .
#[derive(Debug, Clone)]
pub struct ShapedRun {
    /// The font id for this run
    pub font_id: FontId,
    /// The glyphs that make up this run
    pub glyphs: Vec<ShapedGlyph>,
}

/// A single glyph, ready to paint.
#[derive(Clone, Debug)]
pub struct ShapedGlyph {
    /// The ID for this glyph, as determined by the text system.
    pub id: GlyphId,

    /// The position of this glyph in its containing line.
    pub position: Point<Pixels>,

    /// The index of this glyph in the original text.
    pub index: usize,

    /// Whether this glyph is an emoji
    pub is_emoji: bool,
}

impl LineLayout {
    /// The line's clusters (a glyph, or a letter's glyphs and its marks,
    /// or a ligature) in the order they're drawn, left to right: its text
    /// is `start..end`, it's drawn from `left` to `right`, and `rtl` says
    /// its text runs right to left (its start at its right edge).
    ///
    /// Glyphs are in visual order, so in a right-to-left run (Hebrew,
    /// Arabic) the text's indices fall going right; a cluster is taken as
    /// right to left when the nearest cluster beside it with another index
    /// says so. A lone right-to-left letter between left-to-right ones
    /// reads as left to right, its edges swapped.
    fn visual_clusters(&self) -> SmallVec<[VisualCluster; 32]> {
        let mut clusters: SmallVec<[VisualCluster; 32]> = SmallVec::new();
        for glyph in self.runs.iter().flat_map(|run| &run.glyphs) {
            match clusters.last_mut() {
                Some(last) if last.start == glyph.index => {}
                _ => clusters.push(VisualCluster {
                    start: glyph.index,
                    end: self.len,
                    left: glyph.position.x,
                    right: self.width,
                    rtl: false,
                }),
            }
        }
        let mut starts: SmallVec<[usize; 32]> = clusters.iter().map(|c| c.start).collect();
        starts.sort_unstable();
        starts.dedup();
        for ix in 0..clusters.len() {
            if let Some(next) = clusters.get(ix + 1) {
                clusters[ix].right = next.left;
            }
            let start = clusters[ix].start;
            if let Some(&end) = starts.iter().find(|&&other| other > start) {
                clusters[ix].end = end;
            }
            let after = clusters.get(ix + 1).map(|next| next.start < start);
            let before = ix
                .checked_sub(1)
                .map(|previous| clusters[previous].start > start);
            clusters[ix].rtl = after.or(before).unwrap_or(false);
        }
        clusters
    }

    /// The index for the character at the given x coordinate
    pub fn index_for_x(&self, x: Pixels) -> Option<usize> {
        if x >= self.width {
            return None;
        }
        Some(
            self.visual_clusters()
                .iter()
                .rev()
                .find(|cluster| cluster.left <= x)
                .map_or(0, |cluster| cluster.start),
        )
    }

    /// closest_index_for_x returns the character boundary closest to the given x coordinate
    /// (e.g. to handle aligning up/down arrow keys). In a right-to-left run,
    /// a character's start is at its right.
    pub fn closest_index_for_x(&self, x: Pixels) -> usize {
        let clusters = self.visual_clusters();
        if clusters.is_empty() {
            return if self.len == 1 && x <= self.width / 2. {
                0
            } else {
                self.len
            };
        }
        let mut closest = (Pixels::MAX, 0);
        for cluster in &clusters {
            let (at_left, at_right) = if cluster.rtl {
                (cluster.end, cluster.start)
            } else {
                (cluster.start, cluster.end)
            };
            for (edge, index) in [(cluster.left, at_left), (cluster.right, at_right)] {
                let distance = (edge - x).abs();
                if distance < closest.0 {
                    closest = (distance, index);
                }
            }
        }
        closest.1
    }

    /// The x position of the character at the given index: the edge its
    /// text starts at (its right, in a right-to-left run), or for the end
    /// of the line, where the last character's text ends.
    pub fn x_for_index(&self, index: usize) -> Pixels {
        let clusters = self.visual_clusters();
        let start_edge = |cluster: &VisualCluster| {
            if cluster.rtl {
                cluster.right
            } else {
                cluster.left
            }
        };
        if let Some(cluster) = clusters.iter().find(|cluster| cluster.start == index) {
            return start_edge(cluster);
        }
        // Inside a ligature, or the end of the line: where its text ends.
        if let Some(cluster) = clusters
            .iter()
            .find(|cluster| cluster.start < index && index <= cluster.end)
        {
            return if cluster.rtl {
                cluster.left
            } else {
                cluster.right
            };
        }
        if index == 0 {
            clusters.first().map_or(Pixels::ZERO, start_edge)
        } else {
            self.width
        }
    }

    /// The corresponding Font at the given index
    pub fn font_id_for_index(&self, index: usize) -> Option<FontId> {
        for run in &self.runs {
            for glyph in &run.glyphs {
                if glyph.index >= index {
                    return Some(run.font_id);
                }
            }
        }
        None
    }

    fn compute_wrap_boundaries(
        &self,
        text: &str,
        wrap_width: Pixels,
        max_lines: Option<usize>,
    ) -> SmallVec<[WrapBoundary; 1]> {
        let mut boundaries = SmallVec::new();
        let mut first_non_whitespace_ix = None;
        let mut last_candidate_ix = None;
        let mut last_candidate_x = px(0.);
        let mut last_boundary = WrapBoundary {
            run_ix: 0,
            glyph_ix: 0,
        };
        let mut last_boundary_x = px(0.);
        let mut prev_index = None;
        let breaks: SmallVec<[usize; 16]> = super::break_opportunities(text).collect();
        let mut glyphs = self
            .runs
            .iter()
            .enumerate()
            .flat_map(move |(run_ix, run)| {
                run.glyphs.iter().enumerate().map(move |(glyph_ix, glyph)| {
                    let character = text[glyph.index..].chars().next().unwrap_or(' ');
                    (
                        WrapBoundary { run_ix, glyph_ix },
                        character,
                        glyph.position.x,
                        glyph.index,
                    )
                })
            })
            .peekable();

        while let Some((boundary, ch, x, glyph_index)) = glyphs.next() {
            if ch == '\n' {
                continue;
            }

            // Where `LineWrapper::wrap_line` may break: where UAX #14
            // allows, before the first glyph of the character there (never
            // between a letter and its marks).
            let index = glyph_index;
            let may_break = prev_index != Some(index) && breaks.binary_search(&index).is_ok();
            if may_break && first_non_whitespace_ix.is_some() {
                last_candidate_ix = Some(boundary);
                last_candidate_x = x;
            }
            prev_index = Some(index);

            if ch != ' ' && first_non_whitespace_ix.is_none() {
                first_non_whitespace_ix = Some(boundary);
            }

            let next_x = glyphs.peek().map_or(self.width, |(_, _, x, _)| *x);
            let width = next_x - last_boundary_x;

            if width > wrap_width && boundary > last_boundary {
                // When used line_clamp, we should limit the number of lines
                // (at least the one line there always is, even clamped to 0).
                if let Some(max_lines) = max_lines
                    && boundaries.len() + 1 >= max_lines
                {
                    break;
                }

                if let Some(last_candidate_ix) = last_candidate_ix.take() {
                    last_boundary = last_candidate_ix;
                    last_boundary_x = last_candidate_x;
                } else {
                    last_boundary = boundary;
                    last_boundary_x = x;
                }
                boundaries.push(last_boundary);
            }
        }

        boundaries
    }
}

/// A cluster of a line's glyphs, as `LineLayout::visual_clusters` gives.
#[derive(Clone, Copy, Debug)]
struct VisualCluster {
    start: usize,
    end: usize,
    left: Pixels,
    right: Pixels,
    rtl: bool,
}

/// A line of text that has been wrapped to fit a given width
#[derive(Default, Debug)]
pub struct WrappedLineLayout {
    /// The line layout, pre-wrapping.
    pub unwrapped_layout: Arc<LineLayout>,

    /// The boundaries at which the line was wrapped
    pub wrap_boundaries: SmallVec<[WrapBoundary; 1]>,

    /// The width of the line, if it was wrapped
    pub wrap_width: Option<Pixels>,
}

/// A boundary at which a line was wrapped
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct WrapBoundary {
    /// The index in the run just before the line was wrapped
    pub run_ix: usize,
    /// The index of the glyph just before the line was wrapped
    pub glyph_ix: usize,
}

impl WrappedLineLayout {
    /// The length of the underlying text, in utf8 bytes.
    #[allow(clippy::len_without_is_empty)]
    pub fn len(&self) -> usize {
        self.unwrapped_layout.len
    }

    /// The width of this line, in pixels, whether or not it was wrapped.
    pub fn width(&self) -> Pixels {
        self.wrap_width
            .unwrap_or(Pixels::MAX)
            .min(self.unwrapped_layout.width)
    }

    /// The size of the whole wrapped text, for the given line_height.
    /// can span multiple lines if there are multiple wrap boundaries.
    pub fn size(&self, line_height: Pixels) -> Size<Pixels> {
        Size {
            width: self.width(),
            height: line_height * (self.wrap_boundaries.len() + 1),
        }
    }

    /// The ascent of a line in this layout
    pub fn ascent(&self) -> Pixels {
        self.unwrapped_layout.ascent
    }

    /// The descent of a line in this layout
    pub fn descent(&self) -> Pixels {
        self.unwrapped_layout.descent
    }

    /// The wrap boundaries in this layout
    pub fn wrap_boundaries(&self) -> &[WrapBoundary] {
        &self.wrap_boundaries
    }

    /// The font size of this layout
    pub fn font_size(&self) -> Pixels {
        self.unwrapped_layout.font_size
    }

    /// The runs in this layout, sans wrapping
    pub fn runs(&self) -> &[ShapedRun] {
        &self.unwrapped_layout.runs
    }

    /// The index corresponding to a given position in this layout for the given line height.
    ///
    /// See also [`Self::closest_index_for_position`].
    pub fn index_for_position(
        &self,
        position: Point<Pixels>,
        line_height: Pixels,
    ) -> Result<usize, usize> {
        self._index_for_position(position, line_height, false)
    }

    /// The closest index to a given position in this layout for the given line height.
    ///
    /// Closest means the character boundary closest to the given position.
    ///
    /// See also [`LineLayout::closest_index_for_x`].
    pub fn closest_index_for_position(
        &self,
        position: Point<Pixels>,
        line_height: Pixels,
    ) -> Result<usize, usize> {
        self._index_for_position(position, line_height, true)
    }

    fn _index_for_position(
        &self,
        position: Point<Pixels>,
        line_height: Pixels,
        closest: bool,
    ) -> Result<usize, usize> {
        let wrapped_line_ix = (position.y / line_height) as usize;

        let wrapped_line_start_index;
        let wrapped_line_start_x;
        if wrapped_line_ix > 0 {
            let Some(line_start_boundary) = self.wrap_boundaries.get(wrapped_line_ix - 1) else {
                return Err(0);
            };
            let run = &self.unwrapped_layout.runs[line_start_boundary.run_ix];
            let glyph = &run.glyphs[line_start_boundary.glyph_ix];
            wrapped_line_start_index = glyph.index;
            wrapped_line_start_x = glyph.position.x;
        } else {
            wrapped_line_start_index = 0;
            wrapped_line_start_x = Pixels::ZERO;
        };

        let wrapped_line_end_index;
        let wrapped_line_end_x;
        if wrapped_line_ix < self.wrap_boundaries.len() {
            let next_wrap_boundary_ix = wrapped_line_ix;
            let next_wrap_boundary = self.wrap_boundaries[next_wrap_boundary_ix];
            let run = &self.unwrapped_layout.runs[next_wrap_boundary.run_ix];
            let glyph = &run.glyphs[next_wrap_boundary.glyph_ix];
            wrapped_line_end_index = glyph.index;
            wrapped_line_end_x = glyph.position.x;
        } else {
            wrapped_line_end_index = self.unwrapped_layout.len;
            wrapped_line_end_x = self.unwrapped_layout.width;
        };

        let mut position_in_unwrapped_line = position;
        position_in_unwrapped_line.x += wrapped_line_start_x;
        if position_in_unwrapped_line.x < wrapped_line_start_x {
            Err(wrapped_line_start_index)
        } else if position_in_unwrapped_line.x >= wrapped_line_end_x {
            Err(wrapped_line_end_index)
        } else {
            if closest {
                Ok(self
                    .unwrapped_layout
                    .closest_index_for_x(position_in_unwrapped_line.x))
            } else {
                Ok(self
                    .unwrapped_layout
                    .index_for_x(position_in_unwrapped_line.x)
                    .unwrap())
            }
        }
    }

    /// Returns the pixel position for the given byte index.
    pub fn position_for_index(&self, index: usize, line_height: Pixels) -> Option<Point<Pixels>> {
        let mut line_start_ix = 0;
        let line_end_indices = self
            .wrap_boundaries
            .iter()
            .map(|wrap_boundary| {
                let run = &self.unwrapped_layout.runs[wrap_boundary.run_ix];
                let glyph = &run.glyphs[wrap_boundary.glyph_ix];
                glyph.index
            })
            .chain([self.len()])
            .enumerate();
        for (ix, line_end_ix) in line_end_indices {
            let line_y = ix as f32 * line_height;
            if index < line_start_ix {
                break;
            } else if index > line_end_ix {
                line_start_ix = line_end_ix;
                continue;
            } else {
                let line_start_x = self.unwrapped_layout.x_for_index(line_start_ix);
                let x = self.unwrapped_layout.x_for_index(index) - line_start_x;
                return Some(point(x, line_y));
            }
        }

        None
    }
}

pub(crate) struct LineLayoutCache {
    previous_frame: Mutex<FrameCache>,
    current_frame: RwLock<FrameCache>,
    platform_text_system: Arc<dyn PlatformTextSystem>,
    /// The window's scale factor (`f32` bits), which lines are laid out for.
    scale_factor: AtomicU32,
}

#[derive(Default)]
struct FrameCache {
    lines: FxHashMap<Arc<CacheKey>, Arc<LineLayout>>,
    wrapped_lines: FxHashMap<Arc<CacheKey>, Arc<WrappedLineLayout>>,
    used_lines: Vec<Arc<CacheKey>>,
    used_wrapped_lines: Vec<Arc<CacheKey>>,
}

#[derive(Clone, Default)]
pub(crate) struct LineLayoutIndex {
    lines_index: usize,
    wrapped_lines_index: usize,
}

impl LineLayoutCache {
    pub fn new(platform_text_system: Arc<dyn PlatformTextSystem>, scale_factor: f32) -> Self {
        Self {
            previous_frame: Mutex::default(),
            current_frame: RwLock::default(),
            platform_text_system,
            scale_factor: AtomicU32::new(scale_factor.to_bits()),
        }
    }

    pub fn scale_factor(&self) -> f32 {
        f32::from_bits(self.scale_factor.load(Ordering::Relaxed))
    }

    pub fn set_scale_factor(&self, scale_factor: f32) {
        self.scale_factor
            .store(scale_factor.to_bits(), Ordering::Relaxed);
    }

    pub fn layout_index(&self) -> LineLayoutIndex {
        let frame = self.current_frame.read();
        LineLayoutIndex {
            lines_index: frame.used_lines.len(),
            wrapped_lines_index: frame.used_wrapped_lines.len(),
        }
    }

    pub fn reuse_layouts(&self, range: Range<LineLayoutIndex>) {
        let previous_frame = &mut *self.previous_frame.lock();
        let current_frame = &mut *self.current_frame.write();

        for key in &previous_frame.used_lines[range.start.lines_index..range.end.lines_index] {
            if let Some((key, line)) = previous_frame.lines.remove_entry(key) {
                current_frame.lines.insert(key, line);
            }
            current_frame.used_lines.push(key.clone());
        }

        for key in &previous_frame.used_wrapped_lines
            [range.start.wrapped_lines_index..range.end.wrapped_lines_index]
        {
            if let Some((key, line)) = previous_frame.wrapped_lines.remove_entry(key) {
                current_frame.wrapped_lines.insert(key, line);
            }
            current_frame.used_wrapped_lines.push(key.clone());
        }
    }

    pub fn truncate_layouts(&self, index: LineLayoutIndex) {
        let current_frame = &mut *self.current_frame.write();
        current_frame.used_lines.truncate(index.lines_index);
        current_frame
            .used_wrapped_lines
            .truncate(index.wrapped_lines_index);
    }

    pub fn finish_frame(&self) {
        let mut prev_frame = self.previous_frame.lock();
        let mut curr_frame = self.current_frame.write();
        std::mem::swap(&mut *prev_frame, &mut *curr_frame);
        curr_frame.lines.clear();
        curr_frame.wrapped_lines.clear();
        curr_frame.used_lines.clear();
        curr_frame.used_wrapped_lines.clear();
    }

    pub fn layout_wrapped_line<Text>(
        &self,
        text: Text,
        font_size: Pixels,
        runs: &[FontRun],
        wrap_width: Option<Pixels>,
        max_lines: Option<usize>,
    ) -> Arc<WrappedLineLayout>
    where
        Text: AsRef<str>,
        SharedString: From<Text>,
    {
        let scale_factor = self.scale_factor();
        let key = &CacheKeyRef {
            text: text.as_ref(),
            font_size,
            scale_factor: scale_factor.to_bits(),
            runs,
            wrap_width,
            force_width: None,
        } as &dyn AsCacheKeyRef;

        let current_frame = self.current_frame.upgradable_read();
        if let Some(layout) = current_frame.wrapped_lines.get(key) {
            return layout.clone();
        }

        let previous_frame_entry = self.previous_frame.lock().wrapped_lines.remove_entry(key);
        if let Some((key, layout)) = previous_frame_entry {
            let mut current_frame = RwLockUpgradableReadGuard::upgrade(current_frame);
            current_frame
                .wrapped_lines
                .insert(key.clone(), layout.clone());
            current_frame.used_wrapped_lines.push(key);
            layout
        } else {
            drop(current_frame);
            let text = SharedString::from(text);
            let unwrapped_layout = self.layout_line::<&SharedString>(&text, font_size, runs, None);
            let wrap_boundaries = if let Some(wrap_width) = wrap_width {
                unwrapped_layout.compute_wrap_boundaries(text.as_ref(), wrap_width, max_lines)
            } else {
                SmallVec::new()
            };
            let layout = Arc::new(WrappedLineLayout {
                unwrapped_layout,
                wrap_boundaries,
                wrap_width,
            });
            let key = Arc::new(CacheKey {
                text,
                font_size,
                scale_factor: scale_factor.to_bits(),
                runs: SmallVec::from(runs),
                wrap_width,
                force_width: None,
            });

            let mut current_frame = self.current_frame.write();
            current_frame
                .wrapped_lines
                .insert(key.clone(), layout.clone());
            current_frame.used_wrapped_lines.push(key);

            layout
        }
    }

    pub fn layout_line<Text>(
        &self,
        text: Text,
        font_size: Pixels,
        runs: &[FontRun],
        force_width: Option<Pixels>,
    ) -> Arc<LineLayout>
    where
        Text: AsRef<str>,
        SharedString: From<Text>,
    {
        let scale_factor = self.scale_factor();
        let key = &CacheKeyRef {
            text: text.as_ref(),
            font_size,
            scale_factor: scale_factor.to_bits(),
            runs,
            wrap_width: None,
            force_width,
        } as &dyn AsCacheKeyRef;

        let current_frame = self.current_frame.upgradable_read();
        if let Some(layout) = current_frame.lines.get(key) {
            return layout.clone();
        }

        let mut current_frame = RwLockUpgradableReadGuard::upgrade(current_frame);
        if let Some((key, layout)) = self.previous_frame.lock().lines.remove_entry(key) {
            current_frame.lines.insert(key.clone(), layout.clone());
            current_frame.used_lines.push(key);
            layout
        } else {
            let text = SharedString::from(text);
            let mut layout = super::layout_line_scaled(
                self.platform_text_system.as_ref(),
                &text,
                font_size,
                runs,
                scale_factor,
            );

            if let Some(force_width) = force_width {
                let mut glyph_pos = 0;
                for run in layout.runs.iter_mut() {
                    for glyph in run.glyphs.iter_mut() {
                        if (glyph.position.x - glyph_pos * force_width).abs() > px(1.) {
                            glyph.position.x = glyph_pos * force_width;
                        }
                        glyph_pos += 1;
                    }
                }
            }

            let key = Arc::new(CacheKey {
                text,
                font_size,
                scale_factor: scale_factor.to_bits(),
                runs: SmallVec::from(runs),
                wrap_width: None,
                force_width,
            });
            let layout = Arc::new(layout);
            current_frame.lines.insert(key.clone(), layout.clone());
            current_frame.used_lines.push(key);
            layout
        }
    }
}

/// A run of text with a single font.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub struct FontRun {
    pub(crate) len: usize,
    pub(crate) font_id: FontId,
}

trait AsCacheKeyRef {
    fn as_cache_key_ref(&self) -> CacheKeyRef<'_>;
}

#[derive(Clone, Debug, Eq)]
struct CacheKey {
    text: SharedString,
    font_size: Pixels,
    scale_factor: u32,
    runs: SmallVec<[FontRun; 1]>,
    wrap_width: Option<Pixels>,
    force_width: Option<Pixels>,
}

#[derive(Copy, Clone, PartialEq, Eq, Hash)]
struct CacheKeyRef<'a> {
    text: &'a str,
    font_size: Pixels,
    scale_factor: u32,
    runs: &'a [FontRun],
    wrap_width: Option<Pixels>,
    force_width: Option<Pixels>,
}

impl PartialEq for dyn AsCacheKeyRef + '_ {
    fn eq(&self, other: &dyn AsCacheKeyRef) -> bool {
        self.as_cache_key_ref() == other.as_cache_key_ref()
    }
}

impl Eq for dyn AsCacheKeyRef + '_ {}

impl Hash for dyn AsCacheKeyRef + '_ {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.as_cache_key_ref().hash(state)
    }
}

impl AsCacheKeyRef for CacheKey {
    fn as_cache_key_ref(&self) -> CacheKeyRef<'_> {
        CacheKeyRef {
            text: &self.text,
            font_size: self.font_size,
            scale_factor: self.scale_factor,
            runs: self.runs.as_slice(),
            wrap_width: self.wrap_width,
            force_width: self.force_width,
        }
    }
}

impl PartialEq for CacheKey {
    fn eq(&self, other: &Self) -> bool {
        self.as_cache_key_ref().eq(&other.as_cache_key_ref())
    }
}

impl Hash for CacheKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.as_cache_key_ref().hash(state);
    }
}

impl<'a> Borrow<dyn AsCacheKeyRef + 'a> for Arc<CacheKey> {
    fn borrow(&self) -> &(dyn AsCacheKeyRef + 'a) {
        self.as_ref() as &dyn AsCacheKeyRef
    }
}

impl AsCacheKeyRef for CacheKeyRef<'_> {
    fn as_cache_key_ref(&self) -> CacheKeyRef<'_> {
        *self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A line of `n` glyphs 10 wide, one per byte.
    fn line(n: usize) -> LineLayout {
        LineLayout {
            font_size: px(10.),
            width: px(10. * n as f32),
            runs: vec![ShapedRun {
                font_id: FontId(0),
                glyphs: (0..n)
                    .map(|ix| ShapedGlyph {
                        id: GlyphId(1),
                        position: point(px(10. * ix as f32), px(0.)),
                        index: ix,
                        is_emoji: false,
                    })
                    .collect(),
            }],
            len: n,
            ..LineLayout::default()
        }
    }

    /// Clamped to no lines, a text still has its one line, unwrapped,
    /// rather than the count underflowing.
    #[test]
    fn a_clamp_of_no_lines_keeps_one() {
        let text = "aaaaaaaaaa";
        let layout = line(text.len());
        assert!(
            layout
                .compute_wrap_boundaries(text, px(25.), Some(0))
                .is_empty()
        );
        assert!(
            layout
                .compute_wrap_boundaries(text, px(25.), Some(1))
                .is_empty()
        );
        assert_eq!(
            layout.compute_wrap_boundaries(text, px(25.), Some(2)).len(),
            1
        );
        assert_eq!(layout.compute_wrap_boundaries(text, px(25.), None).len(), 4);
    }

    /// `text` laid out a glyph 10 wide per character.
    fn line_of(text: &str) -> LineLayout {
        let glyphs: Vec<ShapedGlyph> = text
            .char_indices()
            .enumerate()
            .map(|(n, (index, _))| ShapedGlyph {
                id: GlyphId(1),
                position: point(px(10. * n as f32), px(0.)),
                index,
                is_emoji: false,
            })
            .collect();
        LineLayout {
            font_size: px(10.),
            width: px(10. * glyphs.len() as f32),
            runs: vec![ShapedRun {
                font_id: FontId(0),
                glyphs,
            }],
            len: text.len(),
            ..LineLayout::default()
        }
    }

    /// A laid-out line wraps between words, in any script, not inside one.
    #[test]
    fn laid_out_lines_wrap_between_words_in_any_script() {
        for (text, first_word) in [
            ("αβγδ εζηθ", "αβγδ "),
            ("שלום עולם", "שלום "),
            ("क नमस्ते", "क "),
            ("你好世界你好", "你好世界你"),
        ] {
            let layout = line_of(text);
            let boundaries = layout.compute_wrap_boundaries(text, px(55.), None);
            let at = boundaries
                .first()
                .map(|boundary| layout.runs[0].glyphs[boundary.glyph_ix].index);
            assert_eq!(at, Some(first_word.len()), "{text}");
        }
    }

    /// `glyphs` (index, x) laid out on a line `width` wide over `len` bytes.
    fn laid_out(glyphs: &[(usize, f32)], width: f32, len: usize) -> LineLayout {
        LineLayout {
            font_size: px(10.),
            width: px(width),
            runs: vec![ShapedRun {
                font_id: FontId(0),
                glyphs: glyphs
                    .iter()
                    .map(|&(index, x)| ShapedGlyph {
                        id: GlyphId(1),
                        position: point(px(x), px(0.)),
                        index,
                        is_emoji: false,
                    })
                    .collect(),
            }],
            len,
            ..LineLayout::default()
        }
    }

    /// In a right-to-left run (here "abאבג", drawn a b ג ב א), each
    /// letter's text starts at its right: the caret, hit testing and the
    /// nearest boundary follow the letters, not their order on screen.
    #[test]
    fn carets_and_hits_follow_right_to_left_text() {
        let line = laid_out(&[(0, 0.), (1, 10.), (6, 20.), (4, 30.), (2, 40.)], 50., 8);
        assert_eq!(line.x_for_index(0), px(0.));
        assert_eq!(line.x_for_index(1), px(10.));
        // א starts at its right, ב at its right (א's left), ג likewise.
        assert_eq!(line.x_for_index(2), px(50.));
        assert_eq!(line.x_for_index(4), px(40.));
        assert_eq!(line.x_for_index(6), px(30.));
        // The text ends after ג, at its left.
        assert_eq!(line.x_for_index(8), px(20.));

        assert_eq!(line.index_for_x(px(5.)), Some(0));
        assert_eq!(line.index_for_x(px(35.)), Some(4));
        assert_eq!(line.index_for_x(px(45.)), Some(2));
        assert_eq!(line.index_for_x(px(50.)), None);

        assert_eq!(line.closest_index_for_x(px(49.)), 2);
        assert_eq!(line.closest_index_for_x(px(42.)), 4);
        assert_eq!(line.closest_index_for_x(px(28.)), 6);
        assert_eq!(line.closest_index_for_x(px(11.)), 1);

        // Left to right alone, nothing changes.
        let ltr = laid_out(&[(0, 0.), (1, 10.), (2, 20.)], 30., 3);
        assert_eq!(ltr.x_for_index(2), px(20.));
        assert_eq!(ltr.x_for_index(3), px(30.));
        assert_eq!(ltr.closest_index_for_x(px(14.)), 1);
        assert_eq!(ltr.closest_index_for_x(px(16.)), 2);
        assert_eq!(ltr.closest_index_for_x(px(99.)), 3);
        assert_eq!(ltr.index_for_x(px(25.)), Some(2));
    }
}
