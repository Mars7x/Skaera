use crate::util::ResultExt;
use crate::{
    ActiveTooltip, AnyView, App, Bounds, DispatchPhase, Element, ElementId, GlobalElementId,
    HighlightStyle, Hitbox, HitboxBehavior, IntoElement, LayoutId, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, SharedString, Size, TextOverflow, TextRun, TextStyle, TooltipId,
    WhiteSpace, Window, WrappedLine, WrappedLineLayout, px, register_tooltip_mouse_handlers,
    set_tooltip_on_window,
};
use anyhow::Context as _;
use smallvec::SmallVec;
use std::{
    cell::{Cell, RefCell},
    mem,
    ops::{Deref, DerefMut, Range},
    rc::Rc,
    sync::Arc,
};

/// An [`Element`] that renders text.
///
/// In general, [`Text`] objects should be created via the [`text`] macro:
/// ```rust
/// # use skaera::*;
/// # fn render() -> impl IntoElement {
/// div().child(text!("hello"))
/// # }
/// ```
/// ## IDs and Accessibility
///
/// [`Text`] elements have an ID. This ID is primarily used to produce nodes in
/// the accessibility tree, which allows the text to be visible to screen
/// readers and other assistive technologies.
///
/// This ID is stable across frames. If the same text, with the same ID, is
/// present in two consecutive frames, no updates are reported to the screen
/// reader. If the text changes, but the ID stays the same, then the screen
/// reader will be notified that a text node's content has changed. **However**,
/// if the ID changes, then the screen reader will be notified that a node has
/// been removed, and a new node has been added.
///
/// When using the [`text`] macro, each invocation of the macro will get a
/// unique ID, derived from its position in the source code (filename, line, and
/// column). For example:
/// ```rust
/// # use skaera::*;
/// let x = text!("hello");
/// let y = text!("hello");
/// // not equal, because different `text!` invocations produced them
/// assert_ne!(x.id(), y.id());
///
/// fn make_text(s: &str) -> Text { text!(s) }
/// let x = make_text("hello");
/// let y = make_text("hello");
/// // equal, because the same `text!` invocation produced them
/// assert_eq!(x.id(), y.id());
/// ```
/// When the contents of an invocation of [`text`] do not change, this
/// distinction is less relevant (with the caveat that you still need to take
/// care to ensure that duplicate IDs do not appear).
///
/// However, when a [`text`] invocation's argument *does* change, you should
/// consider whether this change should be reported as a node "updating its
/// contents", or an old node being destroyed and a new node being created.
#[derive(Debug, Clone)]
pub struct Text {
    id: Option<ElementId>,
    text: SharedString,
}

impl Text {
    /// Create a new [`Text`] element with a specific ID.
    ///
    /// If you want a unique ID to be assigned automatically, use the [`text`]
    /// macro. The docs for [`Text`] have more detail about choosing IDs.
    #[inline]
    pub const fn new(id: ElementId, text: SharedString) -> Self {
        Self { id: Some(id), text }
    }

    /// Create a new [`Text`] element that is inaccessible to screen readers.
    ///
    /// In order for text to be accessible to screen readers, it must have an ID
    /// provided. If you want text to be accessible, either use [`text`] to have
    /// an ID automatically assigned, or use [`Text::new`] to manually assign an
    /// ID.
    ///
    /// This function is intended for use inside custom UI components, where
    /// accessible properties may be set on parent containers.
    #[inline]
    pub const fn new_inaccessible(text: SharedString) -> Self {
        Self { id: None, text }
    }

    /// The ID of this [`Text`] element.
    #[inline]
    pub const fn id(&self) -> Option<&ElementId> {
        self.id.as_ref()
    }

    /// Produce a new [`Text`] with the given `id`.
    pub fn with_id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = Some(id.into());
        self
    }

    /// The text that this [`Text`] element will display.
    #[inline]
    pub const fn text(&self) -> &SharedString {
        &self.text
    }
}

impl Deref for Text {
    type Target = SharedString;
    fn deref(&self) -> &Self::Target {
        &self.text
    }
}

impl DerefMut for Text {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.text
    }
}

/// Trivial hash function for the location information produced by the [`text`]
/// macro. Not covered by semver guarantees. Performance is not particularly
/// significant because it's only used on small strings in const contexts.
#[doc(hidden)]
pub const fn __hash_text_macro_location_unstable_do_not_use(s: &'static str) -> u64 {
    const BASIS: u64 = 0xcbf29ce484222325;
    const PRIME: u64 = 0x100000001b3;

    let bytes = s.as_bytes();
    let mut hash = BASIS;
    let mut i = 0;
    while i < bytes.len() {
        hash ^= bytes[i] as u64;
        hash = hash.wrapping_mul(PRIME);
        i += 1;
    }
    hash
}

/// Create a new [`Text`] element.
///
/// ```rust
/// # use skaera::*;
/// let a = text!("hello");
/// let b = text!(id = "farewell-message", "hello");
///
/// ```
///
/// Text created with this macro is *accessible*. The macro generates an ID
/// based on the source location. See the docs for [`Text`] for a more in-depth
/// explanation of the significance of the ID of a [`Text`] element.
#[macro_export]
macro_rules! text {
    (id = $id:expr, $text:expr) => {{ $crate::Text::new($id.into(), $text.into()) }};
    ($text:expr) => {{
        const ID: &'static str = concat!(file!(), "/", line!(), ":", column!());
        const HASH: u64 = $crate::__hash_text_macro_location_unstable_do_not_use(ID);
        $crate::Text::new($crate::ElementId::Integer(HASH), $text.into())
    }};
}

impl IntoElement for Text {
    type Element = Self;
    #[inline]
    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for Text {
    type RequestLayoutState = TextLayout;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        self.id.clone()
    }

    fn a11y_role(&self) -> Option<accesskit::Role> {
        if self.id.is_some() {
            Some(accesskit::Role::Label)
        } else {
            None
        }
    }

    fn write_a11y_info(&self, node: &mut accesskit::Node) {
        node.set_value(self.text.to_string());
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        <SharedString as Element>::request_layout(&mut self.text, id, window, cx)
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        bounds: Bounds<Pixels>,
        request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        <SharedString as Element>::prepaint(&mut self.text, id, bounds, request_layout, window, cx)
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        bounds: Bounds<Pixels>,
        request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        <SharedString as Element>::paint(
            &mut self.text,
            id,
            bounds,
            request_layout,
            prepaint,
            window,
            cx,
        );
    }
}

impl Element for &'static str {
    type RequestLayoutState = TextLayout;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let state = TextLayout::default();
        let layout_id = state.layout(SharedString::from(*self), None, window, cx);
        (layout_id, state)
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        bounds: Bounds<Pixels>,
        text_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) {
        text_layout.prepaint(bounds, self, window, cx)
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _bounds: Bounds<Pixels>,
        text_layout: &mut TextLayout,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        text_layout.paint(self, window, cx)
    }
}

impl IntoElement for &'static str {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl IntoElement for String {
    type Element = SharedString;

    fn into_element(self) -> Self::Element {
        self.into()
    }
}

impl Element for SharedString {
    type RequestLayoutState = TextLayout;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let state = TextLayout::default();
        let layout_id = state.layout(self.clone(), None, window, cx);
        (layout_id, state)
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        bounds: Bounds<Pixels>,
        text_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) {
        text_layout.prepaint(bounds, self.as_ref(), window, cx)
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _bounds: Bounds<Pixels>,
        text_layout: &mut Self::RequestLayoutState,
        _: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        text_layout.paint(self.as_ref(), window, cx)
    }
}

impl IntoElement for SharedString {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

/// Renders text with runs of different styles.
///
/// Callers are responsible for setting the correct style for each run.
/// For text with a uniform style, you can usually avoid calling this constructor
/// and just pass text directly.
pub struct StyledText {
    text: SharedString,
    runs: Option<Vec<TextRun>>,
    delayed_highlights: Option<Vec<(Range<usize>, HighlightStyle)>>,
    layout: TextLayout,
}

impl StyledText {
    /// Construct a new styled text element from the given string.
    pub fn new(text: impl Into<SharedString>) -> Self {
        StyledText {
            text: text.into(),
            runs: None,
            delayed_highlights: None,
            layout: TextLayout::default(),
        }
    }

    /// Get the layout for this element. This can be used to map indices to pixels and vice versa.
    pub fn layout(&self) -> &TextLayout {
        &self.layout
    }

    /// Set the styling attributes for the given text, as well as
    /// as any ranges of text that have had their style customized.
    pub fn with_default_highlights(
        self,
        default_style: &TextStyle,
        highlights: impl IntoIterator<Item = (Range<usize>, HighlightStyle)>,
    ) -> Self {
        debug_assert!(
            self.delayed_highlights.is_none(),
            "Can't use `with_default_highlights` and `with_highlights`"
        );
        let runs = Self::compute_runs(&self.text, default_style, highlights);
        self.with_runs(runs)
    }

    /// Set the styling attributes for the given text, as well as
    /// as any ranges of text that have had their style customized.
    pub fn with_highlights(
        mut self,
        highlights: impl IntoIterator<Item = (Range<usize>, HighlightStyle)>,
    ) -> Self {
        debug_assert!(
            self.runs.is_none(),
            "Can't use `with_highlights` and `with_default_highlights`"
        );
        self.delayed_highlights = Some(
            highlights
                .into_iter()
                .inspect(|(run, _)| {
                    debug_assert!(self.text.is_char_boundary(run.start));
                    debug_assert!(self.text.is_char_boundary(run.end));
                })
                .collect::<Vec<_>>(),
        );
        self
    }

    fn compute_runs(
        text: &str,
        default_style: &TextStyle,
        highlights: impl IntoIterator<Item = (Range<usize>, HighlightStyle)>,
    ) -> Vec<TextRun> {
        let mut runs = Vec::new();
        let mut ix = 0;
        for (range, highlight) in highlights {
            if ix < range.start {
                debug_assert!(text.is_char_boundary(range.start));
                runs.push(default_style.clone().to_run(range.start - ix));
            }
            debug_assert!(text.is_char_boundary(range.end));
            runs.push(
                default_style
                    .clone()
                    .highlight(highlight)
                    .to_run(range.len()),
            );
            ix = range.end;
        }
        if ix < text.len() {
            runs.push(default_style.to_run(text.len() - ix));
        }
        runs
    }

    /// Set the text runs for this piece of text.
    pub fn with_runs(mut self, runs: Vec<TextRun>) -> Self {
        let mut text = &**self.text;
        for run in &runs {
            text = text.get(run.len..).expect("invalid text run");
        }
        assert!(text.is_empty(), "invalid text run");
        self.runs = Some(runs);
        self
    }
}

impl Element for StyledText {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let runs = self.runs.take().or_else(|| {
            self.delayed_highlights.take().map(|delayed_highlights| {
                Self::compute_runs(&self.text, &window.text_style(), delayed_highlights)
            })
        });

        let layout_id = self.layout.layout(self.text.clone(), runs, window, cx);
        (layout_id, ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.layout.prepaint(bounds, &self.text, window, cx)
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        _: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.layout.paint(&self.text, window, cx)
    }
}

impl IntoElement for StyledText {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

/// The Layout for TextElement. This can be used to map indices to pixels and vice versa.
#[derive(Default, Clone)]
pub struct TextLayout(
    Rc<RefCell<Option<TextLayoutInner>>>,
    Rc<RefCell<Option<TextInputs>>>,
);

#[derive(Clone)]
struct TextLayoutInner {
    len: usize,
    lines: SmallVec<[WrappedLine; 1]>,
    line_height: Pixels,
    wrap_width: Option<Pixels>,
    /// The width the text was cut to, if it was: a layout cut to another
    /// width (or not cut, measured before its width was known) can't be
    /// reused for this one.
    truncate_width: Option<Pixels>,
    size: Option<Size<Pixels>>,
    bounds: Option<Bounds<Pixels>>,
    /// The runs the lines were shaped with, colours and all: a layout kept
    /// from the last frame for text now in other colours is shaped again.
    runs: Runs,
}

/// A text's runs. Nearly every text has one, kept inline so laying it out
/// each frame takes no allocation for them.
type Runs = SmallVec<[TextRun; 1]>;

/// What a text is measured from.
struct TextInputs {
    text: SharedString,
    runs: Runs,
    text_style: TextStyle,
    font_size: Pixels,
    line_height: Pixels,
}

/// What a text's size depends on: the same in a later frame, its layout
/// node and measurement are reused (`taffy.rs`).
#[derive(PartialEq)]
struct TextKey {
    text: SharedString,
    /// Each run's length and font; its colour and decorations take no room.
    runs: SmallVec<[(usize, crate::Font); 1]>,
    font_size: Pixels,
    line_height: Pixels,
    white_space: WhiteSpace,
    text_overflow: Option<TextOverflow>,
    line_clamp: Option<usize>,
}

/// Where `line`, drawn at `origin` in `bounds`, fades out: the end of its
/// last row, if that runs past the edge.
fn fade_zone(
    line: &WrappedLine,
    origin: Point<Pixels>,
    line_height: Pixels,
    bounds: Bounds<Pixels>,
) -> Option<Bounds<Pixels>> {
    let layout = &line.layout.unwrapped_layout;
    let wraps = &line.layout.wrap_boundaries;
    let row_start = wraps.last().map_or(px(0.), |wrap| {
        layout.runs[wrap.run_ix].glyphs[wrap.glyph_ix].position.x
    });
    if layout.width - row_start <= bounds.size.width + px(0.5) {
        return None;
    }
    let width = (line_height * 1.25).min(bounds.size.width / 2.);
    Some(Bounds {
        origin: crate::point(
            bounds.right() - width,
            origin.y + line_height * wraps.len() as f32,
        ),
        size: crate::size(width, line_height),
    })
}

/// Where the last of the `most` lines wrapped text may have starts, if it has
/// more than that; None if it all fits.
fn last_line_start(lines: &[WrappedLine], most: usize) -> Option<usize> {
    let mut paragraph = 0;
    let starts = lines.iter().flat_map(|line| {
        let start = paragraph;
        // And its newline.
        paragraph += line.text.len() + 1;
        let wraps = line.layout.wrap_boundaries.iter().map(move |at| {
            start + line.layout.unwrapped_layout.runs[at.run_ix].glyphs[at.glyph_ix].index
        });
        std::iter::once(start).chain(wraps)
    });
    let mut last = starts.skip(most - 1);
    let start = last.next()?;
    last.next().map(|_| start)
}

impl TextLayout {
    fn layout(
        &self,
        text: SharedString,
        runs: Option<Vec<TextRun>>,
        window: &mut Window,
        _: &mut App,
    ) -> LayoutId {
        let text_style = window.text_style();
        let font_size = text_style.font_size.to_pixels(window.rem_size());
        let line_height = text_style
            .line_height
            .to_pixels(font_size.into(), window.rem_size());

        let runs: Runs = match runs {
            Some(runs) => SmallVec::from_vec(runs),
            None => smallvec::smallvec![text_style.to_run(text.len())],
        };
        let key = TextKey {
            text: text.clone(),
            runs: runs.iter().map(|run| (run.len, run.font.clone())).collect(),
            font_size,
            line_height,
            white_space: text_style.white_space,
            text_overflow: text_style.text_overflow.clone(),
            line_clamp: text_style.line_clamp,
        };
        self.1.replace(Some(TextInputs {
            text,
            runs,
            text_style,
            font_size,
            line_height,
        }));

        let (layout_id, kept) = window.request_keyed_layout(
            Default::default(),
            Some(Box::new(key)),
            Some(self.0.clone() as Rc<dyn std::any::Any>),
            {
                let element_state = self.clone();
                move |known_dimensions, available_space, window, cx| {
                    element_state.measure(known_dimensions, available_space, window, cx)
                }
            },
        );
        // The same text laid out last frame: its measurement, which layout
        // won't ask for again while it holds. Its size holds whatever the
        // colours, but its lines are painted in those they were shaped with,
        // so text in other colours now is shaped again when it's placed
        // (`prepaint`), at its kept size.
        if let Some(kept) =
            kept.and_then(|kept| kept.downcast::<RefCell<Option<TextLayoutInner>>>().ok())
            && let Some(mut measured) = kept.borrow().clone()
        {
            let current = self
                .1
                .borrow()
                .as_ref()
                .is_some_and(|inputs| inputs.runs == measured.runs);
            if !current {
                measured.size = None;
            }
            self.0.replace(Some(measured));
        }
        layout_id
    }

    /// The text's size given `known_dimensions` and `available_space`, its
    /// lines kept for painting.
    fn measure(
        &self,
        known_dimensions: Size<Option<Pixels>>,
        available_space: Size<crate::AvailableSpace>,
        window: &mut Window,
        _cx: &mut App,
    ) -> Size<Pixels> {
        let inputs = self.1.borrow();
        let Some(TextInputs {
            text,
            runs,
            text_style,
            font_size,
            line_height,
        }) = inputs.as_ref()
        else {
            return Size::default();
        };
        let (font_size, line_height) = (*font_size, *line_height);
        // Taken from the window's pool (its scale's) only for what needs
        // one (the narrowest width, truncating), not for a size kept from
        // the last measure.
        let line_wrapper =
            |window: &Window| window.text_system().line_wrapper(text_style.font(), font_size);
        let wrap_width = if text_style.white_space == WhiteSpace::Normal {
            known_dimensions.width.or(match available_space.width {
                crate::AvailableSpace::Definite(x) => Some(x),
                // As narrow as it goes without cutting a word, as CSS's
                // min-content: measured unwrapped instead, a text couldn't
                // shrink below its whole line, and pushed the row or
                // column holding it wider than its parent.
                crate::AvailableSpace::MinContent if text_style.text_overflow.is_none() => {
                    Some(line_wrapper(window).min_content_width(text).ceil())
                }
                _ => None,
            })
        } else {
            None
        };

        let fades = text_style.text_overflow == Some(TextOverflow::Fade);
        let (truncate_width, truncation_suffix) =
            if let Some(text_overflow) = text_style.text_overflow.clone() {
                let width = known_dimensions.width.or(match available_space.width {
                    crate::AvailableSpace::Definite(x) => Some(x),
                    _ => None,
                });
                match text_overflow {
                    TextOverflow::Truncate(s) => (width, s),
                    // Whole, and faded where it's painted.
                    TextOverflow::Fade => (width, "".into()),
                }
            } else {
                (None, "".into())
            };

        // Measured last at the same width (or unwrapped both times): the
        // same size. A text wrapped at some width isn't the size it is
        // unwrapped, which layout asks for too.
        if let Some(text_layout) = self.0.borrow().as_ref()
            && text_layout.size.is_some()
            && wrap_width == text_layout.wrap_width
            && truncate_width == text_layout.truncate_width
        {
            return text_layout.size.unwrap();
        }

        // Truncating shortens the runs to the shortened text,
        // so each measurement works on a fresh copy. Layout measures
        // more than once (at the narrowest width first); shortening
        // the captured runs themselves left a later, wider layout
        // with runs covering only the first few letters, and the
        // rest of the text drawn in the default weight.
        let shaped_from = runs.clone();
        let mut runs = runs.clone();
        // Laid out whole first, on its one line: a label that fits is drawn so,
        // and one that doesn't is cut by where its letters are. It was laid
        // out only to be measured, and again to be drawn.
        let whole = truncate_width
            .filter(|_| !fades && wrap_width.is_none() && !text.contains('\n'))
            .and_then(|_| {
                let lines = window
                    .text_system()
                    .shape_text(text.clone(), font_size, &runs, None, None)
                    .log_err()?;
                Some(lines.into_iter().next()?.layout.unwrapped_layout.clone())
            });
        let fits = |width: &Pixels| {
            whole
                .as_ref()
                .is_some_and(|layout| layout.width.floor() <= *width)
        };
        let text = if let Some(truncate_width) =
            truncate_width.filter(|width| !fades && !fits(width))
        {
            // Text that wraps is cut on the last line it may have, once it's
            // known where that starts: a line wrapped at a word leaves room at
            // its end that the next can't use.
            let last_line = match (wrap_width, text_style.line_clamp) {
                (Some(_), Some(most @ 2..)) => window
                    .text_system()
                    .shape_text(text.clone(), font_size, &runs, wrap_width, None)
                    .log_err()
                    .and_then(|lines| last_line_start(&lines, most)),
                _ => Some(0),
            };
            match last_line {
                Some(start) => {
                    let mut cut = runs.to_vec();
                    let text = line_wrapper(window).truncate_from(
                        text.clone(),
                        start,
                        whole.as_deref(),
                        truncate_width,
                        &truncation_suffix,
                        &mut cut,
                    );
                    runs = SmallVec::from_vec(cut);
                    text
                }
                None => text.clone(),
            }
        } else {
            text.clone()
        };
        let len = text.len();

        let Some(lines) = window
            .text_system()
            .shape_text(
                text,
                font_size,
                &runs,
                wrap_width,            // Wrap if we know the width.
                text_style.line_clamp, // Limit the number of lines if line_clamp is set.
            )
            .log_err()
        else {
            self.0.replace(Some(TextLayoutInner {
                lines: Default::default(),
                len: 0,
                line_height,
                wrap_width,
                truncate_width,
                size: Some(Size::default()),
                bounds: None,
                runs: shaped_from,
            }));
            return Size::default();
        };

        let mut size: Size<Pixels> = Size::default();
        for line in &lines {
            let line_size = line.size(line_height);
            size.height += line_size.height;
            size.width = size.width.max(line_size.width).ceil();
        }
        if let Some(room) = truncate_width.filter(|_| fades) {
            size.width = size.width.min(room);
        }

        self.0.replace(Some(TextLayoutInner {
            lines,
            len,
            line_height,
            wrap_width,
            truncate_width,
            size: Some(size),
            bounds: None,
            runs: shaped_from,
        }));

        size
    }

    fn prepaint(&self, bounds: Bounds<Pixels>, text: &str, window: &mut Window, cx: &mut App) {
        // The lines kept are those of the text's last measurement,
        // which layout may have taken at other room than it gave the text in
        // the end (and, for a layout node reused from the last frame, didn't
        // take this frame at all). Lines that overflow the bounds, lines
        // wrapped narrower than the bounds (measured last at the narrowest
        // the text goes), or text cut shorter than they now allow, are laid
        // out again for them.
        let stale = self.0.borrow().as_ref().is_none_or(|measured| {
            measured.size.is_none_or(|size| {
                size.width > bounds.size.width + px(0.5)
                    || size.height > bounds.size.height + px(0.5)
                    || measured
                        .wrap_width
                        .is_some_and(|wrap| wrap + px(0.5) < bounds.size.width)
                    || (measured.truncate_width.is_some()
                        && size.width + px(0.5) < bounds.size.width)
            })
        });
        if stale {
            self.measure(
                Size {
                    width: Some(bounds.size.width),
                    height: None,
                },
                Size {
                    width: crate::AvailableSpace::Definite(bounds.size.width),
                    height: crate::AvailableSpace::MaxContent,
                },
                window,
                cx,
            );
        }
        let mut element_state = self.0.borrow_mut();
        let element_state = element_state
            .as_mut()
            .with_context(|| format!("measurement has not been performed on {text}"))
            .unwrap();
        element_state.bounds = Some(bounds);
    }

    fn paint(&self, text: &str, window: &mut Window, cx: &mut App) {
        let element_state = self.0.borrow();
        let element_state = element_state
            .as_ref()
            .with_context(|| format!("measurement has not been performed on {text}"))
            .unwrap();
        let bounds = element_state
            .bounds
            .with_context(|| format!("prepaint has not been performed on {text}"))
            .unwrap();

        let line_height = element_state.line_height;
        let mut line_origin = bounds.origin;
        let text_style = window.text_style();
        for line in &element_state.lines {
            line.paint_background(
                line_origin,
                line_height,
                text_style.text_align,
                Some(bounds),
                window,
                cx,
            )
            .log_err();
            let zone = (text_style.text_overflow == Some(TextOverflow::Fade))
                .then(|| fade_zone(line, line_origin, line_height, bounds))
                .flatten();
            window.with_text_fade(zone, |window| {
                line.paint(
                    line_origin,
                    line_height,
                    text_style.text_align,
                    Some(bounds),
                    window,
                    cx,
                )
                .log_err();
            });
            line_origin.y += line.size(line_height).height;
        }
    }

    /// Get the byte index into the input of the pixel position.
    pub fn index_for_position(&self, position: Point<Pixels>) -> Result<usize, usize> {
        let element_state = self.0.borrow();
        let element_state = element_state
            .as_ref()
            .expect("measurement has not been performed");
        let bounds = element_state
            .bounds
            .expect("prepaint has not been performed");

        if position.y < bounds.top() {
            return Err(0);
        }

        let line_height = element_state.line_height;
        let mut line_origin = bounds.origin;
        let mut line_start_ix = 0;
        for line in &element_state.lines {
            let line_bottom = line_origin.y + line.size(line_height).height;
            if position.y > line_bottom {
                line_origin.y = line_bottom;
                line_start_ix += line.len() + 1;
            } else {
                let position_within_line = position - line_origin;
                match line.index_for_position(position_within_line, line_height) {
                    Ok(index_within_line) => return Ok(line_start_ix + index_within_line),
                    Err(index_within_line) => return Err(line_start_ix + index_within_line),
                }
            }
        }

        Err(line_start_ix.saturating_sub(1))
    }

    /// Get the pixel position for the given byte index.
    pub fn position_for_index(&self, index: usize) -> Option<Point<Pixels>> {
        let element_state = self.0.borrow();
        let element_state = element_state
            .as_ref()
            .expect("measurement has not been performed");
        let bounds = element_state
            .bounds
            .expect("prepaint has not been performed");
        let line_height = element_state.line_height;

        let mut line_origin = bounds.origin;
        let mut line_start_ix = 0;

        for line in &element_state.lines {
            let line_end_ix = line_start_ix + line.len();
            if index < line_start_ix {
                break;
            } else if index > line_end_ix {
                line_origin.y += line.size(line_height).height;
                line_start_ix = line_end_ix + 1;
                continue;
            } else {
                let ix_within_line = index - line_start_ix;
                return Some(line_origin + line.position_for_index(ix_within_line, line_height)?);
            }
        }

        None
    }

    /// Retrieve the layout for the line containing the given byte index.
    pub fn line_layout_for_index(&self, index: usize) -> Option<Arc<WrappedLineLayout>> {
        let element_state = self.0.borrow();
        let element_state = element_state
            .as_ref()
            .expect("measurement has not been performed");
        let bounds = element_state
            .bounds
            .expect("prepaint has not been performed");
        let line_height = element_state.line_height;

        let mut line_origin = bounds.origin;
        let mut line_start_ix = 0;

        for line in &element_state.lines {
            let line_end_ix = line_start_ix + line.len();
            if index < line_start_ix {
                break;
            } else if index > line_end_ix {
                line_origin.y += line.size(line_height).height;
                line_start_ix = line_end_ix + 1;
                continue;
            } else {
                return Some(line.layout.clone());
            }
        }

        None
    }

    /// The bounds of this layout.
    pub fn bounds(&self) -> Bounds<Pixels> {
        self.0.borrow().as_ref().unwrap().bounds.unwrap()
    }

    /// The line height for this layout.
    pub fn line_height(&self) -> Pixels {
        self.0.borrow().as_ref().unwrap().line_height
    }

    /// The UTF-8 length of the underlying text.
    pub fn len(&self) -> usize {
        self.0.borrow().as_ref().unwrap().len
    }

    /// The text for this layout.
    pub fn text(&self) -> String {
        self.0
            .borrow()
            .as_ref()
            .unwrap()
            .lines
            .iter()
            .map(|s| s.text.to_string())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// The text for this layout (with soft-wraps as newlines)
    pub fn wrapped_text(&self) -> String {
        let mut lines = Vec::new();
        for wrapped in self.0.borrow().as_ref().unwrap().lines.iter() {
            let mut seen = 0;
            for boundary in wrapped.layout.wrap_boundaries.iter() {
                let index = wrapped.layout.unwrapped_layout.runs[boundary.run_ix].glyphs
                    [boundary.glyph_ix]
                    .index;

                lines.push(wrapped.text[seen..index].to_string());
                seen = index;
            }
            lines.push(wrapped.text[seen..].to_string());
        }

        lines.join("\n")
    }
}

/// A text element that can be interacted with.
pub struct InteractiveText {
    element_id: ElementId,
    text: StyledText,
    click_listener:
        Option<Box<dyn Fn(&[Range<usize>], InteractiveTextClickEvent, &mut Window, &mut App)>>,
    hover_listener: Option<Box<dyn Fn(Option<usize>, MouseMoveEvent, &mut Window, &mut App)>>,
    tooltip_builder: Option<Rc<dyn Fn(usize, &mut Window, &mut App) -> Option<AnyView>>>,
    tooltip_id: Option<TooltipId>,
    clickable_ranges: Vec<Range<usize>>,
}

struct InteractiveTextClickEvent {
    mouse_down_index: usize,
    mouse_up_index: usize,
}

#[doc(hidden)]
#[derive(Default)]
pub struct InteractiveTextState {
    mouse_down_index: Rc<Cell<Option<usize>>>,
    hovered_index: Rc<Cell<Option<usize>>>,
    active_tooltip: Rc<RefCell<Option<ActiveTooltip>>>,
}

/// InteractiveTest is a wrapper around StyledText that adds mouse interactions.
impl InteractiveText {
    /// Creates a new InteractiveText from the given text.
    pub fn new(id: impl Into<ElementId>, text: StyledText) -> Self {
        Self {
            element_id: id.into(),
            text,
            click_listener: None,
            hover_listener: None,
            tooltip_builder: None,
            tooltip_id: None,
            clickable_ranges: Vec::new(),
        }
    }

    /// on_click is called when the user clicks on one of the given ranges, passing the index of
    /// the clicked range.
    pub fn on_click(
        mut self,
        ranges: Vec<Range<usize>>,
        listener: impl Fn(usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.click_listener = Some(Box::new(move |ranges, event, window, cx| {
            for (range_ix, range) in ranges.iter().enumerate() {
                if range.contains(&event.mouse_down_index) && range.contains(&event.mouse_up_index)
                {
                    listener(range_ix, window, cx);
                }
            }
        }));
        self.clickable_ranges = ranges;
        self
    }

    /// on_hover is called when the mouse moves over a character within the text, passing the
    /// index of the hovered character, or None if the mouse leaves the text.
    pub fn on_hover(
        mut self,
        listener: impl Fn(Option<usize>, MouseMoveEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.hover_listener = Some(Box::new(listener));
        self
    }

    /// tooltip lets you specify a tooltip for a given character index in the string.
    pub fn tooltip(
        mut self,
        builder: impl Fn(usize, &mut Window, &mut App) -> Option<AnyView> + 'static,
    ) -> Self {
        self.tooltip_builder = Some(Rc::new(builder));
        self
    }
}

impl Element for InteractiveText {
    type RequestLayoutState = ();
    type PrepaintState = Hitbox;

    fn id(&self) -> Option<ElementId> {
        Some(self.element_id.clone())
    }

    fn a11y_role(&self) -> Option<accesskit::Role> {
        Some(accesskit::Role::Label)
    }

    fn write_a11y_info(&self, node: &mut accesskit::Node) {
        node.set_value(self.text.text.to_string());
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        self.text.request_layout(None, window, cx)
    }

    fn prepaint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        bounds: Bounds<Pixels>,
        state: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Hitbox {
        window.with_optional_element_state::<InteractiveTextState, _>(
            global_id,
            |interactive_state, window| {
                let mut interactive_state = interactive_state
                    .map(|interactive_state| interactive_state.unwrap_or_default());

                if let Some(interactive_state) = interactive_state.as_mut() {
                    if self.tooltip_builder.is_some() {
                        self.tooltip_id =
                            set_tooltip_on_window(&interactive_state.active_tooltip, window);
                    } else {
                        // If there is no longer a tooltip builder, remove the active tooltip.
                        interactive_state.active_tooltip.take();
                    }
                }

                self.text.prepaint(None, bounds, state, window, cx);
                let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
                (hitbox, interactive_state)
            },
        )
    }

    fn paint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        hitbox: &mut Hitbox,
        window: &mut Window,
        cx: &mut App,
    ) {
        let current_view = window.current_view();
        let text_layout = self.text.layout().clone();
        window.with_element_state::<InteractiveTextState, _>(
            global_id.unwrap(),
            |interactive_state, window| {
                let interactive_state = interactive_state.unwrap_or_default();
                if let Some(click_listener) = self.click_listener.take() {
                    let mouse_position = window.mouse_position();
                    if let Ok(ix) = text_layout.index_for_position(mouse_position)
                        && self
                            .clickable_ranges
                            .iter()
                            .any(|range| range.contains(&ix))
                    {
                        window.set_cursor_style(crate::CursorStyle::PointingHand, hitbox)
                    }

                    let text_layout = text_layout.clone();
                    let mouse_down = interactive_state.mouse_down_index.clone();
                    if let Some(mouse_down_index) = mouse_down.get() {
                        let hitbox = hitbox.clone();
                        let clickable_ranges = mem::take(&mut self.clickable_ranges);
                        window.on_mouse_event(
                            move |event: &MouseUpEvent, phase, window: &mut Window, cx| {
                                if phase == DispatchPhase::Bubble && hitbox.is_hovered(window) {
                                    if let Ok(mouse_up_index) =
                                        text_layout.index_for_position(event.position)
                                    {
                                        click_listener(
                                            &clickable_ranges,
                                            InteractiveTextClickEvent {
                                                mouse_down_index,
                                                mouse_up_index,
                                            },
                                            window,
                                            cx,
                                        )
                                    }

                                    mouse_down.take();
                                    window.refresh();
                                }
                            },
                        );
                    } else {
                        let hitbox = hitbox.clone();
                        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, _| {
                            if phase == DispatchPhase::Bubble
                                && hitbox.is_hovered(window)
                                && let Ok(mouse_down_index) =
                                    text_layout.index_for_position(event.position)
                            {
                                mouse_down.set(Some(mouse_down_index));
                                window.refresh();
                            }
                        });
                    }
                }

                window.on_mouse_event({
                    let hover_listener = self.hover_listener.take();
                    let hitbox = hitbox.clone();
                    let text_layout = text_layout.clone();
                    let hovered_index = interactive_state.hovered_index.clone();
                    move |event: &MouseMoveEvent, phase, window, cx| {
                        if phase == DispatchPhase::Bubble && hitbox.is_hovered(window) {
                            let current = hovered_index.get();
                            let updated = text_layout.index_for_position(event.position).ok();
                            if current != updated {
                                hovered_index.set(updated);
                                if let Some(hover_listener) = hover_listener.as_ref() {
                                    hover_listener(updated, event.clone(), window, cx);
                                }
                                cx.notify(current_view);
                            }
                        }
                    }
                });

                if let Some(tooltip_builder) = self.tooltip_builder.clone() {
                    let active_tooltip = interactive_state.active_tooltip.clone();
                    let build_tooltip = Rc::new({
                        let tooltip_is_hoverable = false;
                        let text_layout = text_layout.clone();
                        move |window: &mut Window, cx: &mut App| {
                            text_layout
                                .index_for_position(window.mouse_position())
                                .ok()
                                .and_then(|position| tooltip_builder(position, window, cx))
                                .map(|view| (view, tooltip_is_hoverable))
                        }
                    });

                    // Use bounds instead of testing hitbox since this is called during prepaint.
                    let check_is_hovered_during_prepaint = Rc::new({
                        let source_bounds = hitbox.bounds;
                        let text_layout = text_layout.clone();
                        let pending_mouse_down = interactive_state.mouse_down_index.clone();
                        move |window: &Window| {
                            text_layout
                                .index_for_position(window.mouse_position())
                                .is_ok()
                                && source_bounds.contains(&window.mouse_position())
                                && pending_mouse_down.get().is_none()
                        }
                    });

                    let check_is_hovered = Rc::new({
                        let hitbox = hitbox.clone();
                        let text_layout = text_layout.clone();
                        let pending_mouse_down = interactive_state.mouse_down_index.clone();
                        move |window: &Window| {
                            text_layout
                                .index_for_position(window.mouse_position())
                                .is_ok()
                                && hitbox.is_hovered(window)
                                && pending_mouse_down.get().is_none()
                        }
                    });

                    register_tooltip_mouse_handlers(
                        &active_tooltip,
                        self.tooltip_id,
                        build_tooltip,
                        check_is_hovered,
                        check_is_hovered_during_prepaint,
                        window,
                    );
                }

                self.text.paint(None, bounds, &mut (), &mut (), window, cx);

                ((), interactive_state)
            },
        );
    }
}

impl IntoElement for InteractiveText {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        self as skaera, Context, Hsla, IntoElement, ParentElement, Render, Styled, StyledText,
        TestAppContext, TextLayout, TextRun, Window, font, px, red,
    };
    use std::cell::RefCell;
    use std::rc::Rc;

    /// A label in a colour, keeping a handle on how it was laid out.
    struct Coloured {
        colour: Hsla,
        layout: Rc<RefCell<Option<TextLayout>>>,
    }

    impl Render for Coloured {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let label = "Library";
            let text = StyledText::new(label).with_runs(vec![TextRun {
                len: label.len(),
                font: font("Inter"),
                color: self.colour,
                background_color: None,
                underline: None,
                strikethrough: None,
            }]);
            self.layout.replace(Some(text.layout().clone()));
            skaera::div().w(px(200.)).child(text)
        }
    }

    #[skaera::test]
    fn text_kept_from_the_last_frame_takes_its_new_colour(cx: &mut TestAppContext) {
        let layout = Rc::new(RefCell::new(None));
        let (view, cx) = cx.add_window_view({
            let layout = layout.clone();
            |_, _| Coloured {
                colour: skaera::white(),
                layout,
            }
        });
        let painted = |layout: &Rc<RefCell<Option<TextLayout>>>| {
            let layout = layout.borrow().clone().unwrap();
            let inner = layout.0.borrow();
            inner.as_ref().unwrap().lines[0].decoration_runs[0].color
        };
        cx.run_until_parked();
        assert_eq!(painted(&layout), skaera::white());
        // The same text in another colour keeps its size, and is painted
        // in the new colour.
        view.update(cx, |view, cx| {
            view.colour = red();
            cx.notify();
        });
        cx.run_until_parked();
        assert_eq!(painted(&layout), red());
    }

    /// A title two lines may hold, in a column of a fixed width.
    struct Clamped(&'static str, Rc<RefCell<Option<TextLayout>>>);

    impl Render for Clamped {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let text = StyledText::new(self.0);
            self.1.replace(Some(text.layout().clone()));
            skaera::div()
                .w(px(80.))
                .text_size(px(16.))
                .line_clamp(2)
                .text_ellipsis()
                .child(text)
        }
    }

    #[skaera::test]
    fn text_clamped_to_two_lines_fills_both(cx: &mut TestAppContext) {
        let layout = Rc::new(RefCell::new(None));
        let (_, cx) = cx.add_window_view({
            let layout = layout.clone();
            |_, _| Clamped("Boiler service", layout)
        });
        cx.run_until_parked();
        let layout = layout.borrow().clone().unwrap();
        let inner = layout.0.borrow();
        let inner = inner.as_ref().unwrap();
        // Too long for one line, and whole over two.
        assert_eq!(inner.size.unwrap().height, inner.line_height * 2.);
        assert_eq!(inner.len, "Boiler service".len());
    }

    #[skaera::test]
    fn clamped_text_is_cut_on_its_last_line(cx: &mut TestAppContext) {
        let layout = Rc::new(RefCell::new(None));
        let (view, cx) = cx.add_window_view({
            let layout = layout.clone();
            |_, _| Clamped("", layout)
        });
        for (text, whole) in [
            // The first line wraps early, leaving room the second can't use.
            ("A extraordinary pack loader", false),
            ("Modern extraordinarily long", false),
            ("One\ntwo", true),
            // The second line fits, but there's a third.
            ("One\ntwo\nthree", false),
            ("One\nextraordinarily\nthree", false),
        ] {
            view.update(cx, |view, cx| {
                view.0 = text;
                cx.notify();
            });
            cx.run_until_parked();
            let layout = layout.borrow().clone().unwrap();
            let inner = layout.0.borrow();
            let inner = inner.as_ref().unwrap();
            let shown = inner.lines.iter().map(|line| line.text.to_string());
            let shown = shown.collect::<Vec<_>>().join("\n");
            assert_eq!(inner.size.unwrap().height, inner.line_height * 2., "{shown}");
            assert_eq!(shown == text, whole, "{shown}");
            assert_eq!(shown.ends_with('…'), !whole, "{shown}");
            let start = shown.trim_end_matches('…');
            assert!(text.starts_with(start), "{shown}");
            // The last line, whole, is no wider than its place.
            let last = inner.lines.last().unwrap();
            let from = last.layout.wrap_boundaries.last().map_or(px(0.), |at| {
                last.layout.unwrapped_layout.runs[at.run_ix].glyphs[at.glyph_ix].position.x
            });
            let width = last.layout.unwrapped_layout.width - from;
            assert!(width <= px(81.), "{shown}: {width:?}");
        }
    }

    /// A name in a place so wide.
    struct Named {
        width: f32,
        lines: usize,
        layout: Rc<RefCell<Option<TextLayout>>>,
    }

    impl Render for Named {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let text = StyledText::new("Quantum mechanics lecture");
            self.layout.replace(Some(text.layout().clone()));
            let place = skaera::div().w(px(self.width));
            match self.lines {
                1 => place.text_fade(),
                lines => place
                    .line_clamp(lines)
                    .text_overflow(skaera::TextOverflow::Fade),
            }
            .child(text)
        }
    }

    #[skaera::test]
    fn a_name_fades_only_where_it_runs_past_its_place(cx: &mut TestAppContext) {
        let layout = Rc::new(RefCell::new(None));
        let (view, cx) = cx.add_window_view({
            let layout = layout.clone();
            |_, _| Named {
                width: 90.,
                lines: 1,
                layout,
            }
        });
        // Its bounds, and where it fades from and to.
        let faded = |layout: &Rc<RefCell<Option<TextLayout>>>| {
            let layout = layout.borrow().clone().unwrap();
            let inner = layout.0.borrow();
            let inner = inner.as_ref().unwrap();
            let bounds = inner.bounds.unwrap();
            let line = &inner.lines[0];
            assert_eq!(line.text, "Quantum mechanics lecture", "never cut");
            let zone = super::fade_zone(line, bounds.origin, inner.line_height, bounds);
            (bounds, zone, inner.line_height)
        };
        cx.run_until_parked();
        let (bounds, zone, _) = faded(&layout);
        let zone = zone.expect("too long to fit");
        assert_eq!(bounds.size.width, px(90.), "no wider than its place");
        assert_eq!(zone.right(), bounds.right());
        assert!(zone.left() > bounds.left());

        // Two lines: the second alone fades.
        view.update(cx, |view, cx| {
            view.lines = 2;
            cx.notify();
        });
        cx.run_until_parked();
        let (bounds, zone, line_height) = faded(&layout);
        assert_eq!(zone.expect("still too long").top(), bounds.top() + line_height);

        view.update(cx, |view, cx| {
            (view.width, view.lines) = (900., 1);
            cx.notify();
        });
        cx.run_until_parked();
        assert_eq!(faded(&layout).1, None, "it fits");
    }
}
