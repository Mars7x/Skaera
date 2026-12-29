use crate::collections::HashMap;
use crate::{FontId, FontRun, LineLayout, Pixels, PlatformTextSystem, SharedString, TextRun, px};
use std::{iter, sync::Arc};

/// The Skaera line wrapper, used to wrap lines of text to a given width.
pub struct LineWrapper {
    platform_text_system: Arc<dyn PlatformTextSystem>,
    pub(crate) font_id: FontId,
    pub(crate) font_size: Pixels,
    /// The display's device pixels per logical pixel, which lines are
    /// laid out for (see `layout_line_scaled`).
    pub(crate) scale_factor: f32,
    cached_ascii_char_widths: [Option<Pixels>; 128],
    cached_other_char_widths: HashMap<char, Pixels>,
    /// Where each line was cut, by its text, width and suffix, and how
    /// wide it is laid out in its own fonts, if it was. A label is truncated
    /// again every frame it's drawn, and shaping it each time made pages of
    /// long names (Recent's) slow on every frame.
    truncations: HashMap<(SharedString, u32, String, Option<u32>), Option<usize>>,
    /// How wide the suffix last measured is, as every label has the same.
    suffix_width: Option<(String, Pixels)>,
    /// Lines shaped to truncate them, for tests.
    #[cfg(test)]
    shaped: usize,
}

/// How many truncations a wrapper remembers before starting over.
const TRUNCATIONS_KEPT: usize = 4096;

impl LineWrapper {
    /// The maximum indent that can be applied to a line.
    pub const MAX_INDENT: u32 = 256;

    pub(crate) fn new(
        font_id: FontId,
        font_size: Pixels,
        scale_factor: f32,
        text_system: Arc<dyn PlatformTextSystem>,
    ) -> Self {
        Self {
            platform_text_system: text_system,
            font_id,
            font_size,
            scale_factor,
            cached_ascii_char_widths: [None; 128],
            cached_other_char_widths: HashMap::default(),
            truncations: HashMap::default(),
            suffix_width: None,
            #[cfg(test)]
            shaped: 0,
        }
    }

    /// Wrap a line of text to the given width with this wrapper's font and font size.
    pub fn wrap_line<'a>(
        &'a mut self,
        fragments: &'a [LineFragment],
        wrap_width: Pixels,
    ) -> impl Iterator<Item = Boundary> + 'a {
        let mut width = px(0.);
        let mut first_non_whitespace_ix = None;
        let mut indent = None;
        let mut last_candidate_ix = 0;
        let mut last_candidate_width = px(0.);
        let mut last_wrap_ix = 0;
        let mut prev_c = '\0';
        let mut index = 0;
        let breaks = break_before_candidates(fragments);
        let mut candidates = fragments
            .iter()
            .flat_map(move |fragment| fragment.wrap_boundary_candidates())
            .zip(breaks)
            .peekable();
        iter::from_fn(move || {
            for (candidate, may_break) in candidates.by_ref() {
                let ix = index;
                index += candidate.len_utf8();
                let mut new_prev_c = prev_c;
                let item_width = match candidate {
                    WrapBoundaryCandidate::Char { character: c } => {
                        if c == '\n' {
                            continue;
                        }

                        // Where Unicode's line breaking (UAX #14) allows:
                        // after spaces, between ideographs, after hyphens,
                        // never inside a word of any script.
                        if may_break && first_non_whitespace_ix.is_some() {
                            last_candidate_ix = ix;
                            last_candidate_width = width;
                        }

                        if c != ' ' && first_non_whitespace_ix.is_none() {
                            first_non_whitespace_ix = Some(ix);
                        }

                        new_prev_c = c;

                        self.width_for_char(c)
                    }
                    WrapBoundaryCandidate::Element {
                        width: element_width,
                        ..
                    } => {
                        if prev_c == ' ' && first_non_whitespace_ix.is_some() {
                            last_candidate_ix = ix;
                            last_candidate_width = width;
                        }

                        if first_non_whitespace_ix.is_none() {
                            first_non_whitespace_ix = Some(ix);
                        }

                        element_width
                    }
                };

                width += item_width;
                if width > wrap_width && ix > last_wrap_ix {
                    if let (None, Some(first_non_whitespace_ix)) = (indent, first_non_whitespace_ix)
                    {
                        indent = Some(
                            Self::MAX_INDENT.min((first_non_whitespace_ix - last_wrap_ix) as u32),
                        );
                    }

                    if last_candidate_ix > 0 {
                        last_wrap_ix = last_candidate_ix;
                        width -= last_candidate_width;
                        last_candidate_ix = 0;
                    } else {
                        last_wrap_ix = ix;
                        width = item_width;
                    }

                    if let Some(indent) = indent {
                        width += self.width_for_char(' ') * indent as f32;
                    }

                    return Some(Boundary::new(last_wrap_ix, indent.unwrap_or(0)));
                }

                prev_c = new_prev_c;
            }

            None
        })
    }

    /// The narrowest width [`LineWrapper::wrap_line`] can wrap `text` to
    /// without cutting a word: its widest stretch between two places the
    /// wrapper may break (its widest word, with the spaces after it, which
    /// the wrapper counts toward a line). CSS's min-content width, which
    /// layout asks a text for to know how far it can shrink.
    pub fn min_content_width(&mut self, text: &str) -> Pixels {
        let mut widest = px(0.);
        for line in text.split('\n') {
            let mut breaks = break_opportunities(line).peekable();
            let mut width = px(0.);
            let mut started = false;
            for (ix, c) in line.char_indices() {
                while breaks.next_if(|at| *at < ix).is_some() {}
                // Where `wrap_line` may break, before `c`.
                if started && breaks.next_if_eq(&ix).is_some() {
                    widest = widest.max(width);
                    width = px(0.);
                }
                started |= c != ' ';
                width += self.width_for_char(c);
            }
            widest = widest.max(width);
        }
        widest
    }

    /// Truncate a line of text to the given width with this wrapper's font and font size.
    pub fn truncate_line(
        &mut self,
        line: SharedString,
        truncate_width: Pixels,
        truncation_suffix: &str,
        runs: &mut Vec<TextRun>,
    ) -> SharedString {
        self.truncate_from(line, 0, None, truncate_width, truncation_suffix, runs)
    }

    /// Truncate wrapped `text` after the line that starts at byte `start`,
    /// cutting that line to the given width. The lines before it stay whole.
    /// Text goes on past it if it's too wide, or if a newline ends it.
    /// `laid_out` is all of `text` on one line, if that's known already.
    pub(crate) fn truncate_from(
        &mut self,
        text: SharedString,
        start: usize,
        laid_out: Option<&LineLayout>,
        truncate_width: Pixels,
        truncation_suffix: &str,
        runs: &mut Vec<TextRun>,
    ) -> SharedString {
        // More after a newline: the line ends in the suffix though it may fit.
        // The first line too: measured with the lines after it end to end,
        // it was cut by their joined width.
        let newline = text[start..].find('\n');
        // What's laid out is all of the text, which is the line only when
        // the line is.
        let laid_out = laid_out.filter(|_| start == 0 && newline.is_none());
        let line = match newline {
            Some(end) => format!("{}{}", &text[start..start + end], truncation_suffix).into(),
            None if start == 0 => text.clone(),
            None => SharedString::from(text[start..].to_owned()),
        };
        let key = (
            line.clone(),
            f32::from(truncate_width).to_bits(),
            truncation_suffix.to_owned(),
            laid_out.map(|layout| f32::from(layout.width).to_bits()),
        );
        let truncate_ix = match self.truncations.get(&key) {
            Some(ix) => *ix,
            None => {
                let ix = self.truncation_index(&line, laid_out, truncate_width, truncation_suffix);
                if self.truncations.len() >= TRUNCATIONS_KEPT {
                    self.truncations.clear();
                }
                self.truncations.insert(key, ix);
                ix
            }
        };
        let cut = match (truncate_ix, newline) {
            (Some(ix), Some(end)) => start + ix.min(end),
            (Some(ix), None) => start + ix,
            (None, Some(end)) => start + end,
            (None, None) => return text,
        };
        let result = SharedString::from(format!("{}{}", &text[..cut], truncation_suffix));
        update_runs_after_truncation(&result, truncation_suffix, runs);
        result
    }

    /// Where `line` is cut to fit `truncate_width` with the suffix after
    /// it; None if it fits whole.
    fn truncation_index(
        &mut self,
        line: &str,
        laid_out: Option<&LineLayout>,
        truncate_width: Pixels,
        truncation_suffix: &str,
    ) -> Option<usize> {
        // Measured as one laid-out line, where letters sit at their
        // positions on the line. Summing each letter laid out alone added
        // the whole-pixel rounding of a line's end once per letter, a pixel
        // each, and cut labels that fit.
        let shaped;
        let layout = match laid_out {
            Some(layout) => layout,
            None => {
                #[cfg(test)]
                {
                    self.shaped += 1;
                }
                shaped = self.layout(line);
                &shaped
            }
        };
        let suffix_width = self.width_of_suffix(truncation_suffix);
        truncation_point(
            layout.width,
            line.char_indices()
                .map(|(ix, _)| (ix, layout.x_for_index(ix))),
            truncate_width,
            suffix_width,
        )
    }

    fn width_of_suffix(&mut self, suffix: &str) -> Pixels {
        if suffix.is_empty() {
            return px(0.);
        }
        if let Some((last, width)) = &self.suffix_width
            && last == suffix
        {
            return *width;
        }
        let width = self.layout(suffix).width;
        self.suffix_width = Some((suffix.to_owned(), width));
        width
    }

    #[inline(always)]
    fn width_for_char(&mut self, c: char) -> Pixels {
        if (c as u32) < 128 {
            if let Some(cached_width) = self.cached_ascii_char_widths[c as usize] {
                cached_width
            } else {
                let width = self.compute_width_for_char(c);
                self.cached_ascii_char_widths[c as usize] = Some(width);
                width
            }
        } else if let Some(cached_width) = self.cached_other_char_widths.get(&c) {
            *cached_width
        } else {
            let width = self.compute_width_for_char(c);
            self.cached_other_char_widths.insert(c, width);
            width
        }
    }

    /// How far `c` advances a line: the width of two of it less one's.
    /// A line's laid-out width (`laid_out_width`) has room added past its
    /// last letter for that letter drawn on the pixel grid; summed for each
    /// letter of a word, that made `min_content_width` about a pixel a
    /// letter too wide.
    fn compute_width_for_char(&self, c: char) -> Pixels {
        let mut buffer = [0; 8];
        let one = c.encode_utf8(&mut buffer).len();
        c.encode_utf8(&mut buffer[one..]);
        let two = std::str::from_utf8(&buffer[..2 * one]).unwrap_or_default();
        (self.layout(two).width - self.layout(&two[..one]).width).max(px(0.))
    }

    /// `text` laid out in the wrapper's font, as a window lays it out.
    fn layout(&self, text: &str) -> LineLayout {
        super::layout_line_scaled(
            self.platform_text_system.as_ref(),
            text,
            self.font_size,
            &[FontRun {
                len: text.len(),
                font_id: self.font_id,
            }],
            self.scale_factor,
        )
    }
}

/// The byte indices in `text` before which Unicode's line breaking
/// algorithm (UAX #14) allows a line to break, in order: after a space,
/// between ideographs, after a hyphen, but not inside a word, whatever its
/// script. Its end, and the forced breaks after newlines, aren't included.
pub(crate) fn break_opportunities(text: &str) -> impl Iterator<Item = usize> + '_ {
    unicode_linebreak::linebreaks(text).filter_map(move |(ix, opportunity)| {
        (opportunity == unicode_linebreak::BreakOpportunity::Allowed && ix < text.len())
            .then_some(ix)
    })
}

/// For each of `fragments`' wrap candidates in turn (characters, and
/// elements), whether a line may break before it: by UAX #14 for a
/// character, an element taken as an object in the text (U+FFFC), with a
/// break before an element only after a space.
fn break_before_candidates(fragments: &[LineFragment]) -> Vec<bool> {
    let mut text = String::new();
    let mut starts = Vec::new();
    let mut elements = Vec::new();
    for fragment in fragments {
        for candidate in fragment.wrap_boundary_candidates() {
            starts.push(text.len());
            match candidate {
                WrapBoundaryCandidate::Char { character } => {
                    elements.push(false);
                    text.push(character);
                }
                WrapBoundaryCandidate::Element { .. } => {
                    elements.push(true);
                    text.push('\u{FFFC}');
                }
            }
        }
    }
    let breaks: Vec<usize> = break_opportunities(&text).collect();
    starts
        .iter()
        .zip(&elements)
        .map(|(start, element)| {
            if *element {
                text[..*start].ends_with(' ')
            } else {
                breaks.binary_search(start).is_ok()
            }
        })
        .collect()
}

/// Where a line is cut to fit `truncate_width` with a suffix
/// `suffix_width` wide, from the line's laid-out width and where each
/// character starts on it: `None` when the whole line fits, else the byte
/// index to cut at. A line that fits as laid out is never cut.
pub fn truncation_point(
    line_width: Pixels,
    starts: impl Iterator<Item = (usize, Pixels)>,
    truncate_width: Pixels,
    suffix_width: Pixels,
) -> Option<usize> {
    if line_width.floor() <= truncate_width {
        return None;
    }
    let mut cut = 0;
    for (ix, x) in starts {
        if x + suffix_width < truncate_width {
            cut = ix;
        } else {
            break;
        }
    }
    Some(cut)
}

fn update_runs_after_truncation(result: &str, ellipsis: &str, runs: &mut Vec<TextRun>) {
    let mut truncate_at = result.len() - ellipsis.len();
    for (run_index, run) in runs.iter_mut().enumerate() {
        if run.len <= truncate_at {
            truncate_at -= run.len;
        } else {
            run.len = truncate_at + ellipsis.len();
            runs.truncate(run_index + 1);
            break;
        }
    }
}

/// A fragment of a line that can be wrapped.
pub enum LineFragment<'a> {
    /// A text fragment consisting of characters.
    Text {
        /// The text content of the fragment.
        text: &'a str,
    },
    /// A non-text element with a fixed width.
    Element {
        /// The width of the element in pixels.
        width: Pixels,
        /// The UTF-8 encoded length of the element.
        len_utf8: usize,
    },
}

impl<'a> LineFragment<'a> {
    /// Creates a new text fragment from the given text.
    pub fn text(text: &'a str) -> Self {
        LineFragment::Text { text }
    }

    /// Creates a new non-text element with the given width and UTF-8 encoded length.
    pub fn element(width: Pixels, len_utf8: usize) -> Self {
        LineFragment::Element { width, len_utf8 }
    }

    fn wrap_boundary_candidates(&self) -> impl Iterator<Item = WrapBoundaryCandidate> {
        let text = match self {
            LineFragment::Text { text } => text,
            LineFragment::Element { .. } => "\0",
        };
        text.chars().map(move |character| {
            if let LineFragment::Element { width, len_utf8 } = self {
                WrapBoundaryCandidate::Element {
                    width: *width,
                    len_utf8: *len_utf8,
                }
            } else {
                WrapBoundaryCandidate::Char { character }
            }
        })
    }
}

enum WrapBoundaryCandidate {
    Char { character: char },
    Element { width: Pixels, len_utf8: usize },
}

impl WrapBoundaryCandidate {
    pub fn len_utf8(&self) -> usize {
        match self {
            WrapBoundaryCandidate::Char { character } => character.len_utf8(),
            WrapBoundaryCandidate::Element { len_utf8: len, .. } => *len,
        }
    }
}

/// A boundary between two lines of text.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Boundary {
    /// The index of the last character in a line
    pub ix: usize,
    /// The indent of the next line.
    pub next_indent: u32,
}

impl Boundary {
    fn new(ix: usize, next_indent: u32) -> Self {
        Self { ix, next_indent }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Font, FontFeatures, FontStyle, FontWeight, Hsla, TestAppContext, TestDispatcher, font,
    };
    use rand::prelude::*;

    #[test]
    fn the_min_content_width_is_the_widest_word_wrapping_keeps_whole() {
        let mut wrapper = build_wrapper();
        let text = "a wrapper wraps at words";
        let widest = wrapper.min_content_width(text);
        let word = |wrapper: &mut LineWrapper, word: &str| {
            word.chars()
                .fold(px(0.), |width, c| width + wrapper.width_for_char(c))
        };
        assert_eq!(widest, word(&mut wrapper, "wrapper "));
        // Wrapped at it, every word stays whole ("at words" is as wide as
        // "wrapper " in this monospace font, so they share a line).
        let fragments = [LineFragment::text(text)];
        let breaks: Vec<usize> = wrapper
            .wrap_line(&fragments, widest)
            .map(|b| b.ix)
            .collect();
        assert_eq!(breaks, [2, 10, 16]);
        // Each line of several is measured alone.
        assert_eq!(
            wrapper.min_content_width("ab\nwrapper"),
            word(&mut wrapper, "wrapper")
        );
    }

    fn build_wrapper() -> LineWrapper {
        let dispatcher = TestDispatcher::new(StdRng::seed_from_u64(0));
        let cx = TestAppContext::build(dispatcher, None);
        let id = cx.text_system().resolve_font(&font("Mono"));
        LineWrapper::new(
            id,
            px(16.),
            1.,
            cx.text_system().platform_text_system.clone(),
        )
    }

    fn generate_test_runs(input_run_len: &[usize]) -> Vec<TextRun> {
        input_run_len
            .iter()
            .map(|run_len| TextRun {
                len: *run_len,
                font: Font {
                    family: "Dummy".into(),
                    features: FontFeatures::default(),
                    fallbacks: None,
                    weight: FontWeight::default(),
                    style: FontStyle::Normal,
                },
                color: Hsla::default(),
                background_color: None,
                underline: None,
                strikethrough: None,
            })
            .collect()
    }

    #[test]
    fn test_wrap_line() {
        let mut wrapper = build_wrapper();

        assert_eq!(
            wrapper
                .wrap_line(&[LineFragment::text("aa bbb cccc ddddd eeee")], px(72.))
                .collect::<Vec<_>>(),
            &[
                Boundary::new(7, 0),
                Boundary::new(12, 0),
                Boundary::new(18, 0)
            ],
        );
        assert_eq!(
            wrapper
                .wrap_line(&[LineFragment::text("aaa aaaaaaaaaaaaaaaaaa")], px(72.0))
                .collect::<Vec<_>>(),
            &[
                Boundary::new(4, 0),
                Boundary::new(11, 0),
                Boundary::new(18, 0)
            ],
        );
        assert_eq!(
            wrapper
                .wrap_line(&[LineFragment::text("     aaaaaaa")], px(72.))
                .collect::<Vec<_>>(),
            &[
                Boundary::new(7, 5),
                Boundary::new(9, 5),
                Boundary::new(11, 5),
            ]
        );
        assert_eq!(
            wrapper
                .wrap_line(
                    &[LineFragment::text("                            ")],
                    px(72.)
                )
                .collect::<Vec<_>>(),
            &[
                Boundary::new(7, 0),
                Boundary::new(14, 0),
                Boundary::new(21, 0)
            ]
        );
        assert_eq!(
            wrapper
                .wrap_line(&[LineFragment::text("          aaaaaaaaaaaaaa")], px(72.))
                .collect::<Vec<_>>(),
            &[
                Boundary::new(7, 0),
                Boundary::new(14, 3),
                Boundary::new(18, 3),
                Boundary::new(22, 3),
            ]
        );

        // Test wrapping multiple text fragments
        assert_eq!(
            wrapper
                .wrap_line(
                    &[
                        LineFragment::text("aa bbb "),
                        LineFragment::text("cccc ddddd eeee")
                    ],
                    px(72.)
                )
                .collect::<Vec<_>>(),
            &[
                Boundary::new(7, 0),
                Boundary::new(12, 0),
                Boundary::new(18, 0)
            ],
        );

        // Test wrapping with a mix of text and element fragments
        assert_eq!(
            wrapper
                .wrap_line(
                    &[
                        LineFragment::text("aa "),
                        LineFragment::element(px(20.), 1),
                        LineFragment::text(" bbb "),
                        LineFragment::element(px(30.), 1),
                        LineFragment::text(" cccc")
                    ],
                    px(72.)
                )
                .collect::<Vec<_>>(),
            &[
                Boundary::new(5, 0),
                Boundary::new(9, 0),
                Boundary::new(11, 0)
            ],
        );

        // Test with element at the beginning and text afterward
        assert_eq!(
            wrapper
                .wrap_line(
                    &[
                        LineFragment::element(px(50.), 1),
                        LineFragment::text(" aaaa bbbb cccc dddd")
                    ],
                    px(72.)
                )
                .collect::<Vec<_>>(),
            &[
                Boundary::new(2, 0),
                Boundary::new(7, 0),
                Boundary::new(12, 0),
                Boundary::new(17, 0)
            ],
        );

        // Test with a large element that forces wrapping by itself
        assert_eq!(
            wrapper
                .wrap_line(
                    &[
                        LineFragment::text("short text "),
                        LineFragment::element(px(100.), 1),
                        LineFragment::text(" more text")
                    ],
                    px(72.)
                )
                .collect::<Vec<_>>(),
            &[
                Boundary::new(6, 0),
                Boundary::new(11, 0),
                Boundary::new(12, 0),
                Boundary::new(18, 0)
            ],
        );
    }

    #[test]
    fn test_truncate_line() {
        let mut wrapper = build_wrapper();

        fn perform_test(
            wrapper: &mut LineWrapper,
            text: &'static str,
            result: &'static str,
            ellipsis: &str,
        ) {
            let dummy_run_lens = vec![text.len()];
            let mut dummy_runs = generate_test_runs(&dummy_run_lens);
            assert_eq!(
                wrapper.truncate_line(text.into(), px(220.), ellipsis, &mut dummy_runs),
                result
            );
            assert_eq!(dummy_runs.first().unwrap().len, result.len());
        }

        perform_test(
            &mut wrapper,
            "aa bbb cccc ddddd eeee ffff gggg",
            "aa bbb cccc ddddd eeee",
            "",
        );
        perform_test(
            &mut wrapper,
            "aa bbb cccc ddddd eeee ffff gggg",
            "aa bbb cccc ddddd eee…",
            "…",
        );
        perform_test(
            &mut wrapper,
            "aa bbb cccc ddddd eeee ffff gggg",
            "aa bbb cccc dddd......",
            "......",
        );
    }

    /// A label drawn again, frame after frame, is cut where it was
    /// without being shaped again; a new width or suffix measures afresh.
    #[test]
    fn truncating_the_same_label_again_reuses_the_cut() {
        let mut wrapper = build_wrapper();
        let text = "aa bbb cccc ddddd eeee ffff gggg";
        let cut = |wrapper: &mut LineWrapper, width: f32, suffix: &str| {
            let mut runs = generate_test_runs(&[text.len()]);
            let result = wrapper.truncate_line(text.into(), px(width), suffix, &mut runs);
            assert_eq!(runs[0].len, result.len());
            result
        };
        let first = cut(&mut wrapper, 220., "…");
        assert_eq!(first, "aa bbb cccc ddddd eee…");
        for _ in 0..10 {
            assert_eq!(cut(&mut wrapper, 220., "…"), first);
        }
        assert_eq!(wrapper.shaped, 1);
        assert_eq!(cut(&mut wrapper, 220., ""), "aa bbb cccc ddddd eeee");
        assert_ne!(cut(&mut wrapper, 120., "…"), first);
        assert_eq!(wrapper.shaped, 3);
        // A line that fits is remembered as fitting.
        cut(&mut wrapper, 2000., "…");
        assert_eq!(cut(&mut wrapper, 2000., "…"), text);
        assert_eq!(wrapper.shaped, 4);
    }

    /// A label that starts a text of several lines is cut at its own end
    /// or width, not by the width of all the lines end to end.
    #[test]
    fn the_first_of_several_lines_is_cut_at_its_newline() {
        let mut wrapper = build_wrapper();
        let mut cut = |text: &'static str, width: f32| {
            let mut runs = generate_test_runs(&[text.len()]);
            let cut = wrapper.truncate_line(text.into(), px(width), "…", &mut runs);
            assert_eq!(runs[0].len, cut.len());
            cut
        };
        assert_eq!(cut("aa bbb\ncccc ddddd eeee ffff gggg", 220.), "aa bbb…");
        assert_eq!(cut("aa bbb\nשלום", 2000.), "aa bbb…");
        assert_eq!(
            cut("aa bbb cccc ddddd eeee ffff gggg\nhh", 220.),
            "aa bbb cccc ddddd eee…"
        );
    }

    /// A label laid out already is cut by that, not laid out again.
    #[test]
    fn a_label_already_laid_out_is_cut_without_another() {
        let mut wrapper = build_wrapper();
        let text = SharedString::from("aa bbb cccc ddddd eeee ffff gggg");
        let laid_out = wrapper.layout(&text);
        let mut cut = |laid_out: Option<&LineLayout>| {
            let mut runs = generate_test_runs(&[text.len()]);
            let cut = wrapper.truncate_from(text.clone(), 0, laid_out, px(220.), "…", &mut runs);
            (cut, runs[0].len, wrapper.shaped)
        };
        let (first, len, shaped) = cut(Some(&laid_out));
        assert_eq!((first.as_ref(), shaped), ("aa bbb cccc ddddd eee…", 0));
        assert_eq!(cut(None), (first, len, 1));
    }

    #[test]
    fn test_truncate_multiple_runs() {
        let mut wrapper = build_wrapper();

        fn perform_test(
            wrapper: &mut LineWrapper,
            text: &'static str,
            result: &str,
            run_lens: &[usize],
            result_run_len: &[usize],
            line_width: Pixels,
        ) {
            let mut dummy_runs = generate_test_runs(run_lens);
            assert_eq!(
                wrapper.truncate_line(text.into(), line_width, "…", &mut dummy_runs),
                result
            );
            for (run, result_len) in dummy_runs.iter().zip(result_run_len) {
                assert_eq!(run.len, *result_len);
            }
        }
        // Case 0: Normal
        // Text: abcdefghijkl
        // Runs: Run0 { len: 12, ... }
        //
        // Truncate res: abcd… (truncate_at = 4)
        // Run res: Run0 { string: abcd…, len: 7, ... }
        perform_test(&mut wrapper, "abcdefghijkl", "abcd…", &[12], &[7], px(50.));
        // Case 1: Drop some runs
        // Text: abcdefghijkl
        // Runs: Run0 { len: 4, ... }, Run1 { len: 4, ... }, Run2 { len: 4, ... }
        //
        // Truncate res: abcdef… (truncate_at = 6)
        // Runs res: Run0 { string: abcd, len: 4, ... }, Run1 { string: ef…, len:
        // 5, ... }
        perform_test(
            &mut wrapper,
            "abcdefghijkl",
            "abcdef…",
            &[4, 4, 4],
            &[4, 5],
            px(70.),
        );
        // Case 2: Truncate at start of some run
        // Text: abcdefghijkl
        // Runs: Run0 { len: 4, ... }, Run1 { len: 4, ... }, Run2 { len: 4, ... }
        //
        // Truncate res: abcdefgh… (truncate_at = 8)
        // Runs res: Run0 { string: abcd, len: 4, ... }, Run1 { string: efgh, len:
        // 4, ... }, Run2 { string: …, len: 3, ... }
        perform_test(
            &mut wrapper,
            "abcdefghijkl",
            "abcdefgh…",
            &[4, 4, 4],
            &[4, 4, 3],
            px(90.),
        );
    }

    #[test]
    fn test_update_run_after_truncation() {
        fn perform_test(result: &str, run_lens: &[usize], result_run_lens: &[usize]) {
            let mut dummy_runs = generate_test_runs(run_lens);
            update_runs_after_truncation(result, "…", &mut dummy_runs);
            for (run, result_len) in dummy_runs.iter().zip(result_run_lens) {
                assert_eq!(run.len, *result_len);
            }
        }
        // Case 0: Normal
        // Text: abcdefghijkl
        // Runs: Run0 { len: 12, ... }
        //
        // Truncate res: abcd… (truncate_at = 4)
        // Run res: Run0 { string: abcd…, len: 7, ... }
        perform_test("abcd…", &[12], &[7]);
        // Case 1: Drop some runs
        // Text: abcdefghijkl
        // Runs: Run0 { len: 4, ... }, Run1 { len: 4, ... }, Run2 { len: 4, ... }
        //
        // Truncate res: abcdef… (truncate_at = 6)
        // Runs res: Run0 { string: abcd, len: 4, ... }, Run1 { string: ef…, len:
        // 5, ... }
        perform_test("abcdef…", &[4, 4, 4], &[4, 5]);
        // Case 2: Truncate at start of some run
        // Text: abcdefghijkl
        // Runs: Run0 { len: 4, ... }, Run1 { len: 4, ... }, Run2 { len: 4, ... }
        //
        // Truncate res: abcdefgh… (truncate_at = 8)
        // Runs res: Run0 { string: abcd, len: 4, ... }, Run1 { string: efgh, len:
        // 4, ... }, Run2 { string: …, len: 3, ... }
        perform_test("abcdefgh…", &[4, 4, 4], &[4, 4, 3]);
    }

    /// Lines break where UAX #14 allows, in any script: between words
    /// of Greek, Hebrew and Devanagari (never inside one, as for scripts
    /// the old list of word characters didn't know), and between any two
    /// ideographs.
    #[test]
    fn lines_break_between_words_in_any_script() {
        let mut wrapper = build_wrapper();
        let mut breaks = |text: &str, width: f32| -> Vec<usize> {
            wrapper
                .wrap_line(&[LineFragment::text(text)], px(width))
                .map(|boundary| boundary.ix)
                .collect()
        };
        // Each character is 9.6 wide in the test font.
        assert_eq!(breaks("αβγδ εζηθ", 60.), ["αβγδ ".len()]);
        assert_eq!(breaks("שלום עולם", 60.), ["שלום ".len()]);
        assert_eq!(breaks("क नमस्ते", 60.), ["क ".len()]);
        assert_eq!(breaks("你好世界你好", 40.), ["你好世界".len()]);
        // Hyphens and the end of a sentence break after them.
        assert_eq!(breaks("well-known", 60.), ["well-".len()]);
        assert_eq!(
            break_opportunities("Hello, world! 你好").collect::<Vec<_>>(),
            [7, 14, 17]
        );

        // The narrowest a text gets is its widest word, whatever its script.
        let word = |wrapper: &mut LineWrapper, word: &str| {
            word.chars()
                .fold(px(0.), |width, c| width + wrapper.width_for_char(c))
        };
        let widest = word(&mut wrapper, "नमस्ते");
        assert_eq!(wrapper.min_content_width("क नमस्ते"), widest);
        let one = word(&mut wrapper, "你");
        assert_eq!(wrapper.min_content_width("你好世界"), one);
    }

    // For compatibility with the test macro

    // These seem to vary wildly based on the text system.

    /// A label that fits as it's laid out, its letters' advances rounded to
    /// whole pixels, is never cut; laid out alone, each letter takes a whole
    /// pixel more than it sits apart on the line, so measuring a label by its
    /// letters seemed it wider than it is. (Moved here from Jellyfiche.)
    #[test]
    fn a_label_that_fits_as_laid_out_is_never_cut() {
        // Eighteen letters ("Keyboard shortcuts"), each 7.4 wide, laid out
        // on whole pixels: 7 apart.
        let advances = [7.4f32; 18];
        let exact: f32 = advances.iter().sum();
        let end_shift = advances.iter().map(|a| a.round()).sum::<f32>() - exact;
        let line = crate::laid_out_width(exact, end_shift);
        let alone: f32 = advances
            .iter()
            .map(|&a| crate::laid_out_width(a, a.round() - a))
            .sum();
        assert!(alone >= line + 17., "{alone} {line}");
        let starts = (0..18).map(|i| (i, px(i as f32 * 7.)));
        // Room for the line as laid out: whole.
        assert_eq!(
            truncation_point(px(line), starts.clone(), px(line), px(10.)),
            None
        );
        // Less: cut where the letters and the ellipsis fit.
        let cut = truncation_point(px(line), starts, px(line - 8.), px(10.)).unwrap();
        assert!(cut as f32 * 7. + 10. < line - 8.);
        assert!((cut + 1) as f32 * 7. + 10. >= line - 8.);
    }
}
