use crate::{
    App, Bounds, Half, Hsla, LineLayout, Pixels, Point, Result, SharedString, StrikethroughStyle,
    TextAlign, TextShadow, UnderlineStyle, Window, WrapBoundary, WrappedLineLayout, black, fill, point, px,
    size,
};
use smallvec::SmallVec;
use std::sync::Arc;

/// Set the text decoration for a run of text.
#[derive(Debug, Clone)]
pub struct DecorationRun {
    /// The length of the run in utf-8 bytes.
    pub len: u32,

    /// The color for this run
    pub color: Hsla,

    /// The background color for this run
    pub background_color: Option<Hsla>,

    /// The underline style for this run
    pub underline: Option<UnderlineStyle>,

    /// The strikethrough style for this run
    pub strikethrough: Option<StrikethroughStyle>,
}

/// A line of text that has been shaped and decorated.
#[derive(Clone, Default, Debug)]
pub struct ShapedLine {
    pub(crate) layout: Arc<LineLayout>,
    /// The text that was shaped for this line.
    pub text: SharedString,
    pub(crate) decoration_runs: SmallVec<[DecorationRun; 32]>,
}

crate::util::derefs!([] ShapedLine => layout: Arc<LineLayout>);

impl ShapedLine {
    /// The length of the line in utf-8 bytes.
    #[allow(clippy::len_without_is_empty)]
    pub fn len(&self) -> usize {
        self.layout.len
    }

    /// Paint the line of text to the window.
    pub fn paint(
        &self,
        origin: Point<Pixels>,
        line_height: Pixels,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<()> {
        if let Some(shadow) = window.text_style().shadow {
            paint_line_shadow(
                origin,
                &self.layout,
                "",
                line_height,
                TextAlign::default(),
                None,
                &[],
                &shadow,
                window,
            )?;
        }
        paint_line(
            origin,
            &self.layout,
            "",
            line_height,
            TextAlign::default(),
            None,
            &self.decoration_runs,
            &[],
            window,
            cx,
        )?;

        Ok(())
    }

    /// Paints the line with its letters moved along it and sized as `spread`
    /// says, all still on its baseline: larger where a finger is, say. For the
    /// moment that lasts: letters are drawn on whole pixels, and lines under or
    /// through them, and shadows, aren't drawn.
    pub fn paint_spread(
        &self,
        origin: Point<Pixels>,
        line_height: Pixels,
        spread: Spread<'_>,
        window: &mut Window,
    ) -> Result<()> {
        paint_line_spread(origin, &self.layout, line_height, &self.decoration_runs, &[], spread, window)
    }

    /// Paint the background of the line to the window.
    pub fn paint_background(
        &self,
        origin: Point<Pixels>,
        line_height: Pixels,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<()> {
        paint_line_background(
            origin,
            &self.layout,
            "",
            line_height,
            TextAlign::default(),
            None,
            &self.decoration_runs,
            &[],
            window,
            cx,
        )?;

        Ok(())
    }
}

/// How [`ShapedLine::paint_spread`] lays out a row's letters: given the row
/// (0 for a line that doesn't wrap) and a place along it, where that place goes
/// and how large the letter there is drawn, 1 being its own size.
pub type Spread<'a> = &'a dyn Fn(usize, Pixels) -> (Pixels, f32);

/// A line of text that has been shaped, decorated, and wrapped by the text layout system.
#[derive(Clone, Default, Debug)]
pub struct WrappedLine {
    pub(crate) layout: Arc<WrappedLineLayout>,
    /// The text that was shaped for this line.
    pub text: SharedString,
    pub(crate) decoration_runs: SmallVec<[DecorationRun; 32]>,
}

crate::util::derefs!([] WrappedLine => layout: Arc<WrappedLineLayout>);

impl WrappedLine {
    /// The length of the underlying, unwrapped layout, in utf-8 bytes.
    #[allow(clippy::len_without_is_empty)]
    pub fn len(&self) -> usize {
        self.layout.len()
    }

    /// Paint this line of text to the window.
    pub fn paint(
        &self,
        origin: Point<Pixels>,
        line_height: Pixels,
        align: TextAlign,
        bounds: Option<Bounds<Pixels>>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<()> {
        let align_width = match bounds {
            Some(bounds) => Some(bounds.size.width),
            None => self.layout.wrap_width,
        };

        if let Some(shadow) = window.text_style().shadow {
            paint_line_shadow(
                origin,
                &self.layout.unwrapped_layout,
                &self.text,
                line_height,
                align,
                align_width,
                &self.wrap_boundaries,
                &shadow,
                window,
            )?;
        }
        paint_line(
            origin,
            &self.layout.unwrapped_layout,
            &self.text,
            line_height,
            align,
            align_width,
            &self.decoration_runs,
            &self.wrap_boundaries,
            window,
            cx,
        )?;

        Ok(())
    }

    /// [`ShapedLine::paint_spread`], over the line's rows, each from the left.
    pub fn paint_spread(
        &self,
        origin: Point<Pixels>,
        line_height: Pixels,
        spread: Spread<'_>,
        window: &mut Window,
    ) -> Result<()> {
        paint_line_spread(
            origin,
            &self.layout.unwrapped_layout,
            line_height,
            &self.decoration_runs,
            &self.wrap_boundaries,
            spread,
            window,
        )
    }

    /// Paint the background of line of text to the window.
    pub fn paint_background(
        &self,
        origin: Point<Pixels>,
        line_height: Pixels,
        align: TextAlign,
        bounds: Option<Bounds<Pixels>>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<()> {
        let align_width = match bounds {
            Some(bounds) => Some(bounds.size.width),
            None => self.layout.wrap_width,
        };

        paint_line_background(
            origin,
            &self.layout.unwrapped_layout,
            &self.text,
            line_height,
            align,
            align_width,
            &self.decoration_runs,
            &self.wrap_boundaries,
            window,
            cx,
        )?;

        Ok(())
    }
}

/// Paints the shadow of a line's glyphs (see [`TextShadow`]), all of them
/// before any of the line itself, so no glyph's shadow falls over its
/// neighbour. Glyphs go where [`paint_line`] puts them.
#[allow(clippy::too_many_arguments)]
fn paint_line_shadow(
    origin: Point<Pixels>,
    layout: &LineLayout,
    text: &str,
    line_height: Pixels,
    align: TextAlign,
    align_width: Option<Pixels>,
    wrap_boundaries: &[WrapBoundary],
    shadow: &TextShadow,
    window: &mut Window,
) -> Result<()> {
    let padding_top = (line_height - layout.ascent - layout.descent) / 2.;
    let baseline_offset = point(px(0.), padding_top + layout.ascent);
    let mut wraps = wrap_boundaries.iter().peekable();
    let width = align_width.unwrap_or(layout.width);
    let mut glyph_origin = point(
        aligned_origin_x(origin, width, px(0.0), &align, layout, text, wraps.peek()),
        origin.y,
    );
    let mut prev_glyph_position = Point::default();
    for (run_ix, run) in layout.runs.iter().enumerate() {
        for (glyph_ix, glyph) in run.glyphs.iter().enumerate() {
            glyph_origin.x += glyph.position.x - prev_glyph_position.x;
            if wraps.peek() == Some(&&WrapBoundary { run_ix, glyph_ix }) {
                wraps.next();
                glyph_origin.x =
                    aligned_origin_x(origin, width, glyph.position.x, &align, layout, text, wraps.peek());
                glyph_origin.y += line_height;
            }
            prev_glyph_position = glyph.position;
            if !glyph.is_emoji {
                window.paint_glyph_shadow(
                    glyph_origin + baseline_offset,
                    run.font_id,
                    glyph.id,
                    layout.font_size,
                    shadow,
                )?;
            }
        }
    }
    Ok(())
}

fn paint_line(
    origin: Point<Pixels>,
    layout: &LineLayout,
    text: &str,
    line_height: Pixels,
    align: TextAlign,
    align_width: Option<Pixels>,
    decoration_runs: &[DecorationRun],
    wrap_boundaries: &[WrapBoundary],
    window: &mut Window,
    cx: &mut App,
) -> Result<()> {
    let line_bounds = aligned_line_bounds(
        origin,
        layout,
        line_height * (wrap_boundaries.len() as f32 + 1.),
        align_width,
    );
    window.paint_layer(line_bounds, |window| {
        let padding_top = (line_height - layout.ascent - layout.descent) / 2.;
        let baseline_offset = point(px(0.), padding_top + layout.ascent);
        let mut decoration_runs = decoration_runs.iter();
        let mut wraps = wrap_boundaries.iter().peekable();
        let mut run_end = 0;
        let mut color = black();
        let mut current_underline: Option<(Point<Pixels>, UnderlineStyle)> = None;
        let mut current_strikethrough: Option<(Point<Pixels>, StrikethroughStyle)> = None;
        let text_system = cx.text_system().clone();
        let mut glyph_origin = point(
            aligned_origin_x(
                origin,
                align_width.unwrap_or(layout.width),
                px(0.0),
                &align,
                layout,
                text,
                wraps.peek(),
            ),
            origin.y,
        );
        let mut prev_glyph_position = Point::default();
        let mut max_glyph_size = size(px(0.), px(0.));
        for (run_ix, run) in layout.runs.iter().enumerate() {
            max_glyph_size = text_system.bounding_box(run.font_id, layout.font_size).size;

            for (glyph_ix, glyph) in run.glyphs.iter().enumerate() {
                glyph_origin.x += glyph.position.x - prev_glyph_position.x;
                if wraps.peek() == Some(&&WrapBoundary { run_ix, glyph_ix }) {
                    wraps.next();
                    if let Some((underline_origin, underline_style)) = current_underline.as_mut() {
                        if glyph_origin.x == underline_origin.x {
                            underline_origin.x -= max_glyph_size.width.half();
                        };
                        window.paint_underline(
                            *underline_origin,
                            glyph_origin.x - underline_origin.x,
                            underline_style,
                        );
                    }
                    if let Some((strikethrough_origin, strikethrough_style)) =
                        current_strikethrough.as_mut()
                    {
                        if glyph_origin.x == strikethrough_origin.x {
                            strikethrough_origin.x -= max_glyph_size.width.half();
                        };
                        window.paint_strikethrough(
                            *strikethrough_origin,
                            glyph_origin.x - strikethrough_origin.x,
                            strikethrough_style,
                        );
                    }

                    glyph_origin.x = aligned_origin_x(
                        origin,
                        align_width.unwrap_or(layout.width),
                        glyph.position.x,
                        &align,
                        layout,
                        text,
                        wraps.peek(),
                    );
                    glyph_origin.y += line_height;
                    // A decoration going on to the next line starts where
                    // that line does, aligned, not at the text's left.
                    if let Some((underline_origin, _)) = current_underline.as_mut() {
                        underline_origin.x = glyph_origin.x;
                        underline_origin.y += line_height;
                    }
                    if let Some((strikethrough_origin, _)) = current_strikethrough.as_mut() {
                        strikethrough_origin.x = glyph_origin.x;
                        strikethrough_origin.y += line_height;
                    }
                }
                prev_glyph_position = glyph.position;

                let mut finished_underline: Option<(Point<Pixels>, UnderlineStyle)> = None;
                let mut finished_strikethrough: Option<(Point<Pixels>, StrikethroughStyle)> = None;
                if glyph.index >= run_end {
                    let mut style_run = decoration_runs.next();

                    // ignore style runs that apply to a partial glyph
                    while let Some(run) = style_run {
                        if glyph.index < run_end + (run.len as usize) {
                            break;
                        }
                        run_end += run.len as usize;
                        style_run = decoration_runs.next();
                    }

                    if let Some(style_run) = style_run {
                        if let Some((_, underline_style)) = &mut current_underline
                            && style_run.underline.as_ref() != Some(underline_style)
                        {
                            finished_underline = current_underline.take();
                        }
                        if let Some(run_underline) = style_run.underline.as_ref() {
                            current_underline.get_or_insert((
                                point(
                                    glyph_origin.x,
                                    glyph_origin.y + baseline_offset.y + (layout.descent * 0.618),
                                ),
                                UnderlineStyle {
                                    color: Some(run_underline.color.unwrap_or(style_run.color)),
                                    thickness: run_underline.thickness,
                                    wavy: run_underline.wavy,
                                },
                            ));
                        }
                        if let Some((_, strikethrough_style)) = &mut current_strikethrough
                            && style_run.strikethrough.as_ref() != Some(strikethrough_style)
                        {
                            finished_strikethrough = current_strikethrough.take();
                        }
                        if let Some(run_strikethrough) = style_run.strikethrough.as_ref() {
                            current_strikethrough.get_or_insert((
                                point(
                                    glyph_origin.x,
                                    glyph_origin.y
                                        + (((layout.ascent * 0.5) + baseline_offset.y) * 0.5),
                                ),
                                StrikethroughStyle {
                                    color: Some(run_strikethrough.color.unwrap_or(style_run.color)),
                                    thickness: run_strikethrough.thickness,
                                },
                            ));
                        }

                        run_end += style_run.len as usize;
                        color = style_run.color;
                    } else {
                        run_end = layout.len;
                        finished_underline = current_underline.take();
                        finished_strikethrough = current_strikethrough.take();
                    }
                }

                if let Some((mut underline_origin, underline_style)) = finished_underline {
                    if underline_origin.x == glyph_origin.x {
                        underline_origin.x -= max_glyph_size.width.half();
                    };
                    window.paint_underline(
                        underline_origin,
                        glyph_origin.x - underline_origin.x,
                        &underline_style,
                    );
                }

                if let Some((mut strikethrough_origin, strikethrough_style)) =
                    finished_strikethrough
                {
                    if strikethrough_origin.x == glyph_origin.x {
                        strikethrough_origin.x -= max_glyph_size.width.half();
                    };
                    window.paint_strikethrough(
                        strikethrough_origin,
                        glyph_origin.x - strikethrough_origin.x,
                        &strikethrough_style,
                    );
                }

                let max_glyph_bounds = Bounds {
                    origin: glyph_origin,
                    size: max_glyph_size,
                };

                let content_mask = window.content_mask();
                if max_glyph_bounds.intersects(&content_mask.bounds) {
                    if glyph.is_emoji {
                        window.paint_emoji(
                            glyph_origin + baseline_offset,
                            run.font_id,
                            glyph.id,
                            layout.font_size,
                        )?;
                    } else {
                        window.paint_glyph(
                            glyph_origin + baseline_offset,
                            run.font_id,
                            glyph.id,
                            layout.font_size,
                            color,
                        )?;
                    }
                } else {
                    window.note_unseen();
                }
            }
        }

        // Where the last line ends, aligned as its glyphs are.
        let last_line_end_x = glyph_origin.x + layout.width - prev_glyph_position.x;

        if let Some((mut underline_start, underline_style)) = current_underline.take() {
            if last_line_end_x == underline_start.x {
                underline_start.x -= max_glyph_size.width.half()
            };
            window.paint_underline(
                underline_start,
                last_line_end_x - underline_start.x,
                &underline_style,
            );
        }

        if let Some((mut strikethrough_start, strikethrough_style)) = current_strikethrough.take() {
            if last_line_end_x == strikethrough_start.x {
                strikethrough_start.x -= max_glyph_size.width.half()
            };
            window.paint_strikethrough(
                strikethrough_start,
                last_line_end_x - strikethrough_start.x,
                &strikethrough_style,
            );
        }

        Ok(())
    })
}

fn paint_line_spread(
    origin: Point<Pixels>,
    layout: &LineLayout,
    line_height: Pixels,
    decoration_runs: &[DecorationRun],
    wrap_boundaries: &[WrapBoundary],
    spread: Spread<'_>,
    window: &mut Window,
) -> Result<()> {
    let rows = wrap_boundaries.len() as f32 + 1.;
    let bounds = Bounds::new(origin, size(layout.width, line_height * rows));
    let baseline = (line_height - layout.ascent - layout.descent) / 2. + layout.ascent;
    let glyphs: Vec<_> = layout
        .runs
        .iter()
        .enumerate()
        .flat_map(|(run_ix, run)| {
            let glyphs = run.glyphs.iter().enumerate();
            glyphs.map(move |(glyph_ix, glyph)| (WrapBoundary { run_ix, glyph_ix }, run.font_id, glyph))
        })
        .collect();
    let color_at = |index: usize| {
        let mut end = 0;
        let run = decoration_runs.iter().find(|run| {
            end += run.len as usize;
            index < end
        });
        run.or(decoration_runs.last()).map_or(black(), |run| run.color)
    };
    window.paint_layer(bounds, |window| {
        let (mut row, mut row_from) = (0, px(0.));
        // A letter and its marks go together, about their middle.
        for letter in glyphs.chunk_by(|(.., a), (.., b)| a.index == b.index) {
            let (at, _, first) = letter[0];
            if wrap_boundaries.contains(&at) {
                row += 1;
                row_from = first.position.x;
            }
            let left = first.position.x;
            let after = glyphs.partition_point(|(other, ..)| *other <= letter[letter.len() - 1].0);
            let right = glyphs.get(after).map_or(layout.width, |(.., next)| next.position.x);
            let middle = (left + right) / 2.;
            let (to, scale) = spread(row, middle - row_from);
            // In quarters of a point, to make no more sizes of it than show.
            let font_size = px((f32::from(layout.font_size) * scale * 4.).round() / 4.);
            for (_, font_id, glyph) in letter {
                let place = origin
                    + point(
                        to + (glyph.position.x - middle) * scale,
                        line_height * row as f32 + baseline,
                    );
                if glyph.is_emoji {
                    window.paint_emoji(place, *font_id, glyph.id, font_size)?;
                } else {
                    window.paint_glyph(place, *font_id, glyph.id, font_size, color_at(glyph.index))?;
                }
            }
        }
        Ok(())
    })
}

fn paint_line_background(
    origin: Point<Pixels>,
    layout: &LineLayout,
    text: &str,
    line_height: Pixels,
    align: TextAlign,
    align_width: Option<Pixels>,
    decoration_runs: &[DecorationRun],
    wrap_boundaries: &[WrapBoundary],
    window: &mut Window,
    cx: &mut App,
) -> Result<()> {
    let line_bounds = aligned_line_bounds(
        origin,
        layout,
        line_height * (wrap_boundaries.len() as f32 + 1.),
        align_width,
    );
    window.paint_layer(line_bounds, |window| {
        let mut decoration_runs = decoration_runs.iter();
        let mut wraps = wrap_boundaries.iter().peekable();
        let mut run_end = 0;
        let mut current_background: Option<(Point<Pixels>, Hsla)> = None;
        let text_system = cx.text_system().clone();
        let mut glyph_origin = point(
            aligned_origin_x(
                origin,
                align_width.unwrap_or(layout.width),
                px(0.0),
                &align,
                layout,
                text,
                wraps.peek(),
            ),
            origin.y,
        );
        let mut prev_glyph_position = Point::default();
        let mut max_glyph_size = size(px(0.), px(0.));
        for (run_ix, run) in layout.runs.iter().enumerate() {
            max_glyph_size = text_system.bounding_box(run.font_id, layout.font_size).size;

            for (glyph_ix, glyph) in run.glyphs.iter().enumerate() {
                glyph_origin.x += glyph.position.x - prev_glyph_position.x;

                if wraps.peek() == Some(&&WrapBoundary { run_ix, glyph_ix }) {
                    wraps.next();
                    if let Some((background_origin, background_color)) = current_background.as_mut()
                    {
                        if glyph_origin.x == background_origin.x {
                            background_origin.x -= max_glyph_size.width.half()
                        }
                        window.paint_quad(fill(
                            Bounds {
                                origin: *background_origin,
                                size: size(glyph_origin.x - background_origin.x, line_height),
                            },
                            *background_color,
                        ));
                    }

                    glyph_origin.x = aligned_origin_x(
                        origin,
                        align_width.unwrap_or(layout.width),
                        glyph.position.x,
                        &align,
                        layout,
                        text,
                        wraps.peek(),
                    );
                    glyph_origin.y += line_height;
                    // A background going on to the next line starts where
                    // that line does, aligned.
                    if let Some((background_origin, _)) = current_background.as_mut() {
                        background_origin.x = glyph_origin.x;
                        background_origin.y += line_height;
                    }
                }
                prev_glyph_position = glyph.position;

                let mut finished_background: Option<(Point<Pixels>, Hsla)> = None;
                if glyph.index >= run_end {
                    let mut style_run = decoration_runs.next();

                    // ignore style runs that apply to a partial glyph
                    while let Some(run) = style_run {
                        if glyph.index < run_end + (run.len as usize) {
                            break;
                        }
                        run_end += run.len as usize;
                        style_run = decoration_runs.next();
                    }

                    if let Some(style_run) = style_run {
                        if let Some((_, background_color)) = &mut current_background
                            && style_run.background_color.as_ref() != Some(background_color)
                        {
                            finished_background = current_background.take();
                        }
                        if let Some(run_background) = style_run.background_color {
                            current_background.get_or_insert((
                                point(glyph_origin.x, glyph_origin.y),
                                run_background,
                            ));
                        }
                        run_end += style_run.len as usize;
                    } else {
                        run_end = layout.len;
                        finished_background = current_background.take();
                    }
                }

                if let Some((mut background_origin, background_color)) = finished_background {
                    let width = glyph_origin.x - background_origin.x;
                    if background_origin.x == glyph_origin.x {
                        background_origin.x -= max_glyph_size.width.half();
                    };
                    window.paint_quad(fill(
                        Bounds {
                            origin: background_origin,
                            size: size(width, line_height),
                        },
                        background_color,
                    ));
                }
            }
        }

        // Where the last line ends, aligned as its glyphs are.
        let last_line_end_x = glyph_origin.x + layout.width - prev_glyph_position.x;

        if let Some((mut background_origin, background_color)) = current_background.take() {
            if last_line_end_x == background_origin.x {
                background_origin.x -= max_glyph_size.width.half()
            };
            window.paint_quad(fill(
                Bounds {
                    origin: background_origin,
                    size: size(last_line_end_x - background_origin.x, line_height),
                },
                background_color,
            ));
        }

        Ok(())
    })
}

/// The bounds a line's glyphs are painted in: `align_width` wide from
/// `origin` (where they're aligned within), widened to the line's own width
/// on both sides when it's wider, as aligned to the right or centre it
/// starts left of `origin`.
fn aligned_line_bounds(
    origin: Point<Pixels>,
    layout: &LineLayout,
    height: Pixels,
    align_width: Option<Pixels>,
) -> Bounds<Pixels> {
    let align_width = align_width.unwrap_or(layout.width);
    let overflow = (layout.width - align_width).max(px(0.));
    Bounds::new(
        point(origin.x - overflow, origin.y),
        size(align_width.max(layout.width) + overflow, height),
    )
}

fn aligned_origin_x(
    origin: Point<Pixels>,
    align_width: Pixels,
    last_glyph_x: Pixels,
    align: &TextAlign,
    layout: &LineLayout,
    text: &str,
    wrap_boundary: Option<&&WrapBoundary>,
) -> Pixels {
    let end_of_line = if let Some(WrapBoundary { run_ix, glyph_ix }) = wrap_boundary {
        // The spaces a line breaks at hang past its end: counted, they'd hold
        // its words off the right by their width, and off the middle by half.
        let mut end = &layout.runs[*run_ix].glyphs[*glyph_ix];
        let before = layout.runs[..*run_ix].iter().flat_map(|run| &run.glyphs);
        let before = before.chain(&layout.runs[*run_ix].glyphs[..*glyph_ix]);
        for glyph in before.rev() {
            let letter = text.get(glyph.index..).and_then(|rest| rest.chars().next());
            if glyph.position.x <= last_glyph_x || !letter.is_some_and(char::is_whitespace) {
                break;
            }
            end = glyph;
        }
        end.position.x
    } else {
        layout.width
    };

    let line_width = end_of_line - last_glyph_x;

    match align {
        TextAlign::Left => origin.x,
        TextAlign::Center => (origin.x * 2.0 + align_width - line_width) / 2.0,
        TextAlign::Right => origin.x + align_width - line_width,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FontId, GlyphId, ShapedGlyph, ShapedRun};

    /// A line's paint bounds hold its glyphs wherever they're aligned: in
    /// the room it's aligned in, and past its left when it's wider than
    /// that room (aligned right or centred, it starts left of the origin).
    #[test]
    fn a_lines_bounds_hold_its_aligned_glyphs() {
        let layout = LineLayout {
            width: px(40.),
            ..LineLayout::default()
        };
        let origin = point(px(100.), px(0.));
        let within = aligned_line_bounds(origin, &layout, px(20.), Some(px(200.)));
        assert_eq!(within.left(), px(100.));
        assert_eq!(within.right(), px(300.));
        // Aligned right in 200, the glyphs are at 260 to 300, inside.
        let right = aligned_origin_x(origin, px(200.), px(0.), &TextAlign::Right, &layout, "", None);
        assert!(right >= within.left() && right + layout.width <= within.right());

        let narrow = aligned_line_bounds(origin, &layout, px(20.), Some(px(10.)));
        let right = aligned_origin_x(origin, px(10.), px(0.), &TextAlign::Right, &layout, "", None);
        let centre = aligned_origin_x(origin, px(10.), px(0.), &TextAlign::Center, &layout, "", None);
        for start in [origin.x, right, centre] {
            assert!(start >= narrow.left() && start + layout.width <= narrow.right());
        }
    }

    /// A line that wraps ends at its last word, not the space after it.
    #[test]
    fn the_space_a_line_breaks_at_hangs_past_its_end() {
        let text = "ab cd";
        let glyph = |at: usize| ShapedGlyph {
            id: GlyphId(1),
            position: point(px(at as f32 * 10.), px(0.)),
            index: at,
            is_emoji: false,
        };
        let layout = LineLayout {
            width: px(50.),
            runs: vec![ShapedRun { font_id: FontId(0), glyphs: (0..5).map(glyph).collect() }],
            ..LineLayout::default()
        };
        let boundary = &WrapBoundary { run_ix: 0, glyph_ix: 3 };
        let start = |align| {
            let origin = point(px(100.), px(0.));
            aligned_origin_x(origin, px(60.), px(0.), &align, &layout, text, Some(&boundary))
        };
        assert_eq!(start(TextAlign::Left), px(100.));
        assert_eq!(start(TextAlign::Center), px(120.));
        assert_eq!(start(TextAlign::Right), px(140.));
    }
}
