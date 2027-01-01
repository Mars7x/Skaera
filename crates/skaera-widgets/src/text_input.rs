//! A text field, of one line or several, complete enough to use as it is.
//!
//! The core had no text field of its own, only the pieces: an entity
//! implementing [`EntityInputHandler`] receives typing, input-method
//! composition and the clipboard through the platform, and an element draws
//! the text, caret and selection. This puts them together, starting from Zed's
//! `examples/input.rs`, and behaves:
//!
//! - **Moving**: by character (grapheme), by word (Ctrl+Left and Right), to
//!   either end (Home, End, Ctrl+Home, Ctrl+End); Shift with any of these
//!   selects. Left or Right with a selection goes to its edge.
//! - **Deleting**: by character, or by word (Ctrl+Backspace, Ctrl+Delete);
//!   with a selection, the selection.
//! - **Clipboard**: Ctrl+C, X and V, and Ctrl+Insert, Shift+Delete and
//!   Shift+Insert. On Linux, what's selected is offered as the primary
//!   selection, and a middle click pastes it.
//! - **Undo** (Ctrl+Z) and **redo** (Ctrl+Shift+Z, Ctrl+Y), typing grouped
//!   by word.
//! - **The pointer**: a click places the caret, Shift+click extends, a
//!   double click selects a word and a drag after it goes by words, a
//!   triple click selects everything, and a drag past either edge scrolls.
//! - **A finger** holds a word to select it, or taps it twice, and pulls either
//!   end of what's selected from anywhere near it: there are no handles. The
//!   few letters there grow while it does. A tap places the caret, which
//!   pulls the same way. Lifting it brings up Cut, Copy and Paste, where the
//!   app has a [`crate::Style`].
//! - **The caret** blinks as the desktop says ([`skaera::CursorBlink`]),
//!   fading out and in, solid while typing and once blinking times out, and not at all
//!   while the window is in the background.
//! - **Input methods** compose in place, underlined; a password field
//!   ([`TextInput::secret`]) shows dots, can't be copied, keeps no history
//!   and moves by word as by the whole.
//!
//! Made with [`TextInput::lines`] it holds several: Enter starts another,
//! long ones wrap, Up and Down go between rows (Home and End to a row's
//! ends, Ctrl with them to the text's), a triple click selects a line, and
//! it grows with its text up to a height past which it scrolls. Ctrl+Enter
//! submits it.
//!
//! Its keys are bound the first time a field is made. It draws only its
//! line: the caller frames it. Its colours come from the text style it's
//! drawn in, or a [`TextInputStyle`] set as a global. Changes, Enter and
//! Escape come as [`TextInputEvent`]s; with
//! [`TextInput::pass_enter_and_escape`], Enter and Escape also go on to the
//! keys bound around it. It can start with part of its text selected
//! ([`TextInput::with_selection`]), and [`TextInput::passive`] draws it
//! without taking input, as it fades out.
//!
//! Screen readers hear a text field (a password field when
//! [`TextInput::secret`]) called by its [`TextInput::label`] (or, for want of
//! one, its placeholder), with what's typed as its value (dots for a password)
//! and its placeholder. They can set its text too. It's a Tab stop where the
//! app gives it one, as its focus handle is its own.

mod rows;
mod touch;

use rows::Rows;
use touch::{End as Held, Swell, Touch};
use std::ops::{Range, RangeInclusive};
use crate::motion::Glide;
use std::time::{Duration, Instant};

use unicode_segmentation::UnicodeSegmentation;

use skaera::{
    App, AvailableSpace, Bounds, ClipboardItem, Context, CursorStyle, DispatchPhase, ElementId,
    ElementInputHandler, Edges, Entity, EntityInputHandler, EventEmitter, FocusHandle, Focusable, Global,
    GlobalElementId, Hitbox, HitboxBehavior, Hsla, KeyBinding, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, PaintQuad, ScrollWheelEvent, Pixels, Point, ShapedLine, SharedString, Size, Spring, Style, Task, TextAlign, TextRun, TextStyle,
    TextKind, UTF16Selection, UnderlineStyle, Window, actions, div, fill, hsla, point, prelude::*, px,
    relative,
};

actions!(
    text_input,
    [
        /// Deletes the selection, or the character before the caret.
        Backspace,
        /// Deletes the selection, or the character after the caret.
        Delete,
        /// Deletes the selection, or back to the start of the word.
        DeleteWordLeft,
        /// Deletes the selection, or on to the end of the word.
        DeleteWordRight,
        /// One character left, or to the selection's start.
        Left,
        /// One character right, or to the selection's end.
        Right,
        /// To the start of the word before the caret.
        WordLeft,
        /// To the end of the word after the caret.
        WordRight,
        /// To the start of the text.
        Home,
        /// To the end of the text.
        End,
        /// Selects one character further left.
        SelectLeft,
        /// Selects one character further right.
        SelectRight,
        /// Selects to the start of the word before the caret.
        SelectWordLeft,
        /// Selects to the end of the word after the caret.
        SelectWordRight,
        /// Selects to the start of the text.
        SelectHome,
        /// Selects to the end of the text.
        SelectEnd,
        /// Selects all the text.
        SelectAll,
        /// Copies the selection.
        Copy,
        /// Copies the selection and deletes it.
        Cut,
        /// Pastes over the selection.
        Paste,
        /// Undoes the last edit.
        Undo,
        /// Redoes the last undone edit.
        Redo,
        /// Starts another line, in a field of several.
        NewLine,
        /// To the row above, or the text's start from the first.
        Up,
        /// To the row below, or the text's end from the last.
        Down,
        /// Selects to the row above.
        SelectUp,
        /// Selects to the row below.
        SelectDown,
        /// To the start of the row.
        RowStart,
        /// To the end of the row.
        RowEnd,
        /// Selects to the start of the row.
        SelectRowStart,
        /// Selects to the end of the row.
        SelectRowEnd,
        /// Enter: [`TextInputEvent::Submitted`].
        Submit,
        /// Escape: [`TextInputEvent::Cancelled`].
        Cancel,
    ]
);

/// The key context a field's keys are bound in.
pub const TEXT_INPUT_CONTEXT: &str = "TextInput";

/// The one a field of several lines has as well, for keys only it takes.
pub const TEXT_LINES_CONTEXT: &str = "TextLines";

/// What a field tells its owner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextInputEvent {
    /// The text changed: typed, pasted, cut, composed, undone or set.
    Changed,
    /// Enter was pressed.
    Submitted,
    /// Escape was pressed.
    Cancelled,
}

/// The colours fields draw in, where an app sets them (as a global); each
/// left `None` follows the text style the field is drawn in.
#[derive(Clone, Debug, Default)]
pub struct TextInputStyle {
    /// The placeholder's colour; else the text's, at half strength.
    pub placeholder: Option<Hsla>,
    /// The caret's colour; else the accent ([`crate::Style::accent`]), or the
    /// text's without a palette.
    pub caret: Option<Hsla>,
    /// The selection's colour; else the palette's ([`crate::Style::text_selection`]),
    /// or a translucent blue without one.
    pub selection: Option<Hsla>,
}

impl Global for TextInputStyle {}

/// How long the caret takes to fade out, or back in, as it blinks.
const CARET_FADE: Duration = Duration::from_millis(150);

/// Where the caret is in a blink.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Blink {
    /// Shown (1) or hidden (0) until this long into the blink.
    Still(f32, Duration),
    /// On its way from one to the other: this strong.
    Fading(f32),
}

/// The caret `t` into a blink of `period`: shown, fading out over `fade`,
/// hidden, and fading back in.
fn blink_at(t: Duration, period: Duration, fade: Duration) -> Blink {
    let half = period / 2;
    let faded = |into: Duration| {
        crate::motion::ease_in_out(into.as_secs_f32() / fade.as_secs_f32().max(f32::EPSILON))
    };
    if t < half - fade {
        Blink::Still(1., half - fade)
    } else if t < half {
        Blink::Fading(1. - faded(t - (half - fade)))
    } else if t < period - fade {
        Blink::Still(0., period - fade)
    } else {
        Blink::Fading(faded(t - (period - fade)))
    }
}

/// A caret on its way through a fade, which it paints by itself.
#[derive(Clone, Copy)]
struct CaretFade {
    /// When this blink began.
    began: std::time::Instant,
    period: Duration,
    fade: Duration,
}

impl CaretFade {
    /// How strong it is now, and whether that's still changing.
    fn sample(&self) -> (f32, bool) {
        let t = crate::motion::now().saturating_duration_since(self.began);
        match blink_at(t, self.period, self.fade) {
            Blink::Still(alpha, _) => (alpha, false),
            Blink::Fading(alpha) => (alpha, true),
        }
    }
}

/// How wide the caret is.
const CARET_WIDTH: f32 = 2.;

/// How much larger the caret is, carried.
const CARRIED_GROWTH: f32 = 0.2;
/// How strong the one is that shows where a carried caret will land.
const LANDING_OPACITY: f32 = 0.35;

/// How fast the text goes by under a carried caret, to how fast it does for a drag: a
/// finger on the space bar hasn't far to go.
const CARRIED_PACE: f32 = 0.6;

/// The caret carried by a finger, or on its way down once it's let go: drawn
/// where the finger has it, and not only between letters. The field's own is
/// where it will land.
struct Carried {
    held: bool,
    /// Where the finger has it, in the field or not.
    finger: Point<Pixels>,
    /// When the text last went by under it, held at the field's edge.
    went_by: Option<Instant>,
    /// Where its middle is, in the window.
    x: Glide,
    y: Glide,
    /// 0 on the text, 1 picked up.
    lift: Glide,
}

impl Carried {
    fn new(at: Point<Pixels>) -> Self {
        let on = |at| Glide::on(at, Spring::lively(38.));
        Carried {
            held: true,
            finger: at,
            went_by: None,
            x: on(at.x.into()),
            y: on(at.y.into()),
            lift: on(0.),
        }
    }

    /// `landing` as it is carried, and whether it's still moving by itself.
    fn sample(&mut self, landing: &PaintQuad, animate: bool) -> (PaintQuad, bool) {
        let now = crate::motion::now();
        if !self.held {
            let to = landing.bounds.center();
            self.x.head_for(to.x.into(), animate);
            self.y.head_for(to.y.into(), animate);
        }
        self.lift.head_for(if self.held { 1. } else { 0. }, animate);
        let ((x, across), (y, down)) = (self.x.sample(now), self.y.sample(now));
        let (lift, growing) = self.lift.sample(now);
        let mut caret = landing.clone();
        let size = landing.bounds.size.map(|side| side * (1. + CARRIED_GROWTH * lift));
        caret.bounds = Bounds::centered_at(point(px(x), px(y)), size);
        (caret, across || down || growing)
    }
}
/// What a password field shows for each character.
const DOT: char = '•';

/// How many edits undo remembers.
const HISTORY: usize = 100;

/// The text and selection as they were, to go back to.
#[derive(Clone, PartialEq)]
struct Snapshot {
    content: SharedString,
    selected_range: Range<usize>,
    selection_reversed: bool,
}

/// Concurrent reads are applied in order while their shared selection is valid.
/// Only the outstanding tasks retain the snapshot, including in a secret field.
struct PendingPaste {
    expected: std::rc::Weak<std::cell::RefCell<Snapshot>>,
    task: Task<()>,
}

/// What an edit was, so runs of the same kind undo together.
#[derive(Clone, Copy, PartialEq, Eq)]
enum EditKind {
    /// Letters typed one after another, within a word.
    Typing,
    /// Characters deleted backwards, one after another.
    DeletingBack,
    /// Characters deleted forwards, one after another.
    DeletingForward,
    /// Anything else, each its own step.
    Other,
}

/// What a drag selects by.
#[derive(Clone, PartialEq, Eq)]
enum DragUnit {
    Character,
    /// Words, from the word a double click selected.
    Word(Range<usize>),
    /// One end of what's selected, or the caret, by a finger.
    End(Held),
}

/// A text field: its text, selection, history and how it was last
/// laid out. Render it as a view (`Entity<TextInput>`), inside a frame.
pub struct TextInput {
    focus_handle: FocusHandle,
    content: SharedString,
    /// What it was made with, where that had line breaks: [`TextInput::lines`]
    /// takes them back.
    given: Option<SharedString>,
    placeholder: SharedString,
    selected_range: Range<usize>,
    selection_reversed: bool,
    marked_range: Option<Range<usize>>,
    last_layout: Option<ShapedLine>,
    last_bounds: Option<Bounds<Pixels>>,
    /// A drag selection under way, and what it goes by.
    dragging: Option<DragUnit>,
    /// The pointer during a drag selection, followed even outside the field.
    drag_pointer: Option<Point<Pixels>>,
    /// The previous edge-scroll frame, so the speed doesn't depend on frame rate.
    drag_frame: Option<Instant>,
    scroll_x: Pixels,
    /// The fewest and most rows it's tall, where it holds several lines.
    lines: Option<RangeInclusive<usize>>,
    last_rows: Option<Rows>,
    scroll_y: Pixels,
    /// The caret has moved: it's brought into sight as it's next drawn.
    reveal: bool,
    /// How far along a row Up and Down began, which they keep to.
    column: Option<Pixels>,
    /// A password: shown as dots, and never copied.
    secret: bool,
    /// A password shown as it is, as a password entry's eye shows it: still
    /// never copied, and keeping no history.
    revealed: bool,
    /// What's wrong with what's typed, from the entry drawing it: read as
    /// the field's description, and the field said to be invalid.
    pub(crate) error: Option<SharedString>,
    /// A warning from the entry drawing it (Caps Lock is on): read as its
    /// description while there's no error.
    pub(crate) warning: Option<SharedString>,
    /// A search field, from the search entry drawing it.
    pub(crate) search: bool,
    /// What screen readers call it.
    label: Option<SharedString>,
    /// Enter and Escape go on to the keys bound around the field too.
    pass_enter_and_escape: bool,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    /// The last edit's kind, while the next of the same kind joins it.
    last_edit: Option<EditKind>,
    /// When the caret last moved or the text changed: it blinks from then.
    blink_from: Instant,
    /// When the caret is next due to show or hide, and the timer for it.
    blink_wake: Option<Instant>,
    blink_timer: Option<Task<()>>,
    paste_tail: Option<PendingPaste>,
    /// Whether the caret is kept clear of where the text fades: as it's typed
    /// or moved by keys, but not by the pointer, under which nothing may slide.
    keeps_clear: bool,
    /// How far in from each edge the text faded when last drawn.
    faded: Edges<Pixels>,
    /// Whether it had the keyboard when last drawn.
    was_focused: bool,
    carried: Option<Carried>,
    /// What a finger is doing in it.
    touch: Touch,
}

impl EventEmitter<TextInputEvent> for TextInput {}

/// Marks that the field's keys are bound.
struct KeysBound;
impl Global for KeysBound {}

/// `takes`, for a key that writes or moves the caret: that isn't moving about the window, so
/// it doesn't bring the focus ring ([`Window::typed`]).
fn typing<A>(
    takes: fn(&mut TextInput, &A, &mut Window, &mut Context<'_, TextInput>),
) -> impl Fn(&mut TextInput, &A, &mut Window, &mut Context<'_, TextInput>) {
    move |input, action, window, cx| {
        window.typed();
        takes(input, action, window, cx);
    }
}

/// Binds the field's keys, once.
fn bind_keys(cx: &mut App) {
    if cx.has_global::<KeysBound>() {
        return;
    }
    cx.set_global(KeysBound);
    let context = |name| {
        Some(std::rc::Rc::new(
            skaera::KeyBindingContextPredicate::parse(name).expect("a plain context name parses"),
        ))
    };
    let (word, edge) = ("ctrl", "ctrl");
    let command = "ctrl";
    let key = |name, keys: String, action: Box<dyn skaera::Action>| {
        KeyBinding::load(
            &keys,
            action,
            context(name),
            false,
            None,
            &skaera::DummyKeyboardMapper,
        )
    };
    let bindings: Vec<(String, Box<dyn skaera::Action>)> = vec![
        ("backspace".into(), Box::new(Backspace)),
        ("shift-backspace".into(), Box::new(Backspace)),
        ("delete".into(), Box::new(Delete)),
        (format!("{word}-backspace"), Box::new(DeleteWordLeft)),
        (format!("{word}-delete"), Box::new(DeleteWordRight)),
        ("left".into(), Box::new(Left)),
        ("right".into(), Box::new(Right)),
        (format!("{word}-left"), Box::new(WordLeft)),
        (format!("{word}-right"), Box::new(WordRight)),
        ("home".into(), Box::new(Home)),
        ("end".into(), Box::new(End)),
        (format!("{edge}-home"), Box::new(Home)),
        (format!("{edge}-end"), Box::new(End)),
        ("shift-left".into(), Box::new(SelectLeft)),
        ("shift-right".into(), Box::new(SelectRight)),
        (format!("{word}-shift-left"), Box::new(SelectWordLeft)),
        (format!("{word}-shift-right"), Box::new(SelectWordRight)),
        ("shift-home".into(), Box::new(SelectHome)),
        ("shift-end".into(), Box::new(SelectEnd)),
        (format!("{edge}-shift-home"), Box::new(SelectHome)),
        (format!("{edge}-shift-end"), Box::new(SelectEnd)),
        (format!("{command}-a"), Box::new(SelectAll)),
        (format!("{command}-c"), Box::new(Copy)),
        (format!("{command}-x"), Box::new(Cut)),
        (format!("{command}-v"), Box::new(Paste)),
        ("ctrl-insert".into(), Box::new(Copy)),
        ("shift-delete".into(), Box::new(Cut)),
        ("shift-insert".into(), Box::new(Paste)),
        (format!("{command}-z"), Box::new(Undo)),
        (format!("{command}-shift-z"), Box::new(Redo)),
        (format!("{command}-y"), Box::new(Redo)),
        ("enter".into(), Box::new(Submit)),
        ("escape".into(), Box::new(Cancel)),
    ];
    cx.bind_keys(
        bindings
            .into_iter()
            .filter_map(|(keys, action)| key(TEXT_INPUT_CONTEXT, keys, action).ok()),
    );
    // After the rest, so these come first where both would do.
    let lines: Vec<(&str, Box<dyn skaera::Action>)> = vec![
        ("enter", Box::new(NewLine)),
        ("shift-enter", Box::new(NewLine)),
        ("ctrl-enter", Box::new(Submit)),
        ("up", Box::new(Up)),
        ("down", Box::new(Down)),
        ("shift-up", Box::new(SelectUp)),
        ("shift-down", Box::new(SelectDown)),
        ("home", Box::new(RowStart)),
        ("end", Box::new(RowEnd)),
        ("shift-home", Box::new(SelectRowStart)),
        ("shift-end", Box::new(SelectRowEnd)),
    ];
    let lines = lines.into_iter();
    cx.bind_keys(
        lines.filter_map(|(keys, action)| key(TEXT_LINES_CONTEXT, keys.into(), action).ok()),
    );
}

impl TextInput {
    /// A field holding `text`, with the caret at its end, showing
    /// `placeholder` while empty. Binds the field's keys the first time.
    pub fn new(
        text: impl Into<SharedString>,
        placeholder: impl Into<SharedString>,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        bind_keys(cx);
        // Until `lines` says otherwise it is a field of one line, and holds
        // only what one could be typed or pasted into.
        let given: SharedString = text.into();
        let content = held_on_one_line(given.clone());
        let end = content.len();
        Self {
            focus_handle: cx.focus_handle(),
            given: (content != given).then_some(given),
            content,
            placeholder: placeholder.into(),
            selected_range: end..end,
            selection_reversed: false,
            marked_range: None,
            last_layout: None,
            last_bounds: None,
            dragging: None,
            drag_pointer: None,
            drag_frame: None,
            scroll_x: px(0.),
            lines: None,
            last_rows: None,
            scroll_y: px(0.),
            reveal: true,
            column: None,
            secret: false,
            revealed: false,
            error: None,
            warning: None,
            search: false,
            label: None,
            pass_enter_and_escape: false,
            undo: Vec::new(),
            redo: Vec::new(),
            last_edit: None,
            blink_from: crate::motion::now(),
            blink_wake: None,
            blink_timer: None,
            paste_tail: None,
            keeps_clear: true,
            faded: Edges::default(),
            was_focused: false,
            carried: None,
            touch: Touch::default(),
        }
    }

    /// Makes it a password field: dots for its text, which can't be copied
    /// and keeps no history.
    pub fn secret(mut self) -> Self {
        self.secret = true;
        self
    }

    /// Makes it a field of several lines, at least and at most so many rows
    /// tall: it grows with its text, and past the most it scrolls. Not for a
    /// password.
    pub fn lines(mut self, rows: RangeInclusive<usize>) -> Self {
        self.lines = Some(rows);
        // The line breaks it was made with are its own again.
        if let Some(given) = self.given.take() {
            let at_end = self.selected_range == (self.content.len()..self.content.len());
            self.content = given;
            let end = self.content.len();
            self.selected_range = match at_end {
                true => end..end,
                false => self.within(self.selected_range.start)..self.within(self.selected_range.end),
            };
        }
        self
    }

    /// Whether it holds several lines ([`TextInput::lines`]).
    pub fn has_lines(&self) -> bool {
        self.lines.is_some()
    }

    /// `text` as the field can hold it.
    fn fitted(&self, text: &str) -> String {
        match self.lines {
            Some(_) => text.replace("\r\n", "\n").replace('\r', "\n"),
            None => one_line(text),
        }
    }

    /// `offset` as the text has it: no further than its end, and at the start
    /// of a character. What's shaped while it's empty is the placeholder, and
    /// a drag may hold places from before an edit, so an offset from either
    /// can lie past the text.
    fn within(&self, offset: usize) -> usize {
        let mut offset = offset.min(self.content.len());
        while !self.content.is_char_boundary(offset) {
            offset -= 1;
        }
        offset
    }

    /// What screen readers call it: what's to be typed in it. Without, they
    /// call it by its placeholder.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Changes what screen readers call it.
    pub fn set_label(&mut self, label: impl Into<SharedString>, cx: &mut Context<'_, Self>) {
        self.label = Some(label.into());
        cx.notify();
    }

    /// Selects `range` of the text (byte offsets) rather than putting the
    /// caret at its end: a rename field selecting the name before its
    /// extension, say. Each end is clamped to the text and moved back to the
    /// start of its character.
    pub fn with_selection(mut self, range: Range<usize>) -> Self {
        let clamp = |offset: usize| {
            let mut offset = offset.min(self.content.len());
            while !self.content.is_char_boundary(offset) {
                offset -= 1;
            }
            offset
        };
        let (start, end) = (clamp(range.start), clamp(range.end));
        self.selected_range = start.min(end)..start.max(end);
        self.selection_reversed = false;
        self
    }

    /// Lets Enter and Escape go on to the keys bound around the field once
    /// it has reported [`TextInputEvent::Submitted`] or
    /// [`TextInputEvent::Cancelled`]: for a field in a dialog or bar whose
    /// own keys confirm on Enter and close on Escape.
    pub fn pass_enter_and_escape(mut self) -> Self {
        self.pass_enter_and_escape = true;
        self
    }

    /// Shows a password as it is, or as dots again: what a password
    /// entry's eye does. It still can't be copied and keeps no history.
    pub fn set_revealed(&mut self, revealed: bool, cx: &mut Context<'_, Self>) {
        if self.revealed != revealed {
            self.revealed = revealed;
            cx.notify();
        }
    }

    /// Whether a password is shown as it is ([`TextInput::set_revealed`]).
    pub fn is_revealed(&self) -> bool {
        self.revealed
    }

    /// Names it for screen readers from the entry or row drawing it, as
    /// it's drawn: no redraw, as the field draws after its frame.
    pub(crate) fn name_from_frame(
        &mut self,
        label: Option<SharedString>,
        error: Option<SharedString>,
        warning: Option<SharedString>,
    ) {
        if label.is_some() {
            self.label = label;
        }
        self.error = error;
        self.warning = warning;
    }

    /// Makes it a Tab stop or not, from the entry drawing it: an entry's
    /// field is one unless it's disabled.
    pub(crate) fn set_tab_stop(&mut self, tab_stop: bool) {
        self.focus_handle = self.focus_handle.clone().tab_stop(tab_stop);
    }

    /// Whether it shows dots: a password not [`TextInput::set_revealed`].
    fn masked(&self) -> bool {
        self.secret && !self.revealed
    }

    /// Whether it's a password field ([`TextInput::secret`]).
    pub fn is_secret(&self) -> bool {
        self.secret
    }

    /// Whether an input method is composing text in it, not yet committed.
    pub fn is_composing(&self) -> bool {
        self.marked_range.is_some()
    }

    /// The text.
    pub fn text(&self) -> &str {
        &self.content
    }

    /// Replaces the text, with the caret at its end, and reports the change.
    /// Its history starts again.
    pub fn set_text(&mut self, text: impl Into<SharedString>, cx: &mut Context<'_, Self>) {
        // A field of one line takes from the app, or a screen reader, only what
        // it takes from the keyboard: no line breaks.
        self.content = match self.lines {
            Some(_) => text.into(),
            None => held_on_one_line(text.into()),
        };
        // A drag under way holds places in the text that was.
        self.end_drag();
        let end = self.content.len();
        self.selected_range = end..end;
        self.selection_reversed = false;
        self.marked_range = None;
        self.undo.clear();
        self.redo.clear();
        self.last_edit = None;
        self.restart_blink();
        cx.emit(TextInputEvent::Changed);
        cx.notify();
    }

    /// Empties it as an edit, so undo brings back what was there: Escape
    /// or Clear in a search field.
    pub fn clear(&mut self, cx: &mut Context<'_, Self>) {
        self.edit(0..self.content.len(), "", EditKind::Other, cx);
    }

    /// Replaces what it shows while empty.
    pub fn set_placeholder(&mut self, placeholder: impl Into<SharedString>, cx: &mut Context<'_, Self>) {
        self.placeholder = placeholder.into();
        cx.notify();
    }

    /// Selects all the text.
    pub fn select_all(&mut self, cx: &mut Context<'_, Self>) {
        self.selected_range = 0..self.content.len();
        self.selection_reversed = false;
        self.last_edit = None;
        self.restart_blink();
        self.share_selection(cx);
        cx.notify();
    }

    /// The selection, as byte offsets into the text.
    pub fn selected_range(&self) -> Range<usize> {
        self.selected_range.clone()
    }

    /// Where `offset` in the text falls in what the field shows.
    fn shown(&self, offset: usize) -> usize {
        shown_offset(&self.content, offset, self.masked())
    }

    /// The text's offset for an offset in what the field shows.
    fn text_at(&self, shown: usize) -> usize {
        text_offset(&self.content, shown, self.masked())
    }

    /// What the field shows of its text.
    fn display(&self) -> SharedString {
        if self.masked() {
            DOT.to_string().repeat(self.content.chars().count()).into()
        } else {
            self.content.clone()
        }
    }

    // Moving and selecting.

    fn left(&mut self, _: &Left, _: &mut Window, cx: &mut Context<'_, Self>) {
        if self.selected_range.is_empty() {
            self.move_to(self.previous_boundary(self.cursor_offset()), cx);
        } else {
            self.move_to(self.selected_range.start, cx)
        }
    }

    fn right(&mut self, _: &Right, _: &mut Window, cx: &mut Context<'_, Self>) {
        if self.selected_range.is_empty() {
            self.move_to(self.next_boundary(self.cursor_offset()), cx);
        } else {
            self.move_to(self.selected_range.end, cx)
        }
    }

    fn word_left(&mut self, _: &WordLeft, _: &mut Window, cx: &mut Context<'_, Self>) {
        self.move_to(self.previous_word_start(self.cursor_offset()), cx);
    }

    fn word_right(&mut self, _: &WordRight, _: &mut Window, cx: &mut Context<'_, Self>) {
        self.move_to(self.next_word_end(self.cursor_offset()), cx);
    }

    fn home(&mut self, _: &Home, _: &mut Window, cx: &mut Context<'_, Self>) {
        self.move_to(0, cx);
    }

    fn end(&mut self, _: &End, _: &mut Window, cx: &mut Context<'_, Self>) {
        self.move_to(self.content.len(), cx);
    }

    fn select_left(&mut self, _: &SelectLeft, _: &mut Window, cx: &mut Context<'_, Self>) {
        self.select_to(self.previous_boundary(self.cursor_offset()), cx);
        self.share_selection(cx);
    }

    fn select_right(&mut self, _: &SelectRight, _: &mut Window, cx: &mut Context<'_, Self>) {
        self.select_to(self.next_boundary(self.cursor_offset()), cx);
        self.share_selection(cx);
    }

    fn select_word_left(&mut self, _: &SelectWordLeft, _: &mut Window, cx: &mut Context<'_, Self>) {
        self.select_to(self.previous_word_start(self.cursor_offset()), cx);
        self.share_selection(cx);
    }

    fn select_word_right(
        &mut self,
        _: &SelectWordRight,
        _: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.select_to(self.next_word_end(self.cursor_offset()), cx);
        self.share_selection(cx);
    }

    fn select_home(&mut self, _: &SelectHome, _: &mut Window, cx: &mut Context<'_, Self>) {
        self.select_to(0, cx);
        self.share_selection(cx);
    }

    fn select_end(&mut self, _: &SelectEnd, _: &mut Window, cx: &mut Context<'_, Self>) {
        self.select_to(self.content.len(), cx);
        self.share_selection(cx);
    }

    fn new_line(&mut self, _: &NewLine, _: &mut Window, cx: &mut Context<'_, Self>) {
        self.edit(self.selected_range.clone(), "\n", EditKind::Other, cx);
    }

    fn up(&mut self, _: &Up, _: &mut Window, cx: &mut Context<'_, Self>) {
        self.go_rows(-1, false, cx);
    }

    fn down(&mut self, _: &Down, _: &mut Window, cx: &mut Context<'_, Self>) {
        self.go_rows(1, false, cx);
    }

    fn select_up(&mut self, _: &SelectUp, _: &mut Window, cx: &mut Context<'_, Self>) {
        self.go_rows(-1, true, cx);
    }

    fn select_down(&mut self, _: &SelectDown, _: &mut Window, cx: &mut Context<'_, Self>) {
        self.go_rows(1, true, cx);
    }

    /// Goes a row up or down, keeping to the column it began in; from the
    /// first or last, to that end of the text.
    fn go_rows(&mut self, by: isize, select: bool, cx: &mut Context<'_, Self>) {
        let Some(rows) = &self.last_rows else {
            return;
        };
        let caret = self.cursor_offset();
        let column = self.column.unwrap_or_else(|| rows.place(caret).x);
        let to = match rows.row_of(caret).checked_add_signed(by) {
            None => 0,
            Some(row) if row >= rows.count() => self.content.len(),
            Some(row) => rows.nearest(row, column),
        };
        self.go(to, select, cx);
        self.column = Some(column);
    }

    fn go(&mut self, to: usize, select: bool, cx: &mut Context<'_, Self>) {
        if select {
            self.select_to(to, cx);
            self.share_selection(cx);
        } else {
            self.move_to(to, cx);
        }
    }

    /// Where the caret's row starts and ends.
    fn row_ends(&self) -> (usize, usize) {
        let rows = self.last_rows.as_ref();
        rows.map_or((0, self.content.len()), |rows| {
            rows.ends(rows.row_of(self.cursor_offset()))
        })
    }

    fn row_start(&mut self, _: &RowStart, _: &mut Window, cx: &mut Context<'_, Self>) {
        self.go(self.row_ends().0, false, cx);
    }

    fn row_end(&mut self, _: &RowEnd, _: &mut Window, cx: &mut Context<'_, Self>) {
        self.go(self.row_ends().1, false, cx);
    }

    fn select_row_start(
        &mut self,
        _: &SelectRowStart,
        _: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.go(self.row_ends().0, true, cx);
    }

    fn select_row_end(&mut self, _: &SelectRowEnd, _: &mut Window, cx: &mut Context<'_, Self>) {
        self.go(self.row_ends().1, true, cx);
    }

    fn select_all_action(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<'_, Self>) {
        self.select_all(cx);
    }

    /// The caret to `offset`, with nothing selected.
    fn move_to(&mut self, offset: usize, cx: &mut Context<'_, Self>) {
        let offset = self.within(offset);
        self.selected_range = offset..offset;
        self.selection_reversed = false;
        self.last_edit = None;
        self.restart_blink();
        cx.notify()
    }

    /// The text's offset of character `index` as screen readers count
    /// them (AccessKit's characters: graphemes, or a password's dots, one
    /// a letter), the end past the last.
    fn offset_of_character(&self, index: usize) -> usize {
        let found = if self.masked() {
            self.content.char_indices().nth(index).map(|(at, _)| at)
        } else {
            self.content
                .grapheme_indices(true)
                .nth(index)
                .map(|(at, _)| at)
        };
        found.unwrap_or(self.content.len())
    }

    /// The character (as `offset_of_character` counts them) at byte
    /// `offset` of the content.
    fn character_of_offset(&self, offset: usize) -> usize {
        let before = &self.content[..offset.min(self.content.len())];
        if self.masked() {
            before.chars().count()
        } else {
            before.graphemes(true).count()
        }
    }

    /// Selects from character `anchor` to `focus` (counted as
    /// [`Self::offset_of_character`]), the caret at `focus`: as a screen
    /// reader moves the caret or selects.
    fn select_characters(&mut self, anchor: usize, focus: usize, cx: &mut Context<'_, Self>) {
        let (anchor, focus) = (
            self.offset_of_character(anchor),
            self.offset_of_character(focus),
        );
        self.selected_range = anchor.min(focus)..anchor.max(focus);
        self.selection_reversed = focus < anchor;
        self.last_edit = None;
        self.restart_blink();
        self.share_selection(cx);
        cx.notify();
    }

    /// The selection's moving end to `offset`, its other end staying.
    fn select_to(&mut self, offset: usize, cx: &mut Context<'_, Self>) {
        let offset = self.within(offset);
        if self.selection_reversed {
            self.selected_range.start = offset
        } else {
            self.selected_range.end = offset
        };
        if self.selected_range.end < self.selected_range.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        }
        self.last_edit = None;
        self.restart_blink();
        cx.notify()
    }

    /// Where the caret is: the selection's moving end.
    fn cursor_offset(&self) -> usize {
        if self.selection_reversed {
            self.selected_range.start
        } else {
            self.selected_range.end
        }
    }

    /// Offers what's selected as the primary selection, where there is one.
    fn share_selection(&self, cx: &mut Context<'_, Self>) {
        if !self.secret && !self.selected_range.is_empty() {
            cx.write_to_primary(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
        }
    }

    // Editing.

    fn backspace(&mut self, _: &Backspace, _: &mut Window, cx: &mut Context<'_, Self>) {
        if self.selected_range.is_empty() {
            let from = self.previous_boundary(self.cursor_offset());
            self.edit(from..self.cursor_offset(), "", EditKind::DeletingBack, cx);
        } else {
            self.edit(self.selected_range.clone(), "", EditKind::Other, cx);
        }
    }

    fn delete(&mut self, _: &Delete, _: &mut Window, cx: &mut Context<'_, Self>) {
        if self.selected_range.is_empty() {
            let to = self.next_boundary(self.cursor_offset());
            self.edit(self.cursor_offset()..to, "", EditKind::DeletingForward, cx);
        } else {
            self.edit(self.selected_range.clone(), "", EditKind::Other, cx);
        }
    }

    fn delete_word_left(&mut self, _: &DeleteWordLeft, _: &mut Window, cx: &mut Context<'_, Self>) {
        let range = if self.selected_range.is_empty() {
            self.previous_word_start(self.cursor_offset())..self.cursor_offset()
        } else {
            self.selected_range.clone()
        };
        self.edit(range, "", EditKind::Other, cx);
    }

    fn delete_word_right(
        &mut self,
        _: &DeleteWordRight,
        _: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let range = if self.selected_range.is_empty() {
            self.cursor_offset()..self.next_word_end(self.cursor_offset())
        } else {
            self.selected_range.clone()
        };
        self.edit(range, "", EditKind::Other, cx);
    }

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<'_, Self>) {
        let read = cx.read_from_clipboard_async();
        self.paste_from(read, window, cx);
    }

    fn paste_from(
        &mut self,
        read: Task<Option<ClipboardItem>>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        use std::{cell::RefCell, rc::Rc};
        let current = self.snapshot();
        let pending = self.paste_tail.take().and_then(|tail| {
            let expected = tail.expected.upgrade()?;
            if *expected.borrow() != current {
                return None;
            }
            Some((expected, Some(tail.task)))
        });
        let (expected, previous) =
            pending.unwrap_or_else(|| (Rc::new(RefCell::new(current)), None));
        let weak = Rc::downgrade(&expected);
        let task = cx.spawn_in(window, async move |this, cx| {
            if let Some(previous) = previous {
                previous.await;
            }
            let Some(text) = read.await.and_then(|item| item.text()) else {
                return;
            };
            let _ = this.update_in(cx, |input, window, cx| {
                if input.snapshot() == *expected.borrow()
                    && input.focus_handle.is_focused(window)
                    && input.marked_range.is_none()
                {
                    let text = input.fitted(&text);
                    input.edit(input.selected_range.clone(), &text, EditKind::Other, cx);
                    expected.replace(input.snapshot());
                }
            });
        });
        self.paste_tail = Some(PendingPaste { expected: weak, task });
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<'_, Self>) {
        if !self.selected_range.is_empty() && !self.secret {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
        }
    }

    fn cut(&mut self, _: &Cut, _: &mut Window, cx: &mut Context<'_, Self>) {
        if !self.selected_range.is_empty() && !self.secret {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
            self.edit(self.selected_range.clone(), "", EditKind::Other, cx);
        }
    }

    fn undo_action(&mut self, _: &Undo, _: &mut Window, cx: &mut Context<'_, Self>) {
        if let Some(snapshot) = self.undo.pop() {
            self.redo.push(self.snapshot());
            self.restore(snapshot, cx);
        }
    }

    fn redo_action(&mut self, _: &Redo, _: &mut Window, cx: &mut Context<'_, Self>) {
        if let Some(snapshot) = self.redo.pop() {
            self.undo.push(self.snapshot());
            self.restore(snapshot, cx);
        }
    }

    fn submit(&mut self, _: &Submit, _: &mut Window, cx: &mut Context<'_, Self>) {
        cx.emit(TextInputEvent::Submitted);
        if self.pass_enter_and_escape {
            cx.propagate();
        }
    }

    fn cancel(&mut self, _: &Cancel, window: &mut Window, cx: &mut Context<'_, Self>) {
        cx.emit(TextInputEvent::Cancelled);
        if self.pass_enter_and_escape {
            cx.propagate();
            return;
        }
        let in_dialog = window
            .context_stack()
            .iter()
            .any(|context| context.contains(crate::dialog::DIALOG_CONTEXT));
        if !in_dialog || self.marked_range.is_some() {
            return;
        }
        // In a dialog, Escape lets go of a selection first; then, with
        // nothing of the field's to cancel (a search field emptied), it
        // goes on to close the dialog.
        if !self.selected_range.is_empty() {
            let caret = self.cursor_offset();
            self.move_to(caret, cx);
        } else if !(self.search && !self.content.is_empty()) {
            cx.propagate();
        }
    }

    /// Replaces `range` with `text`, the caret after it, remembering what
    /// was there unless this continues the last edit (`kind`).
    fn edit(&mut self, range: Range<usize>, text: &str, kind: EditKind, cx: &mut Context<'_, Self>) {
        if range.is_empty() && text.is_empty() {
            return;
        }
        self.remember(kind);
        // A drag under way holds places in the text that was: a key pressed
        // while the button is down ends it.
        self.end_drag();
        self.content =
            (self.content[0..range.start].to_owned() + text + &self.content[range.end..]).into();
        let caret = range.start + text.len();
        self.selected_range = caret..caret;
        self.selection_reversed = false;
        self.marked_range = None;
        self.restart_blink();
        cx.emit(TextInputEvent::Changed);
        cx.notify();
    }

    /// Keeps the text as it is for undo, unless an edit of `kind` carries
    /// on the last one.
    fn remember(&mut self, kind: EditKind) {
        if self.secret {
            return;
        }
        let continues = kind != EditKind::Other && self.last_edit == Some(kind);
        if !continues {
            self.undo.push(self.snapshot());
            if self.undo.len() > HISTORY {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
        self.last_edit = (kind != EditKind::Other).then_some(kind);
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            content: self.content.clone(),
            selected_range: self.selected_range.clone(),
            selection_reversed: self.selection_reversed,
        }
    }

    fn restore(&mut self, snapshot: Snapshot, cx: &mut Context<'_, Self>) {
        // As an edit does: a drag's places were in the text that was.
        self.end_drag();
        self.content = snapshot.content;
        self.selected_range = snapshot.selected_range;
        self.selection_reversed = snapshot.selection_reversed;
        self.marked_range = None;
        self.last_edit = None;
        self.restart_blink();
        cx.emit(TextInputEvent::Changed);
        cx.notify();
    }

    // The pointer.

    fn on_mouse_down(&mut self, event: &MouseDownEvent, _: &mut Window, cx: &mut Context<'_, Self>) {
        self.press(event, cx);
        self.keeps_clear = false;
        self.touch.by_touch = self.touch.on();
    }

    fn press(&mut self, event: &MouseDownEvent, cx: &mut Context<'_, Self>) {
        let at = self.index_for_mouse_position(event.position);
        match event.click_count {
            2 => {
                let word = self.word_range_at(self.index_under_pointer(event.position));
                self.move_to(word.start, cx);
                self.select_to(word.end, cx);
                self.start_drag(DragUnit::Word(word), event.position);
            }
            n if n >= 3 && self.lines.is_some() => {
                self.end_drag();
                let line = line_at(&self.content, at);
                self.move_to(line.start, cx);
                self.select_to(line.end, cx);
                self.share_selection(cx);
            }
            n if n >= 3 => {
                self.end_drag();
                self.select_all(cx);
            }
            _ => {
                if event.modifiers.shift {
                    self.select_to(at, cx);
                } else {
                    self.move_to(at, cx)
                }
                self.start_drag(DragUnit::Character, event.position);
            }
        }
    }

    /// A middle click pastes the primary selection where it's pressed.
    fn on_middle_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(text) = cx.read_from_primary().and_then(|item| item.text()) {
            window.focus(&self.focus_handle);
            let at = self.index_for_mouse_position(event.position);
            let text = self.fitted(&text);
            self.edit(at..at, &text, EditKind::Other, cx);
        }
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<'_, Self>) {
        if self.dragging.is_some() {
            self.end_drag();
            self.share_selection(cx);
        }
    }

    fn start_drag(&mut self, unit: DragUnit, position: Point<Pixels>) {
        self.dragging = Some(unit);
        self.drag_pointer = Some(position);
        self.drag_frame = None;
    }

    fn end_drag(&mut self) {
        self.dragging = None;
        self.drag_pointer = None;
        self.drag_frame = None;
    }

    fn drag_to(&mut self, position: Point<Pixels>, cx: &mut Context<'_, Self>) {
        if self.dragging.is_none() || self.taken_away(position) {
            return;
        }
        let position = position + self.touch.offset();
        self.drag_pointer = Some(position);
        let index = self.index_for_drag(position);
        self.extend_drag(index, cx);
    }

    /// The selection out to `index`, by what the drag goes by.
    fn extend_drag(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        match self.dragging.clone() {
            Some(DragUnit::Word(word)) => {
                // An input method may have changed the text under the drag.
                let word = self.within(word.start)..self.within(word.end);
                let index = self.within(index);
                let (range, reversed) = if index < word.start {
                    (self.word_range_at(index).start..word.end, true)
                } else if index > word.end {
                    let end = self.word_range_at(index.saturating_sub(1)).end;
                    (word.start..end, false)
                } else {
                    (word, false)
                };
                self.selected_range = range;
                self.selection_reversed = reversed;
                self.restart_blink();
                cx.notify();
            }
            Some(DragUnit::Character) => self.select_to(index, cx),
            Some(DragUnit::End(end)) => self.pull_end(end, index, cx),
            None => {}
        }
    }

    /// Where a drag ends the selection: the pointer clamped to the visible
    /// text, so leaving the field never jumps to text off-screen.
    fn index_for_drag(&self, position: Point<Pixels>) -> usize {
        // Empty, what's drawn is the placeholder: nowhere in that is in the text.
        if self.content.is_empty() {
            return 0;
        }
        if let (Some(bounds), Some(rows)) = (self.last_bounds.as_ref(), self.last_rows.as_ref()) {
            let shown = bounds.top()..=(bounds.bottom() - px(1.)).max(bounds.top());
            let y = position.y.clamp(*shown.start(), *shown.end()) - bounds.top() + self.scroll_y;
            return rows.nearest(rows.row_at(y), position.x - bounds.left());
        }
        let (Some(bounds), Some(line)) = (self.last_bounds.as_ref(), self.last_layout.as_ref())
        else {
            return self.cursor_offset();
        };
        let first = self.scroll_x;
        let last = self.scroll_x + (bounds.size.width - px(2.)).max(px(0.));
        let x = (position.x - bounds.left() + self.scroll_x).clamp(first, last);
        let mut index = self.text_at(line.closest_index_for_x(x));
        // Rounding to the nearest caret may cross the edge; stay inside it so
        // revealing the caret never nudges the view during a drag.
        if line.x_for_index(self.shown(index)) > last {
            index = self.previous_boundary(index);
        } else if line.x_for_index(self.shown(index)) < first && index < self.content.len() {
            index = self.next_boundary(index);
        }
        index
    }

    /// Scrolls while a drag is held past either edge, faster the further out
    /// the pointer is. Returns whether another frame is needed.
    fn step_drag_scroll(&mut self, cx: &mut Context<'_, Self>) -> bool {
        if self.last_rows.is_some() {
            return self.step_drag_rows(cx);
        }
        let (Some(pointer), Some(bounds), Some(line)) = (
            self.drag_pointer,
            self.last_bounds,
            self.last_layout.as_ref(),
        ) else {
            return false;
        };
        let overshoot = if pointer.x < bounds.left() {
            f32::from(pointer.x - bounds.left())
        } else if pointer.x > bounds.right() {
            f32::from(pointer.x - bounds.right())
        } else {
            self.drag_frame = None;
            return false;
        };
        // Motion's clock, so tests can step a drag frame by frame.
        let now = crate::motion::now();
        let dt = self.drag_frame.replace(now).map_or(0., |last| {
            now.saturating_duration_since(last).as_secs_f32().min(0.05)
        });
        let max = (line.width - (bounds.size.width - px(2.))).max(px(0.));
        let next = (self.scroll_x + px(drag_scroll_speed(overshoot) * dt)).clamp(px(0.), max);
        if next != self.scroll_x {
            self.scroll_x = next;
            cx.notify();
        }
        let index = self.index_for_drag(pointer);
        self.extend_drag(index, cx);
        true
    }

    /// [`step_drag_scroll`](Self::step_drag_scroll) up and down.
    fn step_drag_rows(&mut self, cx: &mut Context<'_, Self>) -> bool {
        let (Some(pointer), Some(bounds)) = (self.drag_pointer, self.last_bounds) else {
            return false;
        };
        let past = if pointer.y < bounds.top() {
            f32::from(pointer.y - bounds.top())
        } else if pointer.y > bounds.bottom() {
            f32::from(pointer.y - bounds.bottom())
        } else {
            self.drag_frame = None;
            return false;
        };
        let now = crate::motion::now();
        let dt = self.drag_frame.replace(now).map_or(0., |last| {
            now.saturating_duration_since(last).as_secs_f32().min(0.05)
        });
        self.scroll_rows(px(drag_scroll_speed(past) * dt), cx);
        let index = self.index_for_drag(pointer);
        self.extend_drag(index, cx);
        // The pointer has the scroll, not the caret.
        self.reveal = false;
        true
    }

    /// Where a carried caret goes, clear of where the text fades.
    fn carried_room(&self) -> Option<Bounds<Pixels>> {
        let field = self.last_bounds?;
        let faded = &self.faded;
        Some(Bounds::from_corners(
            field.origin + point(faded.left, faded.top),
            field.bottom_right() - point(faded.right + px(CARET_WIDTH), faded.bottom),
        ))
    }

    /// Puts the carried caret where the finger has it, as near as the field goes, and
    /// the field's own at the nearest place between letters.
    fn place_carried(&mut self, cx: &mut Context<'_, Self>) {
        let (Some(room), Some(carried)) = (self.carried_room(), &mut self.carried) else {
            return;
        };
        let row = self.last_rows.as_ref().map_or(room.size.height, |rows| rows.height) / 2.;
        let (top, foot) = (room.top() + row, room.bottom() - row);
        let at = point(
            carried.finger.x.min(room.right()).max(room.left()),
            carried.finger.y.min(foot).max(top),
        );
        for (along, at) in [(&mut carried.x, at.x), (&mut carried.y, at.y)] {
            along.head_for(at.into(), false);
        }
        self.move_to(self.index_for_drag(at), cx);
        // The finger has the scroll, not the caret.
        (self.reveal, self.keeps_clear) = (false, false);
        cx.notify();
    }

    /// Has the text go by under a caret carried to the field's edge, faster the further
    /// past it the finger is. Whether another frame is needed.
    fn step_carried(&mut self, cx: &mut Context<'_, Self>) -> bool {
        let Some((room, field)) = self.carried_room().zip(self.last_bounds) else {
            return false;
        };
        let width = self.last_layout.as_ref().map(|line| line.width);
        let Some(carried) = self.carried.as_mut().filter(|carried| carried.held) else {
            return false;
        };
        let past = |at: Pixels, from: Pixels, to: Pixels| {
            f32::from(at - at.min(to).max(from))
        };
        let (across, down) = (
            past(carried.finger.x, room.left(), room.right()),
            past(carried.finger.y, room.top(), room.bottom()),
        );
        let past = if self.last_rows.is_some() { down } else { across };
        if past == 0. {
            carried.went_by = None;
            return false;
        }
        let now = crate::motion::now();
        let first = carried.went_by.is_none();
        let dt = carried.went_by.replace(now).map_or(0., |last| {
            now.saturating_duration_since(last).as_secs_f32().min(0.05)
        });
        let by = px(drag_scroll_speed(past * CARRIED_PACE) * dt);
        let moved = match width {
            Some(width) if self.last_rows.is_none() => {
                let most = (width - (field.size.width - px(CARET_WIDTH))).max(px(0.));
                let to = (self.scroll_x + by).clamp(px(0.), most);
                std::mem::replace(&mut self.scroll_x, to) != to
            }
            _ => self.scroll_rows(by, cx),
        };
        if moved {
            self.place_carried(cx);
        }
        moved || first
    }

    /// Scrolls the rows by `by`: whether they had that far to go.
    fn scroll_rows(&mut self, by: Pixels, cx: &mut Context<'_, Self>) -> bool {
        let (Some(rows), Some(bounds)) = (&self.last_rows, self.last_bounds) else {
            return false;
        };
        let most = (rows.total() - bounds.size.height).max(px(0.));
        let to = (self.scroll_y + by).clamp(px(0.), most);
        let moved = to != self.scroll_y;
        if moved {
            self.scroll_y = to;
            cx.notify();
        }
        moved
    }

    fn on_wheel(&mut self, event: &ScrollWheelEvent, window: &mut Window, cx: &mut Context<'_, Self>) {
        let by = event.delta.pixel_delta(window.line_height()).y;
        // At either end what's round it scrolls on.
        if self.lines.is_some() && self.scroll_rows(-by, cx) {
            cx.stop_propagation();
        }
    }

    /// The character under the pointer (not the nearest caret position), so a
    /// double click on a word's last letter selects that word.
    fn index_under_pointer(&self, position: Point<Pixels>) -> usize {
        if let (Some(bounds), Some(rows)) = (self.last_bounds.as_ref(), self.last_rows.as_ref()) {
            return rows.under(position - bounds.origin + point(px(0.), self.scroll_y));
        }
        let (Some(bounds), Some(line)) = (self.last_bounds.as_ref(), self.last_layout.as_ref())
        else {
            return 0;
        };
        let x = position.x - bounds.left() + self.scroll_x;
        self.text_at(
            line.index_for_x(x)
                .unwrap_or_else(|| line.closest_index_for_x(x)),
        )
    }

    fn index_for_mouse_position(&self, position: Point<Pixels>) -> usize {
        if self.content.is_empty() {
            return 0;
        }
        if let (Some(bounds), Some(rows)) = (self.last_bounds.as_ref(), self.last_rows.as_ref()) {
            let y = position.y - bounds.top() + self.scroll_y;
            return rows.nearest(rows.row_at(y), position.x - bounds.left());
        }
        let (Some(bounds), Some(line)) = (self.last_bounds.as_ref(), self.last_layout.as_ref())
        else {
            return self.content.len();
        };
        if position.y < bounds.top() {
            return 0;
        }
        if position.y > bounds.bottom() {
            return self.content.len();
        }
        self.text_at(line.closest_index_for_x(position.x - bounds.left() + self.scroll_x))
    }

    // Boundaries.

    /// The Unicode word segment containing `offset`; a password is one.
    fn word_range_at(&self, offset: usize) -> Range<usize> {
        if self.secret {
            return 0..self.content.len();
        }
        // Emoji side by side are one word: each alone is a small thing to tap.
        let (mut found, mut emoji) = (0..0, false);
        for (start, word) in self.content.split_word_bound_indices() {
            let joins = emoji && is_emoji(word);
            if !joins {
                if offset < found.end {
                    break;
                }
                found.start = start;
            }
            found.end = start + word.len();
            emoji = is_emoji(word);
        }
        found
    }

    /// The start of the word before `offset`, past any spaces or
    /// punctuation; a password's start.
    fn previous_word_start(&self, offset: usize) -> usize {
        if self.secret {
            return 0;
        }
        previous_word_start(&self.content, offset)
    }

    /// The end of the word after `offset`, past any spaces or punctuation;
    /// a password's end.
    fn next_word_end(&self, offset: usize) -> usize {
        if self.secret {
            return self.content.len();
        }
        next_word_end(&self.content, offset)
    }

    fn previous_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .rev()
            .find_map(|(idx, _)| (idx < offset).then_some(idx))
            .unwrap_or(0)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .find_map(|(idx, _)| (idx > offset).then_some(idx))
            .unwrap_or(self.content.len())
    }

    // The caret's blink.

    /// The caret blinks again from now, shown.
    fn restart_blink(&mut self) {
        self.reveal = true;
        self.keeps_clear = self.dragging.is_none();
        self.column = None;
        // Whatever changed it, unless a finger is at it.
        if !self.touch.on() {
            (self.touch.by_touch, self.touch.menu) = (false, false);
        }
        self.blink_from = crate::motion::now();
        self.blink_wake = None;
        self.blink_timer = None;
    }

    /// How strongly the caret shows now, 0 to 1, and whether it's fading: it
    /// blinks as the desktop says, fading out and back in over
    /// [`CARET_FADE`], or switching with animations off. Still, one timer
    /// waits for its next fade and nothing is drawn; only a fade takes
    /// frames, for the caret alone, and they end with the blinking. Read from motion's clock, so
    /// a test that pins it pins the blink.
    fn caret_alpha(&mut self, cx: &mut Context<'_, Self>) -> (f32, Option<CaretFade>) {
        let blink = cx.cursor_blink();
        if !blink.enabled || blink.period.is_zero() {
            return (1., None);
        }
        let now = crate::motion::now();
        let elapsed = now.saturating_duration_since(self.blink_from);
        if blink.timeout.is_some_and(|timeout| elapsed >= timeout) {
            self.blink_timer = None;
            self.blink_wake = None;
            return (1., None);
        }
        let period = blink.period.max(Duration::from_millis(2));
        let fade = if crate::motion::animate(cx) {
            CARET_FADE.min(period / 4)
        } else {
            Duration::ZERO
        };
        let blinks = u32::try_from(elapsed.as_nanos() / period.as_nanos()).unwrap_or(u32::MAX);
        let began = period.saturating_mul(blinks);
        let (alpha, until) = match blink_at(elapsed.saturating_sub(began), period, fade) {
            Blink::Still(alpha, until) => (alpha, until),
            Blink::Fading(alpha) => {
                // Drawn once it's over, to wait for the next.
                self.blink_wake = None;
                self.blink_timer = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(fade).await;
                    let _ = this.update(cx, |_, cx| cx.notify());
                }));
                let fade = CaretFade {
                    began: self.blink_from + began,
                    period,
                    fade,
                };
                return (alpha, Some(fade));
            }
        };
        let next = self.blink_from + began + until;
        if self.blink_wake != Some(next) {
            self.blink_wake = Some(next);
            let wait = next.saturating_duration_since(now);
            self.blink_timer = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(wait).await;
                // It's due by the timer, whatever motion's clock says: one
                // held back in slow frames counts little of a still wait,
                // and would leave the caret still for good.
                let _ = this.update(cx, |input, cx| {
                    let from = crate::motion::now().checked_sub(began + until);
                    input.blink_from = from.unwrap_or(input.blink_from);
                    input.blink_wake = None;
                    cx.notify();
                });
            }));
        }
        (alpha, None)
    }

    // UTF-16, for the platform's input methods.

    fn offset_from_utf16(&self, offset: usize) -> usize {
        let mut utf8_offset = 0;
        let mut utf16_count = 0;
        for ch in self.content.chars() {
            if utf16_count >= offset {
                break;
            }
            utf16_count += ch.len_utf16();
            utf8_offset += ch.len_utf8();
        }
        utf8_offset
    }

    fn offset_to_utf16(&self, offset: usize) -> usize {
        let mut utf16_offset = 0;
        let mut utf8_count = 0;
        for ch in self.content.chars() {
            if utf8_count >= offset {
                break;
            }
            utf8_count += ch.len_utf8();
            utf16_offset += ch.len_utf16();
        }
        utf16_offset
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    fn range_from_utf16(&self, range_utf16: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range_utf16.start)..self.offset_from_utf16(range_utf16.end)
    }
}

impl EntityInputHandler for TextInput {
    fn menu_bounds(&self) -> Option<Bounds<Pixels>> {
        self.open_menu()
    }

    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<'_, Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        actual_range.replace(self.range_to_utf16(&range));
        Some(self.content[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<'_, Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selected_range),
            reversed: self.selection_reversed,
        })
    }

    fn select_range(&mut self, range: Range<usize>, _: &mut Window, cx: &mut Context<'_, Self>) {
        let range = self.range_from_utf16(&range);
        // Said again of what's selected already, it would put a finger's menu away.
        if range == self.selected_range {
            return;
        }
        self.move_to(range.start, cx);
        self.select_to(range.end, cx);
    }

    fn carry_caret(&mut self, to: Option<Point<Pixels>>, _: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(to) = to else {
            if let Some(carried) = &mut self.carried {
                carried.held = false;
            }
            return cx.notify();
        };
        self.finger_loses();
        let carried = self.carried.get_or_insert_with(|| Carried::new(to));
        (carried.held, carried.finger) = (true, to);
        self.place_carried(cx);
    }

    fn text_kind(&self) -> TextKind {
        match (self.secret, self.search) {
            (true, _) => TextKind::Secret,
            (_, true) => TextKind::Search,
            _ => TextKind::Plain,
        }
    }

    fn marked_text_range(&self, _window: &mut Window, _cx: &mut Context<'_, Self>) -> Option<Range<usize>> {
        self.marked_range
            .as_ref()
            .map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, _window: &mut Window, _cx: &mut Context<'_, Self>) {
        self.marked_range = None;
    }

    /// Typing, and an input method's finished text.
    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        window.typed();
        let composed = self.marked_range.is_some();
        let range = range_utf16
            .as_ref()
            .map(|range_utf16| self.range_from_utf16(range_utf16))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());
        // Letters typed at the caret join one step of history until a space
        // or punctuation ends the word; a composition already remembered
        // what was there when it began.
        let kind = if !composed
            && range.is_empty()
            && !new_text.is_empty()
            && new_text.chars().all(char::is_alphanumeric)
        {
            EditKind::Typing
        } else {
            EditKind::Other
        };
        let new_text = self.fitted(new_text);
        if composed {
            // What was there was remembered as the composition began: the
            // committed text is one edit, ending any word being typed.
            self.content =
                (self.content[0..range.start].to_owned() + &new_text + &self.content[range.end..])
                    .into();
            let caret = range.start + new_text.len();
            self.selected_range = caret..caret;
            self.selection_reversed = false;
            self.marked_range = None;
            self.last_edit = None;
            self.restart_blink();
            cx.emit(TextInputEvent::Changed);
            cx.notify();
        } else {
            self.edit(range, &new_text, kind, cx);
        }
    }

    /// An input method's text still being composed.
    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        window.typed();
        if self.marked_range.is_none() {
            self.remember(EditKind::Other);
        }
        self.last_edit = None;
        // As anything else put in the field: in one of one line, a newline
        // composed never gets in. Where it's selected within the composition is
        // counted in what was given.
        let given = new_text;
        let new_text = &self.fitted(given);
        let range = range_utf16
            .as_ref()
            .map(|range_utf16| self.range_from_utf16(range_utf16))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());
        self.content =
            (self.content[0..range.start].to_owned() + new_text + &self.content[range.end..])
                .into();
        self.marked_range =
            (!new_text.is_empty()).then(|| range.start..range.start + new_text.len());
        let within = |utf16: usize| {
            let given_offset = utf16_to_offset(given, utf16);
            self.fitted(&given[..given_offset]).len()
        };
        self.selected_range = new_selected_range_utf16
            .map(|new_range| range.start + within(new_range.start)..range.start + within(new_range.end))
            .unwrap_or_else(|| range.start + new_text.len()..range.start + new_text.len());
        self.selection_reversed = false;
        self.restart_blink();
        cx.emit(TextInputEvent::Changed);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<'_, Self>,
    ) -> Option<Bounds<Pixels>> {
        let range = self.range_from_utf16(&range_utf16);
        if let Some(rows) = &self.last_rows {
            let origin = bounds.origin - point(px(0.), self.scroll_y);
            let (from, to) = (rows.place(range.start), rows.place(range.end));
            // Beside its start, where it goes on to another row.
            let to = if to.y == from.y { to } else { from };
            let corner = origin + to + point(px(0.), rows.height);
            return Some(Bounds::from_corners(origin + from, corner));
        }
        let last_layout = self.last_layout.as_ref()?;
        Some(Bounds::from_corners(
            point(
                bounds.left() - self.scroll_x + last_layout.x_for_index(self.shown(range.start)),
                bounds.top(),
            ),
            point(
                bounds.left() - self.scroll_x + last_layout.x_for_index(self.shown(range.end)),
                bounds.bottom(),
            ),
        ))
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<'_, Self>,
    ) -> Option<usize> {
        let line_point = self.last_bounds?.localize(&point)?;
        if self.last_rows.is_some() {
            return Some(self.offset_to_utf16(self.index_under_pointer(point)));
        }
        let last_layout = self.last_layout.as_ref()?;
        let utf8_index = self.text_at(last_layout.index_for_x(line_point.x + self.scroll_x)?);
        Some(self.offset_to_utf16(utf8_index))
    }
}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let menu = self.touch_menu(window, cx);
        let name = self
            .label
            .clone()
            .or_else(|| (!self.placeholder.is_empty()).then(|| self.placeholder.clone()));
        // A password's value is read as the dots it shows.
        let value: SharedString = if self.masked() {
            DOT.to_string().repeat(self.content.chars().count()).into()
        } else {
            self.content.clone()
        };
        let field = cx.entity().downgrade();
        div()
            .id(ElementId::View(cx.entity_id()))
            .role(if self.secret {
                skaera::Role::PasswordInput
            } else if self.search {
                skaera::Role::SearchInput
            } else if self.lines.is_some() {
                skaera::Role::MultilineTextInput
            } else {
                skaera::Role::TextInput
            })
            .when_some(name, |input, name| input.aria_label(name))
            .when(!self.placeholder.is_empty(), |input| {
                input.aria_placeholder(self.placeholder.clone())
            })
            .when_some(self.error.clone(), |input, error| {
                input.aria_description(error).aria_invalid(true)
            })
            .when_some(
                self.warning.clone().filter(|_| self.error.is_none()),
                |input, warning| input.aria_description(warning),
            )
            .aria_value(value.clone())
            // Its text by character, with the caret and selection, for a
            // screen reader to follow.
            .aria_text({
                let (anchor, focus) = if self.selection_reversed {
                    (self.selected_range.end, self.selected_range.start)
                } else {
                    (self.selected_range.start, self.selected_range.end)
                };
                skaera::A11yText {
                    text: value,
                    anchor: self.character_of_offset(anchor),
                    focus: self.character_of_offset(focus),
                }
            })
            // A screen reader setting its text, as typing all of it would.
            .on_a11y_action(skaera::AccessibleAction::SetValue, {
                let field = field.clone();
                move |data, _, cx| {
                    if let Some(skaera::accesskit::ActionData::Value(text)) = data {
                        let text = SharedString::from(text.to_string());
                        field.update(cx, |field, cx| field.set_text(text, cx)).ok();
                    }
                }
            })
            // A screen reader moving the caret or selecting: the core gives
            // its positions as characters of the whole text.
            .on_a11y_action(
                skaera::AccessibleAction::SetTextSelection,
                move |data, _, cx| {
                    if let Some(skaera::accesskit::ActionData::SetTextSelection(selection)) = data {
                        let (anchor, focus) = (
                            selection.anchor.character_index,
                            selection.focus.character_index,
                        );
                        field
                            .update(cx, |field, cx| field.select_characters(anchor, focus, cx))
                            .ok();
                    }
                },
            )
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            // Its text is clipped as it's drawn: a finger reaches the ends of
            // what's selected from outside it.
            .map(|input| match self.lines {
                // As tall as its rows.
                Some(_) => input
                    .w_full()
                    .items_start()
                    .key_context(format!("{TEXT_INPUT_CONTEXT} {TEXT_LINES_CONTEXT}").as_str())
                    .on_scroll_wheel(cx.listener(Self::on_wheel))
                    .on_action(cx.listener(typing(Self::new_line)))
                    .on_action(cx.listener(typing(Self::up)))
                    .on_action(cx.listener(typing(Self::down)))
                    .on_action(cx.listener(typing(Self::select_up)))
                    .on_action(cx.listener(typing(Self::select_down)))
                    .on_action(cx.listener(typing(Self::row_start)))
                    .on_action(cx.listener(typing(Self::row_end)))
                    .on_action(cx.listener(typing(Self::select_row_start)))
                    .on_action(cx.listener(typing(Self::select_row_end))),
                None => input
                    .h_full()
                    .items_center()
                    .key_context(TEXT_INPUT_CONTEXT),
            })
            .track_focus(&self.focus_handle(cx))
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(typing(Self::backspace)))
            .on_action(cx.listener(typing(Self::delete)))
            .on_action(cx.listener(typing(Self::delete_word_left)))
            .on_action(cx.listener(typing(Self::delete_word_right)))
            .on_action(cx.listener(typing(Self::left)))
            .on_action(cx.listener(typing(Self::right)))
            .on_action(cx.listener(typing(Self::word_left)))
            .on_action(cx.listener(typing(Self::word_right)))
            .on_action(cx.listener(typing(Self::home)))
            .on_action(cx.listener(typing(Self::end)))
            .on_action(cx.listener(typing(Self::select_left)))
            .on_action(cx.listener(typing(Self::select_right)))
            .on_action(cx.listener(typing(Self::select_word_left)))
            .on_action(cx.listener(typing(Self::select_word_right)))
            .on_action(cx.listener(typing(Self::select_home)))
            .on_action(cx.listener(typing(Self::select_end)))
            .on_action(cx.listener(typing(Self::select_all_action)))
            .on_action(cx.listener(typing(Self::paste)))
            .on_action(cx.listener(typing(Self::cut)))
            .on_action(cx.listener(typing(Self::copy)))
            .on_action(cx.listener(typing(Self::undo_action)))
            .on_action(cx.listener(typing(Self::redo_action)))
            .on_action(cx.listener(Self::submit))
            .on_action(cx.listener(Self::cancel))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_down(MouseButton::Middle, cx.listener(Self::on_middle_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .child(TextElement {
                input: cx.entity(),
                interactive: true,
            })
            .children(menu)
    }
}

impl TextInput {
    /// `field`'s line as it stands, drawn without taking input: no focus,
    /// keyboard, input method or pointer, and no caret. For a field still
    /// showing as it fades out after closing.
    pub fn passive(field: Entity<TextInput>) -> impl IntoElement {
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .items_center()
            .overflow_hidden()
            .child(TextElement {
                input: field,
                interactive: false,
            })
    }
}

impl TextInput {
    /// `text` (what it shows) in runs to be shaped, what's selected in its
    /// own colour if it has one.
    fn runs(
        &self,
        style: &TextStyle,
        colour: Hsla,
        selected: Option<Hsla>,
        text: &str,
    ) -> Vec<TextRun> {
        let runs = self.plain_runs(style, colour, text);
        match selected.filter(|_| !self.selected_range.is_empty()) {
            Some(selected) => {
                let range = &self.selected_range;
                coloured(runs, self.shown(range.start)..self.shown(range.end), selected)
            }
            None => runs,
        }
    }

    fn plain_runs(&self, style: &TextStyle, colour: Hsla, text: &str) -> Vec<TextRun> {
        let run = TextRun {
            len: text.len(),
            font: style.font(),
            color: colour,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        // Text an input method is still composing is underlined.
        if let Some(marked_range) = self
            .marked_range
            .as_ref()
            .filter(|_| !self.secret && !self.content.is_empty())
        {
            vec![
                TextRun {
                    len: marked_range.start,
                    ..run.clone()
                },
                TextRun {
                    len: marked_range.end - marked_range.start,
                    underline: Some(UnderlineStyle {
                        color: Some(run.color),
                        thickness: px(1.0),
                        wavy: false,
                    }),
                    ..run.clone()
                },
                TextRun {
                    len: text.len() - marked_range.end,
                    ..run
                },
            ]
            .into_iter()
            .filter(|run| run.len > 0)
            .collect()
        } else {
            vec![run]
        }
    }

    /// Its text, or its placeholder, over as many rows as `width` makes it.
    fn shape_rows(
        &self,
        style: &TextStyle,
        (colour, selected): (Hsla, Option<Hsla>),
        height: Pixels,
        width: Pixels,
        window: &Window,
    ) -> Rows {
        let text = match self.content.is_empty() {
            true => self.placeholder.clone(),
            false => self.content.clone(),
        };
        let runs = self.runs(style, colour, selected, &text);
        let size = style.font_size.to_pixels(window.rem_size());
        // Room past the end of a row for the caret.
        Rows::shape(text, &runs, size, height, width - px(CARET_WIDTH), window)
    }
}

impl Focusable for TextInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

/// Draws the field's line, selection and caret, and hands the platform the
/// field's input handler while it has focus; or, not `interactive`, only
/// its line and selection.
struct TextElement {
    input: Entity<TextInput>,
    interactive: bool,
}

struct PrepaintState {
    line: Option<ShapedLine>,
    rows: Option<Rows>,
    cursor: Option<PaintQuad>,
    fading: Option<CaretFade>,
    selection: Vec<PaintQuad>,
    /// The lines at the ends of what's selected, by touch.
    ends: Vec<PaintQuad>,
    /// The letters grown under a finger, and whether that's still changing.
    swell: Option<Swell>,
    swelling: bool,
    /// Where a finger reaches it.
    reach: Option<Hitbox>,
    scroll_x: Pixels,
    scroll_y: Pixels,
    /// How far in from each edge its text fades, with more past there.
    fades: Edges<Pixels>,
}

impl IntoElement for TextElement {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for TextElement {
    type RequestLayoutState = ();
    type PrepaintState = PrepaintState;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        if let Some(lines) = self.input.read(cx).lines.clone() {
            // As tall as its text wraps to at the width it's given.
            let input = self.input.clone();
            let (text, height) = (window.text_style(), window.line_height());
            let measure = move |known: Size<Option<Pixels>>,
                                room: Size<AvailableSpace>,
                                window: &mut Window,
                                cx: &mut App| {
                let width = known.width.unwrap_or(match room.width {
                    AvailableSpace::Definite(width) => width,
                    _ => px(0.),
                });
                let colours = (text.color, None);
                let shaped = input.read(cx).shape_rows(&text, colours, height, width, window);
                let rows = shaped.count().clamp(*lines.start(), *lines.end().max(lines.start()));
                skaera::size(width, height * rows as f32)
            };
            return (window.request_measured_layout(style, measure), ());
        }
        style.size.height = window.line_height().into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let colours = cx.try_global::<TextInputStyle>().cloned().unwrap_or_default();
        let style = window.text_style();
        let focused = self.input.read(cx).focus_handle.is_focused(window);
        let active = window.is_window_active();
        // The caret, solid as the field takes the keyboard, then blinking.
        let interactive = self.interactive;
        let (caret_alpha, fading) = self.input.update(cx, |input, cx| {
            if !interactive {
                return (0., None);
            }
            if focused && !input.was_focused {
                input.restart_blink();
            }
            input.was_focused = focused;
            if !focused {
                (input.touch.by_touch, input.touch.menu) = (false, false);
            }
            if !focused || !active {
                input.blink_timer = None;
                input.blink_wake = None;
                input.carried = None;
                return (0., None);
            }
            // Carried, it doesn't blink.
            if input.carried.is_some() {
                return (1., None);
            }
            input.caret_alpha(cx)
        });
        // Fading, it's as strong as it paints itself.
        let caret_alpha = if fading.is_some() { 1. } else { caret_alpha };
        let caret_colour = colours
            .caret
            .or_else(|| cx.try_global::<crate::Style>().map(|style| style.accent));
        let selection_colour = colours
            .selection
            .or_else(|| cx.try_global::<crate::Style>().map(|style| style.text_selection))
            .unwrap_or_else(|| hsla(212. / 360., 0.75, 0.55, 0.35));
        // On a wash of the field's own, the text keeps its colour.
        let selected_text = match colours.selection {
            Some(_) => None,
            None => cx.try_global::<crate::Style>().map(|style| style.selected_text),
        };
        let reach = interactive.then(|| {
            let reach = bounds.dilate(px(touch::REACH));
            window.insert_hitbox(reach, HitboxBehavior::Normal)
        });
        let animate = crate::motion::animate(cx);
        let ends_colour = caret_colour.unwrap_or(style.color);
        let input = self.input.read(cx);
        let by_touch = input.touch.by_touch && focused && interactive;
        let content = input.content.clone();
        let selected_range = input.selected_range.clone();
        let cursor = input.cursor_offset();

        let (display_text, text_color) = if content.is_empty() {
            (
                input.placeholder.clone(),
                colours
                    .placeholder
                    .unwrap_or_else(|| style.color.opacity(0.5)),
            )
        } else {
            (input.display(), style.color)
        };
        let runs = input.runs(&style, text_color, selected_text, &display_text);

        if input.lines.is_some() {
            let height = window.line_height();
            let rows = input.shape_rows(&style, (text_color, selected_text), height, bounds.size.width, window);
            let most = (rows.total() - bounds.size.height).max(px(0.));
            let mut scroll_y = input.scroll_y.clamp(px(0.), most);
            let place = match content.is_empty() {
                true => Point::default(),
                false => rows.place(cursor),
            };
            let fade = fade_reach(height * 0.8, bounds.size.height);
            if input.reveal {
                let clear = if input.keeps_clear { fade } else { px(0.) };
                let above = place.y + height + clear - bounds.size.height;
                scroll_y = scroll_y.min(place.y - clear).max(above).clamp(px(0.), most);
            }
            let fades = Edges {
                top: scroll_y.min(fade),
                bottom: (most - scroll_y).min(fade),
                ..Edges::default()
            };
            let origin = bounds.origin - point(px(0.), scroll_y);
            let scale = window.scale_factor();
            let room = bounds.size.width - px(CARET_WIDTH);
            let (swell, swelling) = self
                .input
                .update(cx, |input, _| input.swell(None, Some(&rows), room, animate));
            let across = |row, x| swell.map_or(x, |swell| swell.across(row, x));
            // Square, as tall as the letters, and unbroken from row to row.
            let covered = rows.covered(&selected_range);
            let first = covered.first().map(|(row, ..)| *row);
            let last = covered.last().map(|(row, ..)| *row);
            let spare = rows.spare();
            let selection = match selected_range.is_empty() {
                true => Vec::new(),
                false => covered
                    .into_iter()
                    .map(|(row, from, to)| {
                        let clear = |end| if end == Some(row) { spare } else { px(0.) };
                        let top = height * row as f32;
                        let (from, to) = (across(row, from), across(row, to));
                        let from = origin + point(from, top + clear(first));
                        let to = origin + point(to, top + height - clear(last));
                        fill(pixel_rect(from, to, scale), selection_colour)
                    })
                    .collect(),
            };
            let shows = selected_range.is_empty() && caret_alpha > 0.;
            let cursor = shows.then(|| {
                let (row, x) = rows.edge(cursor, false);
                let x = match content.is_empty() {
                    true => px(0.),
                    false => across(row, held_at(swell, Held::Caret, x)),
                };
                let from = origin + point(x, place.y);
                let colour = caret_colour.unwrap_or(style.color).opacity(caret_alpha);
                caret(from, from.y + height, swell, colour, scale)
            });
            let ends = match by_touch && !selected_range.is_empty() {
                false => Vec::new(),
                true => [(Held::Start, selected_range.start), (Held::End, selected_range.end)]
                    .into_iter()
                    .map(|(end, at)| {
                        let (row, x) = rows.edge(at, end == Held::End);
                        let x = across(row, held_at(swell, end, x));
                        let top = origin + point(x, height * row as f32 + spare);
                        end_line(end, top, height - spare * 2., swell, ends_colour, scale)
                    })
                    .collect(),
            };
            return PrepaintState {
                line: None,
                rows: Some(rows),
                cursor,
                fading,
                selection,
                ends,
                swell,
                swelling,
                reach,
                scroll_x: px(0.),
                scroll_y,
                fades,
            };
        }

        let font_size = style.font_size.to_pixels(window.rem_size());
        let line = window
            .text_system()
            .shape_line(display_text, font_size, &runs, None);

        let cursor_pos = if input.content.is_empty() {
            px(0.)
        } else {
            line.x_for_index(input.shown(cursor))
        };
        let fade = fade_reach(window.line_height() * 1.25, bounds.size.width);
        let clear = if input.keeps_clear { fade } else { px(0.) };
        let scroll_x = reveal_caret(input.scroll_x, cursor_pos, line.width, bounds.size.width, clear);
        let more = line.width - (bounds.size.width - px(CARET_WIDTH)) - scroll_x;
        let fades = Edges {
            left: scroll_x.min(fade),
            right: more.clamp(px(0.), fade),
            ..Edges::default()
        };
        let origin_x = bounds.left() - scroll_x;
        let scale = window.scale_factor();
        let from_x = line.x_for_index(input.shown(selected_range.start));
        let to_x = line.x_for_index(input.shown(selected_range.end));
        let room = bounds.size.width - px(CARET_WIDTH);
        let (swell, swelling) =
            self.input.update(cx, |input, _| input.swell(Some(&line), None, room, animate));
        let across = |end, x| {
            let x = held_at(swell, end, x);
            origin_x + swell.map_or(x, |swell| swell.across(0, x))
        };
        let mut ends = Vec::new();
        let (selection, cursor) = if selected_range.is_empty() {
            let x = across(Held::Caret, cursor_pos);
            (
                Vec::new(),
                (caret_alpha > 0.).then(|| {
                    let colour = caret_colour.unwrap_or(style.color).opacity(caret_alpha);
                    caret(point(x, bounds.top()), bounds.bottom(), swell, colour, scale)
                }),
            )
        } else {
            // Square, and no wider or taller than the letters.
            let spare = spare_height(bounds.size.height, line.ascent, line.descent);
            let from = point(across(Held::Start, from_x), bounds.top() + spare);
            let to = point(across(Held::End, to_x), bounds.bottom() - spare);
            if by_touch {
                let tall = to.y - from.y;
                ends = [(Held::Start, from.x), (Held::End, to.x)]
                    .map(|(end, x)| end_line(end, point(x, from.y), tall, swell, ends_colour, scale))
                    .into();
            }
            (vec![fill(pixel_rect(from, to, scale), selection_colour)], None)
        };
        PrepaintState {
            line: Some(line),
            rows: None,
            cursor,
            fading,
            selection,
            ends,
            swell,
            swelling,
            reach,
            scroll_x,
            scroll_y: px(0.),
            fades,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        if self.interactive {
            let focus_handle = self.input.read(cx).focus_handle.clone();
            window.handle_input(
                &focus_handle,
                ElementInputHandler::new(bounds, self.input.clone()),
                cx,
            );
        }
        let (line, rows) = (prepaint.line.take(), prepaint.rows.take());
        let animate = crate::motion::animate(cx);
        let carried = prepaint.cursor.take().and_then(|landing| {
            let held = self.input.update(cx, |input, _| {
                let carried = input.carried.as_mut()?;
                let (caret, moving) = carried.sample(&landing, animate);
                let held = carried.held;
                if !held && !moving {
                    // It has landed, and blinks from now.
                    input.carried = None;
                    input.restart_blink();
                    crate::motion::next_frame(window);
                }
                Some((caret, moving, held))
            });
            // Once it's let go, only the one on its way there shows.
            if held.as_ref().is_none_or(|(_, moving, held)| *held || !moving) {
                let mut landing = landing;
                if let Some((_, _, true)) = held {
                    landing.background = landing.background.opacity(LANDING_OPACITY);
                }
                prepaint.cursor = Some(landing);
            }
            held.filter(|(_, moving, held)| *held || *moving)
        });
        let seen = window.content_mask().bounds;
        let swell = prepaint.swell;
        // The lines at its ends go a little past it, and larger letters over
        // a single line.
        let past = match (swell.is_some() || !prepaint.ends.is_empty(), &rows) {
            (false, _) => skaera::size(px(0.), px(0.)),
            (true, Some(_)) => skaera::size(px(END_PAST), px(0.)),
            (true, None) => skaera::size(px(END_PAST), px(END_PAST)),
        };
        let clip = Bounds::from_corners(
            bounds.origin - point(past.width, past.height),
            bounds.bottom_right() + point(past.width, past.height),
        );
        window.with_content_mask(Some(skaera::ContentMask::new(clip)), |window| {
            for selection in prepaint.selection.drain(..) {
                window.paint_quad(selection)
            }
            let origin = bounds.origin - point(prepaint.scroll_x, prepaint.scroll_y);
            // A line that fails to paint leaves the field blank rather than
            // taking the window down.
            window.with_faded_edges(bounds, prepaint.fades, |window| {
                if let Some(line) = &line {
                    let height = window.line_height();
                    let _ = match swell {
                        Some(swell) => {
                            let spread = |row, x| (swell.across(row, x), swell.size(row, x));
                            line.paint_spread(origin, height, &spread, window)
                        }
                        None => line.paint(origin, height, window, cx),
                    };
                }
                for (first, line) in rows.iter().flat_map(Rows::drawn) {
                    let at = origin + point(px(0.), window.line_height() * first as f32);
                    let through = first + line.wrap_boundaries().len();
                    if let Some(swell) = swell.filter(|swell| (first..=through).contains(&swell.row)) {
                        let spread = |row, x| (swell.across(first + row, x), swell.size(first + row, x));
                        let _ = line.paint_spread(at, window.line_height(), &spread, window);
                        continue;
                    }
                    let _ = line.paint(
                        at,
                        window.line_height(),
                        TextAlign::Left,
                        None,
                        window,
                        cx,
                    );
                }
            });
            for end in prepaint.ends.drain(..) {
                window.paint_quad(end);
            }
            if let Some(cursor) = prepaint.cursor.take() {
                match prepaint.fading {
                    Some(fade) => {
                        crate::motion::paint_moving(window, move |shapes| {
                            let (alpha, fading) = fade.sample();
                            let mut caret = cursor.clone();
                            caret.background = caret.background.opacity(alpha);
                            shapes.paint_quad(caret);
                            fading
                        });
                    }
                    None => window.paint_quad(cursor),
                }
            }
        });

        // Over the field's edge too, as it's larger than its row.
        if let Some((caret, moving, _)) = carried {
            window.paint_quad(caret);
            if moving {
                crate::motion::next_frame(window);
            }
        }

        let interactive = self.interactive;
        let animating = self.input.update(cx, |input, cx| {
            input.last_layout = line;
            input.last_rows = rows;
            input.scroll_y = prepaint.scroll_y;
            input.reveal = false;
            input.last_bounds = Some(bounds);
            input.scroll_x = prepaint.scroll_x;
            input.faded = prepaint.fades;
            input.touch.seen = seen;
            // Drawn only to be looked at, it hears no release: a drag begun
            // before would stay, and follow the bare pointer once it's in use again.
            if !interactive {
                input.end_drag();
            }
            let dragged = input.dragging.is_some() && input.step_drag_scroll(cx);
            interactive && (dragged || input.step_carried(cx))
        });
        if let Some(reach) = &prepaint.reach {
            touch::listen(&self.input, reach, window);
        }
        if animating || prepaint.swelling {
            crate::motion::next_frame(window);
        }
        if interactive && self.input.read(cx).dragging.is_some() {
            // Follow the drag anywhere in the window, not only over the field.
            let input = self.input.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if phase != DispatchPhase::Capture {
                    return;
                }
                input.update(cx, |input, cx| {
                    // The button came up where the field couldn't hear it (it was
                    // hidden, or not in use, just then): the drag is over.
                    if event.pressed_button != Some(MouseButton::Left) {
                        input.end_drag();
                        cx.notify();
                        return;
                    }
                    input.drag_to(event.position, cx);
                });
            });
            let input = self.input.clone();
            window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                    input.update(cx, |input, cx| {
                        if input.dragging.is_some() {
                            input.end_drag();
                            input.share_selection(cx);
                        }
                        cx.notify();
                    });
                }
            });
        }
    }
}

/// How far past the field the lines at the ends of what's selected may be drawn.
const END_PAST: f32 = 4.;

/// Where `end`, `x` along its row, is drawn: on its way there, if it's the one
/// a finger pulls.
fn held_at(swell: Option<Swell>, end: Held, x: Pixels) -> Pixels {
    match swell.filter(|swell| swell.end == end) {
        Some(swell) => px(swell.at),
        None => x,
    }
}

/// The caret from `from` down to `bottom`, with rounded ends: thicker and
/// taller as a finger holds it.
fn caret(
    from: Point<Pixels>,
    bottom: Pixels,
    swell: Option<Swell>,
    colour: Hsla,
    scale: f32,
) -> PaintQuad {
    let (wider, taller) = Swell::bar(swell, Held::Caret);
    let width = px(CARET_WIDTH) + wider;
    let from = from - point(wider / 2., taller);
    let to = point(from.x + width, bottom + taller);
    fill(pixel_rect(from, to, scale), colour).corner_radii(width / 2.)
}

/// The line at one `end` of what's selected, about where the letters part.
fn end_line(
    end: Held,
    top: Point<Pixels>,
    tall: Pixels,
    swell: Option<Swell>,
    colour: Hsla,
    scale: f32,
) -> PaintQuad {
    let (wider, taller) = Swell::bar(swell, end);
    let width = px(CARET_WIDTH) + wider;
    let from = top - point(width / 2., taller);
    let to = point(from.x + width, top.y + tall + taller);
    fill(pixel_rect(from, to, scale), colour).corner_radii(width / 2.)
}

/// The byte offset in `text` of the UTF-16 offset `utf16`, its end past
/// the last.
fn utf16_to_offset(text: &str, utf16: usize) -> usize {
    let mut count = 0;
    for (at, c) in text.char_indices() {
        if count >= utf16 {
            return at;
        }
        count += c.len_utf16();
    }
    text.len()
}

/// The line of `text` that `offset` is in, without its break.
fn line_at(text: &str, offset: usize) -> Range<usize> {
    let start = text[..offset].rfind('\n').map_or(0, |at| at + 1);
    let end = text[offset..].find('\n').map_or(text.len(), |at| offset + at);
    start..end
}

/// Pasted text on one line: its line breaks as spaces.
fn one_line(text: &str) -> String {
    text.replace("\r\n", " ").replace(['\n', '\r'], " ")
}

/// `text` as a field of one line holds it, itself when it has no line breaks.
fn held_on_one_line(text: SharedString) -> SharedString {
    match text.contains(['\n', '\r']) {
        true => one_line(&text).into(),
        false => text,
    }
}

/// Whether a word segment is an emoji.
fn is_emoji(segment: &str) -> bool {
    let mut letters = segment.chars();
    letters.next().is_some_and(|first| matches!(
        first,
        '\u{1f000}'..='\u{1faff}' | '\u{2600}'..='\u{27bf}' | '\u{2b50}' | '\u{2b55}'
    ))
        || letters.any(|c| c == '\u{fe0f}')
}

/// Whether a word segment is a word, rather than spaces or punctuation.
fn is_word(segment: &str) -> bool {
    segment.chars().any(char::is_alphanumeric)
}

/// The start of the word before `offset` in `text`, past any spaces or
/// punctuation between.
fn previous_word_start(text: &str, offset: usize) -> usize {
    text.split_word_bound_indices()
        .rev()
        .find(|(start, segment)| *start < offset && is_word(segment))
        .map_or(0, |(start, _)| start)
}

/// The end of the word after `offset` in `text`, past any spaces or
/// punctuation between.
fn next_word_end(text: &str, offset: usize) -> usize {
    text.split_word_bound_indices()
        .find(|(start, segment)| start + segment.len() > offset && is_word(segment))
        .map_or(text.len(), |(start, segment)| start + segment.len())
}

/// The room above a line's letters, and below them, in a row of `height`.
fn spare_height(height: Pixels, ascent: Pixels, descent: Pixels) -> Pixels {
    ((height - ascent - descent) / 2.).max(px(0.))
}

/// A rectangle from `from` to `to` with every edge on whole device pixels,
/// so the selection and caret are crisp; its top and bottom snap inward, so
/// it never reaches the field's clip edge.
fn pixel_rect(from: Point<Pixels>, to: Point<Pixels>, scale: f32) -> Bounds<Pixels> {
    let snap = |v: Pixels| px((f32::from(v) * scale).round() / scale);
    let up = |v: Pixels| px((f32::from(v) * scale - 1e-3).ceil() / scale);
    let down = |v: Pixels| px((f32::from(v) * scale + 1e-3).floor() / scale);
    Bounds::from_corners(
        point(snap(from.x), up(from.y)),
        point(snap(to.x), down(to.y)),
    )
}

/// Edge auto-scroll speed, in pixels a second, for a pointer `overshoot`
/// pixels past the field: gentle near the edge, capped far out.
fn drag_scroll_speed(overshoot: f32) -> f32 {
    overshoot.signum() * (40. + 14. * overshoot.abs()).min(1400.)
}

/// How far in from an edge a field's text fades with more of it past there:
/// `most`, but never so far that little of the field is left whole.
fn fade_reach(most: Pixels, viewport: Pixels) -> Pixels {
    most.min(viewport / 4.)
}

/// The scroll that keeps the caret in view and `clear` of the edges, but where
/// the text ends, moving as little as possible.
fn reveal_caret(scroll: Pixels, caret: Pixels, width: Pixels, viewport: Pixels, clear: Pixels) -> Pixels {
    let visible = (viewport - px(2.)).max(px(0.));
    let max = (width - visible).max(px(0.));
    let clear = clear.min(visible / 2.);
    scroll
        .min(caret - clear)
        .max(caret + clear - visible)
        .clamp(px(0.), max)
}

/// `runs` with what's in `range` in `colour`.
fn coloured(runs: Vec<TextRun>, range: Range<usize>, colour: Hsla) -> Vec<TextRun> {
    let mut out = Vec::with_capacity(runs.len() + 2);
    let mut at = 0;
    for run in runs {
        let end = at + run.len;
        let (from, to) = (range.start.clamp(at, end), range.end.clamp(at, end));
        for (len, color) in [(from - at, run.color), (to - from, colour), (end - to, run.color)] {
            if len > 0 {
                out.push(TextRun {
                    len,
                    color,
                    ..run.clone()
                });
            }
        }
        at = end;
    }
    out
}

/// Where `offset` in `text` falls in what a field shows: the same, except
/// for a password's dots.
fn shown_offset(text: &str, offset: usize, secret: bool) -> usize {
    if secret {
        text[..offset.min(text.len())].chars().count() * DOT.len_utf8()
    } else {
        offset
    }
}

/// `text`'s offset for an offset `shown` in what a field shows.
fn text_offset(text: &str, shown: usize, secret: bool) -> usize {
    if secret {
        text.char_indices()
            .nth(shown / DOT.len_utf8())
            .map_or(text.len(), |(at, _)| at)
    } else {
        shown
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn the_caret_fades_out_and_back_in_as_it_blinks() {
        use super::{Blink, blink_at};
        use std::time::Duration;
        let ms = Duration::from_millis;
        let (period, fade) = (ms(1200), ms(150));
        assert_eq!(blink_at(ms(0), period, fade), Blink::Still(1., ms(450)));
        assert_eq!(blink_at(ms(700), period, fade), Blink::Still(0., ms(1050)));
        for t in [ms(525), ms(1125)] {
            let Blink::Fading(alpha) = blink_at(t, period, fade) else {
                panic!("still at {t:?}");
            };
            assert!((0.2..0.8).contains(&alpha), "{alpha}");
        }
        // Without animations it switches.
        let none = Duration::ZERO;
        assert_eq!(blink_at(ms(599), period, none), Blink::Still(1., ms(600)));
        assert_eq!(blink_at(ms(600), period, none), Blink::Still(0., period));
    }

    use super::*;
    use skaera::{TestAppContext, VisualTestContext};

    /// A window holding one field, focused, with `text` in it.
    fn field<'a>(
        text: &str,
        cx: &'a mut TestAppContext,
    ) -> (Entity<TextInput>, &'a mut VisualTestContext) {
        struct Holder(Entity<TextInput>);
        impl Render for Holder {
            fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
                div().w(px(300.)).h(px(30.)).child(self.0.clone())
            }
        }
        let text = text.to_string();
        let (holder, cx) = cx.add_window_view(move |_, cx| {
            Holder(cx.new(|cx| TextInput::new(text, "Search", cx)))
        });
        let input = holder.read_with(cx, |holder, _| holder.0.clone());
        cx.update(|window, cx| window.focus(&input.read(cx).focus_handle(cx)));
        cx.run_until_parked();
        (input, cx)
    }

    /// A page with a field that has the focus slides as any other, and what's
    /// typed still goes in it.
    #[skaera::test]
    fn a_page_its_typed_in_slides(cx: &mut TestAppContext) {
        use skaera::{ScrollDelta, ScrollWheelEvent, StatefulInteractiveElement as _};
        struct Page(Entity<TextInput>, skaera::ScrollHandle, usize);
        impl Render for Page {
            fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
                self.2 += 1;
                let field = div().w(px(100.)).h(px(30.)).child(self.0.clone());
                div()
                    .id("page")
                    .size(px(100.))
                    .overflow_y_scroll()
                    .track_scroll(&self.1)
                    .child(field)
                    .child(div().h(px(1000.)).flex_none())
            }
        }
        cx.disable_accessibility();
        let (page, cx) = cx.add_window_view(move |_, cx| {
            let field = cx.new(|cx| TextInput::new("", "Search", cx));
            Page(field, skaera::ScrollHandle::new(), 0)
        });
        let field = page.read_with(cx, |page, _| page.0.clone());
        cx.update(|window, cx| window.focus(&field.read(cx).focus_handle(cx)));
        cx.run_until_parked();
        let wheel = |cx: &mut VisualTestContext| {
            cx.simulate_event(ScrollWheelEvent {
                position: skaera::point(px(50.), px(50.)),
                delta: ScrollDelta::Pixels(skaera::point(px(0.), px(-3.))),
                ..Default::default()
            });
            cx.update(|window, cx| window.run_next_frame(cx));
            cx.run_until_parked();
        };
        wheel(cx);
        wheel(cx);
        let drawn = page.read_with(cx, |page, _| page.2);
        for _ in 0..8 {
            wheel(cx);
        }
        let (now, at) = page.read_with(cx, |page, _| (page.2, page.1.offset().y));
        assert_eq!((now, at), (drawn, px(-30.)));
        cx.simulate_input("sodium");
        assert_eq!(state(&field, cx).0, "sodium");
    }

    fn state(input: &Entity<TextInput>, cx: &mut VisualTestContext) -> (String, Range<usize>) {
        input.read_with(cx, |input, _| {
            (input.text().to_string(), input.selected_range())
        })
    }

    #[skaera::test]
    fn whats_selected_is_in_its_own_colour(cx: &mut TestAppContext) {
        let (input, cx) = field("beach at sunset", cx);
        let (ink, tone) = (skaera::white(), skaera::red());
        let lengths = |range: Range<usize>, cx: &mut VisualTestContext| {
            input.update_in(cx, |input, window, _| {
                input.selected_range = range;
                let style = window.text_style();
                let runs = input.runs(&style, ink, Some(tone), input.text());
                let runs = runs.iter().map(|run| (run.len, run.color == tone));
                runs.collect::<Vec<_>>()
            })
        };
        assert_eq!(lengths(6..8, cx), [(6, false), (2, true), (7, false)]);
        assert_eq!(lengths(0..15, cx), [(15, true)]);
        assert_eq!(lengths(4..4, cx), [(15, false)]);
    }

    /// The caret blinks by motion's clock: a timer for when it next fades or
    /// has faded, frames only while it does, and neither once blinking times
    /// out.
    #[skaera::test]
    fn the_caret_draws_only_as_it_fades(cx: &mut TestAppContext) {
        crate::motion::freeze_clock(Some(std::time::Instant::now()));
        let (input, cx) = field("abc", cx);
        let at = |ms: u64, cx: &mut VisualTestContext| {
            crate::motion::advance(Duration::from_millis(ms));
            input.update(cx, |input, cx| {
                let (alpha, fading) = input.caret_alpha(cx);
                (alpha, fading.is_some(), input.blink_timer.is_some())
            })
        };
        assert_eq!(at(0, cx), (1., false, true));
        let (alpha, fading, timer) = at(525, cx);
        assert!(alpha > 0. && alpha < 1. && fading && timer);
        assert_eq!(at(175, cx), (0., false, true));
        assert_eq!(at(600, cx), (1., false, true));
        assert_eq!(at(10_000, cx), (1., false, false));
        crate::motion::freeze_clock(None);
    }

    /// An app that holds motion's clock back in slow frames counts little of
    /// a still wait, but the caret still fades when its timer is up.
    #[skaera::test]
    fn the_caret_blinks_though_motions_clock_lags(cx: &mut TestAppContext) {
        crate::motion::freeze_clock(Some(std::time::Instant::now()));
        let (input, cx) = field("abc", cx);
        input.update(cx, |input, cx| {
            input.restart_blink();
            let (alpha, fading) = input.caret_alpha(cx);
            assert!(alpha == 1. && fading.is_none());
        });
        crate::motion::advance(Duration::from_millis(34));
        cx.executor().advance_clock(Duration::from_millis(460));
        cx.run_until_parked();
        crate::motion::advance(Duration::from_millis(75));
        let (alpha, fading) = input.update(cx, |input, cx| input.caret_alpha(cx));
        assert!(fading.is_some() && alpha > 0. && alpha < 1., "{alpha}");
        crate::motion::freeze_clock(None);
    }

    #[test]
    fn a_highlight_is_as_tall_as_the_letters() {
        assert_eq!(spare_height(px(22.), px(14.), px(4.)), px(2.));
        // Never taller than the line.
        assert_eq!(spare_height(px(16.), px(14.), px(4.)), px(0.));
    }

    /// What an input method composes and commits is one line, and the
    /// commit is a step of history of its own, ending the word typed
    /// before it.
    #[skaera::test]
    fn a_composition_is_one_line_and_one_step(cx: &mut TestAppContext) {
        let (input, cx) = field("", cx);
        cx.simulate_input("ab");
        input.update_in(cx, |input, window, cx| {
            input.replace_and_mark_text_in_range(None, "x\n", Some(1..1), window, cx);
        });
        assert_eq!(state(&input, cx), ("abx ".to_string(), 3..3));
        input.update_in(cx, |input, window, cx| {
            input.replace_text_in_range(None, "x\ny", window, cx);
        });
        assert_eq!(state(&input, cx).0, "abx y");
        cx.simulate_input("cd");
        cx.simulate_keystrokes("ctrl-z");
        assert_eq!(state(&input, cx).0, "abx y");
        cx.simulate_keystrokes("ctrl-z");
        assert_eq!(state(&input, cx).0, "ab");
    }

    /// Emptied (Escape or Clear in a search field), undo brings the text
    /// back.
    #[skaera::test]
    fn emptying_a_field_can_be_undone(cx: &mut TestAppContext) {
        let (input, cx) = field("harbour", cx);
        input.update(cx, |input, cx| input.clear(cx));
        assert_eq!(state(&input, cx).0, "");
        cx.simulate_keystrokes("ctrl-z");
        assert_eq!(state(&input, cx).0, "harbour");
        cx.simulate_keystrokes("ctrl-shift-z");
        assert_eq!(state(&input, cx).0, "");
    }

    #[skaera::test]
    fn ctrl_arrows_move_by_word(cx: &mut TestAppContext) {
        let (input, cx) = field("one two, three", cx);
        cx.simulate_keystrokes("ctrl-left");
        assert_eq!(state(&input, cx).1, 9..9);
        cx.simulate_keystrokes("ctrl-left");
        assert_eq!(state(&input, cx).1, 4..4);
        cx.simulate_keystrokes("ctrl-right");
        assert_eq!(state(&input, cx).1, 7..7);
        cx.simulate_keystrokes("home ctrl-shift-right");
        assert_eq!(state(&input, cx).1, 0..3);
    }

    #[skaera::test]
    fn ctrl_backspace_and_delete_remove_words(cx: &mut TestAppContext) {
        let (input, cx) = field("one two three", cx);
        cx.simulate_keystrokes("ctrl-backspace");
        assert_eq!(state(&input, cx).0, "one two ");
        cx.simulate_keystrokes("home ctrl-delete");
        assert_eq!(state(&input, cx).0, " two ");
    }

    #[skaera::test]
    fn shift_home_and_end_select_to_either_end(cx: &mut TestAppContext) {
        let (input, cx) = field("abcdef", cx);
        cx.simulate_keystrokes("left left shift-home");
        assert_eq!(state(&input, cx).1, 0..4);
        // Left with a selection goes to its start.
        cx.simulate_keystrokes("left");
        assert_eq!(state(&input, cx).1, 0..0);
        cx.simulate_keystrokes("shift-end");
        assert_eq!(state(&input, cx).1, 0..6);
    }

    #[skaera::test]
    fn typing_undoes_a_word_at_a_time(cx: &mut TestAppContext) {
        let (input, cx) = field("", cx);
        cx.simulate_input("hello");
        cx.simulate_input(" ");
        cx.simulate_input("world");
        assert_eq!(state(&input, cx).0, "hello world");
        cx.simulate_keystrokes("ctrl-z");
        assert_eq!(state(&input, cx).0, "hello ");
        cx.simulate_keystrokes("ctrl-z ctrl-z");
        assert_eq!(state(&input, cx).0, "");
        cx.simulate_keystrokes("ctrl-shift-z");
        assert_eq!(state(&input, cx).0, "hello");
        cx.simulate_keystrokes("ctrl-y ctrl-y");
        assert_eq!(state(&input, cx).0, "hello world");
        // An edit after undoing leaves nothing to redo.
        cx.simulate_keystrokes("ctrl-z backspace ctrl-y");
        assert_eq!(state(&input, cx).0, "hello");
    }

    /// Hidden, the focus ring stays so while a field is typed in, or its caret moves. What the
    /// field has no use for brings it, and it isn't taken away by typing.
    #[skaera::test]
    fn typing_leaves_the_focus_ring_as_it_was(cx: &mut TestAppContext) {
        let (input, cx) = field("ab", cx);
        let seen = |cx: &mut VisualTestContext| cx.update(|window, _| window.focus_visible());
        assert!(!seen(cx));
        for keys in ["c", "space", "backspace", "left", "shift-right", "home", "ctrl-a", "ctrl-z"] {
            cx.simulate_keystrokes(keys);
            assert!(!seen(cx), "{keys}");
        }
        assert_eq!(state(&input, cx).0, "abc ", "it was all heard");
        // Such as an arrow in a search, which moves about the list under it.
        cx.simulate_keystrokes("down");
        assert!(seen(cx));
        cx.simulate_keystrokes("c left");
        assert!(seen(cx));
        // Hidden once no key has come for a while, it isn't back for the next letter.
        cx.executor().advance_clock(std::time::Duration::from_millis(3100));
        cx.run_until_parked();
        assert!(!seen(cx));
        cx.simulate_keystrokes("d");
        assert!(!seen(cx));
    }

    #[skaera::test]
    fn backspaces_in_a_row_undo_together(cx: &mut TestAppContext) {
        let (input, cx) = field("abcdef", cx);
        cx.simulate_keystrokes("backspace backspace backspace");
        assert_eq!(state(&input, cx).0, "abc");
        cx.simulate_keystrokes("ctrl-z");
        assert_eq!(state(&input, cx).0, "abcdef");
    }

    #[skaera::test]
    fn clipboard_keys_cut_copy_and_paste(cx: &mut TestAppContext) {
        let (input, cx) = field("abc", cx);
        cx.simulate_keystrokes("shift-left shift-left ctrl-x");
        assert_eq!(state(&input, cx).0, "a");
        cx.simulate_keystrokes("home shift-insert");
        assert_eq!(state(&input, cx).0, "bca");
        cx.simulate_keystrokes("ctrl-a ctrl-insert end ctrl-v");
        assert_eq!(state(&input, cx).0, "bcabca");
    }

    #[skaera::test]
    fn a_password_moves_and_deletes_as_a_whole(cx: &mut TestAppContext) {
        let (input, cx) = field("", cx);
        input.update(cx, |input, cx| {
            input.secret = true;
            input.set_text("hunter two", cx);
        });
        cx.simulate_keystrokes("ctrl-left");
        assert_eq!(state(&input, cx).1, 0..0);
        cx.simulate_keystrokes("end ctrl-backspace");
        assert_eq!(state(&input, cx).0, "");
        // And keeps no history.
        cx.simulate_keystrokes("ctrl-z");
        assert_eq!(state(&input, cx).0, "");
    }

    #[skaera::test]
    fn delayed_pastes_arrive_in_request_order(cx: &mut TestAppContext) {
        let (input, cx) = field("", cx);
        cx.update(|window, cx| {
            input.update(cx, |input, cx| {
                let timer = cx.background_executor().timer(Duration::from_millis(20));
                let slow = cx.spawn(async move |_, _| {
                    timer.await;
                    Some(ClipboardItem::new_string("first".into()))
                });
                let fast = Task::ready(Some(ClipboardItem::new_string("second".into())));
                input.paste_from(slow, window, cx);
                input.paste_from(fast, window, cx);
            });
        });
        cx.run_until_parked();
        assert_eq!(state(&input, cx).0, "");
        cx.executor().advance_clock(Duration::from_millis(30));
        cx.run_until_parked();
        assert_eq!(state(&input, cx).0, "firstsecond");
    }

    #[skaera::test]
    fn a_late_paste_does_not_replace_new_typing(cx: &mut TestAppContext) {
        let (input, cx) = field("initial", cx);
        cx.write_to_clipboard(ClipboardItem::new_string("late".into()));
        cx.update(|window, cx| {
            input.update(cx, |input, cx| {
                input.paste(&Paste, window, cx);
                input.set_text("new", cx);
            });
        });
        cx.run_until_parked();
        assert_eq!(state(&input, cx).0, "new");
    }

    #[skaera::test]
    fn pasted_lines_become_one(cx: &mut TestAppContext) {
        let (input, cx) = field("", cx);
        cx.write_to_clipboard(ClipboardItem::new_string("one\ntwo\r\nthree".into()));
        cx.simulate_keystrokes("ctrl-v");
        assert_eq!(state(&input, cx).0, "one two three");
    }

    #[test]
    fn words_skip_spaces_and_punctuation() {
        let text = "one, two  three";
        assert_eq!(next_word_end(text, 3), 8);
        assert_eq!(previous_word_start(text, 10), 5);
        assert_eq!(previous_word_start(text, 0), 0);
        assert_eq!(next_word_end(text, text.len()), text.len());
    }

    #[test]
    fn a_passwords_dots_map_to_its_letters() {
        let text = "pä55";
        // "ä" is two bytes; each dot three.
        assert_eq!(shown_offset(text, 3, true), 6);
        assert_eq!(text_offset(text, 6, true), 3);
        assert_eq!(text_offset(text, 12, true), text.len());
        assert_eq!(shown_offset(text, 3, false), 3);
    }

    #[test]
    fn selection_and_caret_sit_on_whole_pixels() {
        for scale in [1., 1.25, 2.] {
            let rect = pixel_rect(
                point(px(10.3), px(20.45)),
                point(px(91.72), px(40.45)),
                scale,
            );
            for v in [rect.left(), rect.top(), rect.right(), rect.bottom()] {
                let device = f32::from(v) * scale;
                assert!(
                    (device - device.round()).abs() < 1e-4,
                    "{rect:?} at {scale}x"
                );
            }
            assert!(rect.top() >= px(20.45) && rect.bottom() <= px(40.45));
        }
    }

    #[test]
    fn the_caret_stays_in_view() {
        assert_eq!(reveal_caret(px(0.), px(150.), px(300.), px(102.), px(0.)), px(50.));
        assert_eq!(reveal_caret(px(80.), px(20.), px(300.), px(102.), px(0.)), px(20.));
        assert_eq!(reveal_caret(px(40.), px(30.), px(60.), px(102.), px(0.)), px(0.));
        // Clear of an edge that fades, but not of the text's own ends.
        let reveal = |scroll, caret| reveal_caret(px(scroll), px(caret), px(300.), px(102.), px(20.));
        assert_eq!(reveal(0., 150.), px(70.));
        assert_eq!(reveal(80., 60.), px(40.));
        assert_eq!(reveal(80., 5.), px(0.));
        assert_eq!(reveal(0., 300.), px(200.));
    }

    /// Moves the pointer to `position` and presses and lets go there,
    /// `clicks` times in a row.
    fn press(cx: &mut VisualTestContext, position: Point<Pixels>, clicks: usize) {
        // A press reaches what was under the pointer when last hit tested.
        cx.simulate_mouse_move(position, None, Default::default());
        cx.run_until_parked();
        cx.simulate_event(MouseDownEvent {
            position,
            button: MouseButton::Left,
            click_count: clicks,
            ..Default::default()
        });
        cx.simulate_event(MouseUpEvent {
            position,
            button: MouseButton::Left,
            click_count: clicks,
            ..Default::default()
        });
        cx.run_until_parked();
    }

    #[skaera::test]
    fn a_field_can_start_with_part_selected(cx: &mut TestAppContext) {
        let (input, cx) =
            cx.add_window_view(|_, cx| TextInput::new("report.pdf", "", cx).with_selection(0..6));
        assert_eq!(state(&input, cx).1, 0..6);
        // Ends past the text, or inside a character, are brought back.
        let (input, cx) =
            cx.add_window_view(|_, cx| TextInput::new("é", "", cx).with_selection(1..9));
        assert_eq!(state(&input, cx).1, 0..2);
    }

    #[skaera::test]
    fn enter_and_escape_go_on_only_when_asked(cx: &mut TestAppContext) {
        actions!(text_input_tests, [Confirm, Close]);
        struct Dialog {
            input: Entity<TextInput>,
            heard: Vec<&'static str>,
        }
        impl Render for Dialog {
            fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
                div()
                    .key_context("Dialog")
                    .w(px(300.))
                    .h(px(30.))
                    .on_action(
                        cx.listener(|dialog, _: &Confirm, _, _| dialog.heard.push("confirm")),
                    )
                    .on_action(cx.listener(|dialog, _: &Close, _, _| dialog.heard.push("close")))
                    .child(self.input.clone())
            }
        }
        for pass in [false, true] {
            cx.update(|cx| {
                cx.bind_keys([
                    KeyBinding::new("enter", Confirm, Some("Dialog")),
                    KeyBinding::new("escape", Close, Some("Dialog")),
                ])
            });
            let (dialog, cx) = cx.add_window_view(move |_, cx| {
                let input = cx.new(|cx| {
                    let input = TextInput::new("", "", cx);
                    if pass {
                        input.pass_enter_and_escape()
                    } else {
                        input
                    }
                });
                cx.subscribe(&input, |dialog: &mut Dialog, _, event, _| {
                    dialog.heard.push(match event {
                        TextInputEvent::Submitted => "submitted",
                        TextInputEvent::Cancelled => "cancelled",
                        TextInputEvent::Changed => "changed",
                    })
                })
                .detach();
                Dialog {
                    input,
                    heard: Vec::new(),
                }
            });
            let input = dialog.read_with(cx, |dialog, _| dialog.input.clone());
            cx.update(|window, cx| window.focus(&input.read(cx).focus_handle(cx)));
            cx.run_until_parked();
            cx.simulate_keystrokes("enter escape");
            // The field's events arrive once the keys' actions are done.
            let mut heard = dialog.read_with(cx, |dialog, _| dialog.heard.clone());
            heard.sort();
            if pass {
                assert_eq!(heard, ["cancelled", "close", "confirm", "submitted"]);
            } else {
                assert_eq!(heard, ["cancelled", "submitted"]);
            }
        }
    }

    #[skaera::test]
    fn a_passive_field_draws_but_takes_nothing(cx: &mut TestAppContext) {
        struct Fading(Entity<TextInput>);
        impl Render for Fading {
            fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
                div()
                    .w(px(300.))
                    .h(px(30.))
                    .child(TextInput::passive(self.0.clone()))
            }
        }
        let (fading, cx) =
            cx.add_window_view(|_, cx| Fading(cx.new(|cx| TextInput::new("/var/home", "", cx))));
        cx.run_until_parked();
        let input = fading.read_with(cx, |fading, _| fading.0.clone());
        let bounds = input.read_with(cx, |input, _| {
            assert_eq!(
                input.last_layout.as_ref().unwrap().text.as_ref(),
                "/var/home"
            );
            input.last_bounds.unwrap()
        });
        press(cx, bounds.center(), 1);
        cx.simulate_keystrokes("x");
        cx.update(|window, cx| assert!(!input.read(cx).focus_handle(cx).is_focused(window)));
        assert_eq!(state(&input, cx).0, "/var/home");
    }

    #[skaera::test]
    fn a_password_is_never_copied(cx: &mut TestAppContext) {
        let (input, cx) = field("", cx);
        input.update(cx, |input, cx| {
            input.secret = true;
            input.set_text("pässwörd", cx);
        });
        cx.run_until_parked();
        input.read_with(cx, |input, _| {
            let line = input.last_layout.as_ref().unwrap();
            assert_eq!(line.text.as_ref(), "•".repeat(8));
        });
        cx.write_to_clipboard(ClipboardItem::new_string("before".into()));
        cx.simulate_keystrokes("ctrl-a ctrl-c");
        assert_eq!(
            cx.read_from_clipboard()
                .and_then(|item| item.text())
                .as_deref(),
            Some("before")
        );
        cx.simulate_keystrokes("ctrl-x");
        assert_eq!(state(&input, cx).0, "pässwörd");
    }

    #[skaera::test]
    fn a_double_click_selects_a_path_component_and_a_triple_click_all(cx: &mut TestAppContext) {
        let (input, cx) = field("/var/home/andrew", cx);
        let target = input.read_with(cx, |input, _| {
            let bounds = input.last_bounds.unwrap();
            let line = input.last_layout.as_ref().unwrap();
            // Inside the last letter of "home": the nearest caret position is
            // after the word, but the word itself is what's selected.
            let x = line.x_for_index(8) + (line.x_for_index(9) - line.x_for_index(8)) * 0.8;
            point(bounds.left() + x, bounds.center().y)
        });
        press(cx, target, 2);
        assert_eq!(state(&input, cx).1, 5..9);
        press(cx, target, 3);
        assert_eq!(state(&input, cx).1, 0..16);
    }

    #[skaera::test]
    fn a_carried_caret_goes_where_the_finger_does_and_lands_between_letters(
        cx: &mut TestAppContext,
    ) {
        let (input, cx) = field("one two three", cx);
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        let start = std::time::Instant::now();
        crate::motion::freeze_clock(Some(start));
        let carry = |to, cx: &mut VisualTestContext| {
            cx.update(|window, cx| input.update(cx, |input, cx| input.carry_caret(to, window, cx)));
            cx.run_until_parked();
        };
        let to = input.read_with(cx, |input, _| {
            let (bounds, line) = (input.last_bounds.unwrap(), input.last_layout.as_ref().unwrap());
            // Part way through the "w", nearer its start.
            let x = line.x_for_index(5) + (line.x_for_index(6) - line.x_for_index(5)) * 0.3;
            point(bounds.left() + x, bounds.center().y)
        });
        carry(Some(to), cx);
        assert_eq!(state(&input, cx).1, 5..5);
        let x = |cx: &mut VisualTestContext| {
            input.read_with(cx, |input, _| input.carried.as_ref().map(|carried| carried.x.target()))
        };
        assert_eq!(x(cx), Some(f32::from(to.x)), "not only between letters");
        // Far past the end, it stays in the field.
        carry(Some(to + point(px(5000.), px(5000.))), cx);
        assert_eq!(state(&input, cx).1, 13..13);
        let right = input.read_with(cx, |input, _| input.last_bounds.unwrap().right());
        assert!(x(cx).unwrap() < f32::from(right));
        carry(None, cx);
        crate::motion::freeze_clock(Some(start + Duration::from_secs(2)));
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        assert_eq!(x(cx), None, "it has landed");
        cx.update(|window, cx| window.run_next_frame(cx));
        cx.run_until_parked();
        let blinks = input.read_with(cx, |input, _| input.blink_timer.is_some());
        assert!(blinks, "it blinks again");
        crate::motion::freeze_clock(None);
    }

    #[skaera::test]
    fn text_goes_by_under_a_caret_carried_past_the_edge(cx: &mut TestAppContext) {
        let (input, cx) = field(&"/directory".repeat(100), cx);
        cx.update(|window, _| window.activate_window());
        cx.simulate_keystrokes("home");
        let start = std::time::Instant::now();
        let bounds = input.read_with(cx, |input, _| input.last_bounds.unwrap());
        let frame = |ms: u64, to: Option<Point<Pixels>>, cx: &mut VisualTestContext| {
            crate::motion::freeze_clock(Some(start + Duration::from_millis(ms)));
            if to.is_some() {
                cx.update(|window, cx| input.update(cx, |input, cx| input.carry_caret(to, window, cx)));
            }
            cx.update(|window, _| window.refresh());
            cx.run_until_parked();
            input.read_with(cx, |input, _| (input.scroll_x, input.selected_range().start))
        };
        frame(0, Some(bounds.center()), cx);
        let past = point(bounds.right() + px(20.), bounds.center().y);
        let mut before = frame(10, Some(past), cx);
        assert!(before.0 < px(8.), "it doesn't jump: {before:?}");
        // The finger is still, and the text goes on, by about as much each time.
        let mut steps = Vec::new();
        for ms in (20..=200).step_by(10) {
            let now = frame(ms, None, cx);
            assert!(now.1 >= before.1);
            steps.push(f32::from(now.0 - before.0));
            before = now;
        }
        let (least, most) = steps.iter().fold((f32::MAX, 0f32), |(l, m), s| (l.min(*s), m.max(*s)));
        assert!(least > 1. && most - least < 0.5, "{steps:?}");
        // Back in the field it stops.
        let back = frame(210, Some(bounds.center()), cx);
        assert_eq!(frame(300, None, cx).0, back.0);
        crate::motion::freeze_clock(None);
    }

    #[skaera::test]
    fn a_double_click_selects_emoji_side_by_side(cx: &mut TestAppContext) {
        let (input, cx) = field("hi 😋🤽🏽‍♂️🦕 there", cx);
        let word = |offset, cx: &mut VisualTestContext| {
            input.read_with(cx, |input, _| input.content[input.word_range_at(offset)].to_owned())
        };
        let last = "hi 😋🤽🏽‍♂️".len();
        for offset in [3, last] {
            assert_eq!(word(offset, cx), "😋🤽🏽‍♂️🦕");
        }
        assert_eq!(word(1, cx), "hi");
        assert_eq!(word(last + 6, cx), "there");
    }

    #[skaera::test]
    fn long_text_scrolls_to_follow_the_keyboard(cx: &mut TestAppContext) {
        let text = "/directory".repeat(100);
        let len = text.len();
        let (input, cx) = field(&text, cx);
        let scroll = |cx: &mut VisualTestContext| input.read_with(cx, |input, _| input.scroll_x);
        assert!(scroll(cx) > px(0.));
        cx.simulate_keystrokes("home");
        assert_eq!(scroll(cx), px(0.));
        cx.simulate_keystrokes("shift-end");
        assert!(scroll(cx) > px(0.));
        assert_eq!(state(&input, cx).1, 0..len);
    }

    #[skaera::test]
    fn dragging_past_the_edge_keeps_scrolling_smoothly(cx: &mut TestAppContext) {
        let (input, cx) = field(&"/directory".repeat(100), cx);
        cx.simulate_keystrokes("home");
        let start = std::time::Instant::now();
        crate::motion::freeze_clock(Some(start));
        let bounds = input.read_with(cx, |input, _| input.last_bounds.unwrap());
        let frame = |cx: &mut VisualTestContext, ms: u64| {
            crate::motion::freeze_clock(Some(start + Duration::from_millis(ms)));
            cx.update(|window, _| window.refresh());
            cx.run_until_parked();
            input.read_with(cx, |input, _| (input.scroll_x, input.selected_range()))
        };
        cx.simulate_mouse_move(bounds.center(), None, Default::default());
        cx.run_until_parked();
        cx.simulate_event(MouseDownEvent {
            position: bounds.center(),
            button: MouseButton::Left,
            click_count: 1,
            ..Default::default()
        });
        let anchor = state(&input, cx).1.start;
        // 60 px past the right edge, outside the field's own hitbox.
        let outside = point(bounds.right() + px(60.), bounds.center().y);
        cx.simulate_mouse_move(outside, MouseButton::Left, Default::default());
        let (first, _) = frame(cx, 0);
        assert_eq!(first, px(0.), "leaving the field doesn't jump");
        let mut previous = first;
        for ms in (20..=100).step_by(20) {
            let (scroll, _) = frame(cx, ms);
            assert!(scroll > previous, "it scrolls on every frame");
            previous = scroll;
        }
        let (second, selection) = frame(cx, 100);
        // 40 + 14 * 60 = 880 px a second, for a tenth of a second.
        assert!((f32::from(second - first) - 88.).abs() < 1., "{second:?}");
        assert_eq!(selection.start, anchor);
        let (third, later) = frame(cx, 120);
        assert!(third > second && later.end > selection.end);
        cx.simulate_mouse_up(outside, MouseButton::Left, Default::default());
        let (after_release, _) = frame(cx, 400);
        assert_eq!(after_release, third);
        crate::motion::freeze_clock(None);
    }

    #[skaera::test]
    fn screen_readers_hear_the_field_its_text_and_its_typing(cx: &mut TestAppContext) {
        use crate::a11y_tests::find;
        use skaera::Role;
        let (input, cx) = field("notes", cx);
        // Named by its placeholder for want of a label.
        let nodes = cx.a11y_tree();
        let node = find(&nodes, Role::TextInput, "Search");
        assert_eq!(node.value(), Some("notes"));
        assert_eq!(node.placeholder(), Some("Search"));
        assert_eq!(
            cx.a11y_focused().map(|node| node.role()),
            Some(Role::TextInput),
            "the focused field is the focused node"
        );
        assert!(node.supports_action(skaera::AccessibleAction::SetValue));
        assert!(node.supports_action(skaera::AccessibleAction::SetTextSelection));
        // Typing is heard as its new value; a label names it.
        cx.simulate_input("!");
        input.update(cx, |input, cx| input.set_label("Find files", cx));
        let nodes = cx.a11y_tree();
        assert_eq!(
            find(&nodes, Role::TextInput, "Find files").value(),
            Some("notes!")
        );
        // A password's value is the dots it shows.
        input.update(cx, |input, cx| {
            input.secret = true;
            input.set_text("hunter2", cx)
        });
        let nodes = cx.a11y_tree();
        let secret = find(&nodes, Role::PasswordInput, "Find files");
        assert_eq!(secret.value(), Some("•••••••"));
    }

    /// A screen reader's selection, by characters (graphemes), sets the
    /// field's, the caret at its focus.
    #[skaera::test]
    fn a_screen_reader_moves_the_caret_and_selects_by_characters(cx: &mut TestAppContext) {
        let (input, cx) = field("e\u{301}tude", cx);
        input.update(cx, |input, cx| input.select_characters(3, 1, cx));
        // The accented e is one character of three bytes.
        let (_, range) = state(&input, cx);
        assert_eq!(range, 3..5);
        assert!(input.read_with(cx, |input, _| input.selection_reversed));
        input.update(cx, |input, cx| input.select_characters(9, 9, cx));
        assert_eq!(state(&input, cx).1, 7..7);
    }

    /// The field's text reaches a screen reader as a text run, by
    /// character and word, with the selection pointing into it; a
    /// selection the screen reader sets in the run selects the field.
    #[skaera::test]
    fn a_screen_reader_reads_the_text_and_follows_the_selection(cx: &mut TestAppContext) {
        use skaera::accesskit::{
            Action, ActionData, ActionRequest, Role, TextPosition, TextSelection,
        };
        let (input, cx) = field("e\u{301}tude two", cx);
        input.update(cx, |input, cx| input.select_characters(1, 3, cx));
        let nodes = cx.a11y_tree_with_ids();
        let (run_id, run) = nodes
            .iter()
            .find(|(_, node)| node.role() == Role::TextRun)
            .expect("a text run");
        assert_eq!(run.value(), Some("e\u{301}tude two"));
        assert_eq!(run.character_lengths()[0], 3, "the accented e is one character");
        assert_eq!(run.character_lengths().len(), 9);
        assert_eq!(run.word_starts(), &[0, 6]);
        let (field_id, field_node) = nodes
            .iter()
            .find(|(_, node)| node.role() == Role::TextInput)
            .expect("the field");
        let selection = field_node.text_selection().expect("a selection");
        assert_eq!(selection.anchor.node, *run_id);
        assert_eq!((selection.anchor.character_index, selection.focus.character_index), (1, 3));

        cx.a11y_action(ActionRequest {
            action: Action::SetTextSelection,
            target_node: *field_id,
            target_tree: skaera::accesskit::TreeId::ROOT,
            data: Some(ActionData::SetTextSelection(TextSelection {
                anchor: TextPosition { node: *run_id, character_index: 6 },
                focus: TextPosition { node: *run_id, character_index: 9 },
            })),
        });
        let (_, range) = state(&input, cx);
        assert_eq!(range, 8..11, "two");
    }

    /// A field of two to four lines, 100 points wide, focused.
    fn lines<'a>(
        text: &str,
        cx: &'a mut TestAppContext,
    ) -> (Entity<TextInput>, &'a mut VisualTestContext) {
        struct Holder(Entity<TextInput>);
        impl Render for Holder {
            fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
                div().w(px(300.)).child(self.0.clone())
            }
        }
        let text = text.to_string();
        let (holder, cx) = cx.add_window_view(move |_, cx| {
            Holder(cx.new(|cx| TextInput::new(text, "Notes", cx).lines(2..=4)))
        });
        let input = holder.read_with(cx, |holder, _| holder.0.clone());
        cx.update(|window, cx| window.focus(&input.read(cx).focus_handle(cx)));
        cx.run_until_parked();
        (input, cx)
    }

    #[skaera::test]
    fn lines_are_gone_between_by_the_keyboard(cx: &mut TestAppContext) {
        let (input, cx) = lines("one two\nab\nthree four", cx);
        let caret = |cx: &mut VisualTestContext| state(&input, cx).1;
        assert_eq!(caret(cx), 21..21);
        // Up through a short line and past it: back in the column it left.
        cx.simulate_keystrokes("home right right right right right up");
        assert_eq!(caret(cx), 10..10, "the short line's end");
        cx.simulate_keystrokes("up");
        assert_eq!(caret(cx), 5..5);
        cx.simulate_keystrokes("up");
        assert_eq!(caret(cx), 0..0, "from the first row to the start");
        cx.simulate_keystrokes("end");
        assert_eq!(caret(cx), 7..7);
        cx.simulate_keystrokes("shift-down");
        assert_eq!(caret(cx), 7..10);
        cx.simulate_keystrokes("enter");
        assert_eq!(state(&input, cx).0, "one two\n\nthree four");
        cx.simulate_keystrokes("ctrl-end down ctrl-z");
        assert_eq!(state(&input, cx).0, "one two\nab\nthree four");
    }

    #[skaera::test]
    fn long_lines_wrap_and_it_grows_then_scrolls(cx: &mut TestAppContext) {
        let (input, cx) = lines("", cx);
        let laid = |cx: &mut VisualTestContext| {
            input.read_with(cx, |input, _| {
                let rows = input.last_rows.as_ref().expect("drawn");
                let height = input.last_bounds.expect("drawn").size.height;
                (rows.count(), (height / rows.height).round() as usize, input.scroll_y)
            })
        };
        assert_eq!(laid(cx), (1, 2, px(0.)), "empty, it's the fewest tall");
        let long = "word ".repeat(40);
        input.update(cx, |input, cx| input.set_text(long.clone(), cx));
        cx.run_until_parked();
        let (rows, tall, scrolled) = laid(cx);
        assert!(rows > 4 && tall == 4 && scrolled > px(0.), "{rows} rows, {tall} tall");
        // Every row's ends are on it, and they make up the whole text.
        input.read_with(cx, |input, _| {
            let rows = input.last_rows.as_ref().expect("drawn");
            let mut last = 0;
            for row in 0..rows.count() {
                let (start, end) = rows.ends(row);
                assert!(start >= last && end >= start);
                assert_eq!((rows.row_of(start), rows.row_of(end)), (row, row));
                assert_eq!(rows.nearest(row, px(0.)), start);
                last = end;
            }
            assert_eq!(last, long.len());
        });
        cx.simulate_keystrokes("ctrl-home");
        cx.run_until_parked();
        assert_eq!(laid(cx).2, px(0.), "the caret is kept in sight");
    }

    #[skaera::test]
    fn a_line_is_selected_by_a_triple_click_and_pasted_whole(cx: &mut TestAppContext) {
        let (input, cx) = lines("one\ntwo\nthree", cx);
        let at = input.read_with(cx, |input, _| {
            let (bounds, rows) = (input.last_bounds.unwrap(), input.last_rows.as_ref().unwrap());
            bounds.origin + rows.place(5) + point(px(1.), rows.height / 2.)
        });
        cx.simulate_event(MouseDownEvent {
            button: MouseButton::Left,
            position: at,
            click_count: 3,
            ..Default::default()
        });
        assert_eq!(state(&input, cx).1, 4..7);
        cx.write_to_clipboard(ClipboardItem::new_string("a\r\nb".into()));
        cx.simulate_keystrokes("ctrl-v");
        assert_eq!(state(&input, cx).0, "one\na\nb\nthree");
    }

    /// A finger on a touchscreen, as the events it comes as.
    struct Finger<'a, 'b>(&'a mut VisualTestContext, &'b Entity<TextInput>);

    impl Finger<'_, '_> {
        /// Where the caret is, or would be, at `offset`: the middle of it.
        fn place(&mut self, offset: usize) -> Point<Pixels> {
            self.1.read_with(self.0, |input, _| {
                let bounds = input.last_bounds.expect("drawn");
                let (at, height) = match (&input.last_rows, &input.last_layout) {
                    (Some(rows), _) => (rows.place(offset), rows.height),
                    (_, Some(line)) => (point(line.x_for_index(offset), px(0.)), bounds.size.height),
                    _ => panic!("nothing drawn"),
                };
                bounds.origin + at + point(px(0.), height / 2.)
            })
        }

        /// It lands at `at`: whether the field takes it at once.
        fn lands(&mut self, at: Point<Pixels>) -> bool {
            self.0.simulate_event(ScrollWheelEvent {
                position: at,
                touch_phase: skaera::TouchPhase::Started,
                ..Default::default()
            });
            self.hold(at, skaera::TouchHold::Touched)
        }

        fn hold(&mut self, position: Point<Pixels>, phase: skaera::TouchHold) -> bool {
            self.0.simulate_event(skaera::TouchHoldEvent { position, phase });
            self.0.update(|window, _| window.default_prevented())
        }

        fn moves(&mut self, to: Point<Pixels>) -> bool {
            self.0.simulate_event(MouseMoveEvent {
                position: to,
                pressed_button: Some(MouseButton::Left),
                ..Default::default()
            });
            self.0.update(|window, _| window.default_prevented())
        }

        fn presses(&mut self, position: Point<Pixels>, click_count: usize) {
            self.0.simulate_event(MouseDownEvent {
                position,
                button: MouseButton::Left,
                click_count,
                ..Default::default()
            });
        }

        fn lifts(&mut self, position: Point<Pixels>) {
            self.0.simulate_event(MouseUpEvent {
                position,
                button: MouseButton::Left,
                click_count: 1,
                ..Default::default()
            });
            self.0.simulate_event(skaera::MouseExitEvent {
                position: point(px(-10000.), px(-10000.)),
                ..Default::default()
            });
            self.0.run_until_parked();
        }

        fn taps(&mut self, at: Point<Pixels>, count: usize) {
            for count in 1..=count {
                self.lands(at);
                self.presses(at, count);
                self.lifts(at);
            }
        }

        /// It lands at `from`, and pulls what's there `by` as much.
        fn pulls(&mut self, from: Point<Pixels>, by: Point<Pixels>) {
            assert!(self.lands(from), "the field takes it as it lands");
            self.hold(from, skaera::TouchHold::Pulled);
            self.presses(from, 1);
            assert!(self.moves(from + by), "it comes with the finger");
        }
    }

    #[skaera::test]
    fn a_finger_pulls_either_end_from_beside_it(cx: &mut TestAppContext) {
        let (input, cx) = field("one two three", cx);
        cx.update(|_, cx| {
            let accent = crate::style::DEFAULT_ACCENT;
            cx.set_global(crate::Style::for_scheme("Inter".into(), false, accent))
        });
        let mut finger = Finger(cx, &input);
        let word = finger.place(5);
        finger.taps(word, 2);
        assert_eq!(state(&input, finger.0).1, 4..7);
        assert!(finger.0.debug_bounds("text-menu").is_some(), "its menu is up");
        // From below and beside the end: it keeps to where it took hold.
        let (end, further, start) = (finger.place(7), finger.place(10), finger.place(4));
        let beside = point(px(6.), px(8.));
        finger.pulls(end + beside, further - end);
        assert_eq!(state(&input, finger.0).1, 4..10);
        finger.0.run_until_parked();
        assert!(!input.read_with(finger.0, |input, _| input.touch.menu));
        // It stops a letter from the other end, and doesn't go past it.
        finger.moves(point(px(0.), end.y));
        assert_eq!(state(&input, finger.0).1, 4..5);
        finger.lifts(start);
        assert_eq!(state(&input, finger.0).1, 4..5);
        assert!(input.read_with(finger.0, |input, _| input.touch.menu && input.touch.by_touch));
        // The other end, taken away as it's pulled, stays where it was.
        let (start, back) = (finger.place(4), finger.place(1));
        finger.pulls(start - point(px(10.), px(0.)), back - start);
        assert_eq!(state(&input, finger.0).1, 1..5);
        let away = point(px(-10000.), px(-10000.));
        finger.moves(away);
        finger.lifts(away);
        assert_eq!(state(&input, finger.0).1, 1..5);
        // Held just outside the field, away from both ends, it's another's.
        let outside = finger.place(13) + point(px(0.), px(20.));
        finger.lands(outside);
        assert!(!finger.hold(outside, skaera::TouchHold::Held));
        finger.lifts(outside);
        assert_eq!(state(&input, finger.0).1, 1..5);
        // Far from either, it's not the field's.
        let far = finger.place(13);
        assert!(!finger.lands(far));
        // A key puts the lines and the menu away.
        finger.lifts(far);
        cx.simulate_keystrokes("shift-right");
        assert!(!input.read_with(cx, |input, _| input.touch.menu || input.touch.by_touch));
    }

    #[skaera::test]
    fn a_finger_held_selects_its_word_and_the_caret_is_pulled_too(cx: &mut TestAppContext) {
        let (input, cx) = field("one two three", cx);
        let mut finger = Finger(cx, &input);
        let (word, caret) = (finger.place(5), finger.place(9));
        assert!(!finger.lands(word));
        assert!(finger.hold(word, skaera::TouchHold::Held), "to pull on from there");
        assert_eq!(state(&input, finger.0).1, 4..7);
        // Held longer still, it has it yet, and no menu comes up under it.
        let right = MouseButton::Right;
        finger.0.simulate_event(MouseDownEvent { position: word, button: right, ..Default::default() });
        finger.0.simulate_event(MouseUpEvent { position: word, button: right, ..Default::default() });
        assert!(input.read_with(finger.0, |input, _| input.touch.on() && !input.touch.menu));
        finger.0.simulate_event(skaera::MouseExitEvent::default());
        assert!(input.read_with(finger.0, |input, _| !input.touch.on() && input.touch.menu));
        // Lifted sooner, it isn't a tap.
        finger.lands(word);
        finger.hold(word, skaera::TouchHold::Held);
        finger.presses(word, 1);
        finger.lifts(word);
        assert_eq!(state(&input, finger.0).1, 4..7);
        finger.taps(caret, 1);
        assert_eq!(state(&input, finger.0).1, 9..9);
        let to = finger.place(2);
        finger.pulls(caret, to - caret);
        finger.lifts(to);
        assert_eq!(state(&input, finger.0).1, 2..2);
        // The mouse shows none of it.
        let double = finger.place(5);
        press(cx, double, 2);
        assert_eq!(state(&input, cx).1, 4..7);
        assert!(!input.read_with(cx, |input, _| input.touch.menu || input.touch.by_touch));
    }

    #[skaera::test]
    fn the_menu_over_the_caret_selects_all_and_stays(cx: &mut TestAppContext) {
        let (input, cx) = field("one two three", cx);
        cx.update(|_, cx| {
            cx.set_animations_enabled(false);
            cx.set_global(crate::Style::for_scheme("Inter".into(), false, crate::style::DEFAULT_ACCENT));
        });
        let offers = |cx: &mut VisualTestContext| {
            cx.run_until_parked();
            input.read_with(cx, |input, _| {
                (input.touch.menu, input.touch.offer.selected, input.touch.offer.all)
            })
        };
        let mut finger = Finger(cx, &input);
        let caret = finger.place(5);
        finger.taps(caret, 1);
        assert!(!offers(finger.0).0, "a tap only places the caret");
        finger.lands(caret);
        finger.hold(caret, skaera::TouchHold::Held);
        finger.presses(caret, 1);
        finger.lifts(caret);
        assert_eq!(state(&input, finger.0).1, 5..5);
        assert_eq!(offers(finger.0), (true, false, true));
        let mut press = |id: &'static str| {
            let button = cx.debug_bounds(id).expect("in the menu").center();
            cx.simulate_click(button, skaera::Modifiers::default());
            (offers(cx), state(&input, cx))
        };
        let (menu, (text, range)) = press("text-select-all");
        assert_eq!((menu, range), ((true, true, false), 0..text.len()));
        let (menu, (text, _)) = press("text-cut");
        assert_eq!((menu.0, text.is_empty()), (false, true));
        // Nothing to select: only Paste.
        let mut finger = Finger(cx, &input);
        let start = finger.1.read_with(finger.0, |input, _| input.last_bounds.unwrap().center());
        finger.lands(start);
        finger.hold(start, skaera::TouchHold::Held);
        finger.presses(start, 1);
        finger.lifts(start);
        assert_eq!(offers(finger.0), (true, false, false));
    }

    #[skaera::test]
    fn the_letters_at_the_edge_grow_while_its_held(cx: &mut TestAppContext) {
        let (input, cx) = lines("one two three four five six seven eight nine ten", cx);
        cx.update(|_, cx| cx.set_animations_enabled(false));
        let mut finger = Finger(cx, &input);
        let word = finger.place(5);
        finger.taps(word, 2);
        let swell = |cx: &mut VisualTestContext| {
            input.update(cx, |input, _| {
                let rows = input.last_rows.take().expect("drawn");
                // As if the row were full.
                let width = rows.width(0);
                let (swell, _) = input.swell(None, Some(&rows), width, false);
                input.last_rows = Some(rows);
                swell.map(|swell| (swell, width))
            })
        };
        assert_eq!(swell(finger.0), None);
        let end = finger.place(7);
        finger.lands(end);
        assert_eq!(swell(finger.0), None, "a tap in passing moves nothing");
        finger.hold(end, skaera::TouchHold::Rested);
        let (at_end, width) = swell(finger.0).expect("grown");
        assert_eq!(at_end.row, 0);
        let edge = finger.place(7).x - input.read_with(finger.0, |input, _| input.last_bounds.unwrap().left());
        assert!(at_end.size(0, edge) > 1.25, "{}", at_end.size(0, edge));
        assert!((0.85..1.).contains(&at_end.size(0, width)), "{}", at_end.size(0, width));
        // The row's ends stay where they are, its letters in order, and no
        // other row moves.
        assert_eq!(at_end.across(0, px(0.)), px(0.));
        let full = at_end.across(0, width);
        assert!((full - width).abs() < px(0.1), "no wider than there's room: {full:?}");
        let places: Vec<_> = (0..=20).map(|n| at_end.across(0, width * (n as f32 / 20.))).collect();
        assert!(places.is_sorted());
        assert_eq!((at_end.across(1, edge), at_end.size(1, edge)), (edge, 1.));
        finger.lifts(end);
        assert_eq!(swell(finger.0), None);
    }

    #[skaera::test]
    fn an_empty_field_of_lines_stays_empty_under_keys_and_drags(cx: &mut TestAppContext) {
        // What's drawn is the placeholder, and none of its places are the text's.
        let (input, cx) = lines("", cx);
        cx.simulate_keystrokes("shift-end shift-down");
        assert_eq!(state(&input, cx), (String::new(), 0..0));
        cx.simulate_keystrokes("end down");
        cx.simulate_input("a");
        assert_eq!(state(&input, cx), ("a".to_string(), 1..1));
        cx.simulate_keystrokes("backspace");
        let bounds = input.read_with(cx, |input, _| input.last_bounds.unwrap());
        let from = bounds.origin + point(px(2.), px(4.));
        cx.simulate_mouse_move(from, None, Default::default());
        cx.run_until_parked();
        cx.simulate_mouse_down(from, MouseButton::Left, Default::default());
        cx.run_until_parked();
        let to = from + point(px(30.), px(0.));
        cx.simulate_mouse_move(to, MouseButton::Left, Default::default());
        cx.simulate_mouse_up(to, MouseButton::Left, Default::default());
        assert_eq!(state(&input, cx), (String::new(), 0..0));
    }

    #[skaera::test]
    fn a_key_pressed_ends_a_drag_by_words(cx: &mut TestAppContext) {
        let (input, cx) = field("hello world", cx);
        let at = input.read_with(cx, |input, _| {
            let bounds = input.last_bounds.unwrap();
            let line = input.last_layout.as_ref().unwrap();
            point(bounds.left() + line.x_for_index(8), bounds.center().y)
        });
        cx.simulate_mouse_move(at, None, Default::default());
        cx.run_until_parked();
        cx.simulate_event(MouseDownEvent {
            position: at,
            button: MouseButton::Left,
            click_count: 2,
            ..Default::default()
        });
        cx.run_until_parked();
        assert_eq!(state(&input, cx).1, 6..11);
        // The word it held is gone: the drag doesn't go on with where it was.
        cx.simulate_keystrokes("backspace");
        assert!(input.read_with(cx, |input, _| input.dragging.is_none()));
        cx.simulate_mouse_move(at + point(px(1.), px(0.)), MouseButton::Left, Default::default());
        cx.simulate_mouse_up(at, MouseButton::Left, Default::default());
        assert_eq!(state(&input, cx), ("hello ".to_string(), 6..6));
        // Nor does one the app changes the text under.
        input.update(cx, |input, cx| {
            input.set_text("hello world", cx);
            input.start_drag(DragUnit::Word(6..11), at);
            input.set_text("hi", cx);
            assert!(input.dragging.is_none());
            // Nor can a place past the text be gone to.
            input.select_to(40, cx);
            input.share_selection(cx);
            assert_eq!(input.selected_range(), 2..2);
            input.move_to(40, cx);
            assert_eq!(input.selected_range(), 2..2);
        });
    }

    #[skaera::test]
    fn a_drag_is_over_once_the_pointer_moves_with_no_button(cx: &mut TestAppContext) {
        let (input, cx) = field("hello world", cx);
        let bounds = input.read_with(cx, |input, _| input.last_bounds.unwrap());
        let from = point(bounds.left() + px(2.), bounds.center().y);
        cx.simulate_mouse_move(from, None, Default::default());
        cx.run_until_parked();
        cx.simulate_mouse_down(from, MouseButton::Left, Default::default());
        cx.run_until_parked();
        assert!(input.read_with(cx, |input, _| input.dragging.is_some()));
        // Its release was never heard.
        cx.simulate_mouse_move(from + point(px(40.), px(0.)), None, Default::default());
        cx.run_until_parked();
        assert!(input.read_with(cx, |input, _| input.dragging.is_none()));
        assert_eq!(state(&input, cx).1, 0..0, "and it selected nothing on the way");
    }

    #[skaera::test]
    fn one_line_takes_no_line_breaks_from_the_app(cx: &mut TestAppContext) {
        let (input, cx) = field("a\nb", cx);
        assert_eq!(state(&input, cx), ("a b".to_string(), 3..3));
        input.update(cx, |input, cx| input.set_text("c\r\nd\re", cx));
        assert_eq!(state(&input, cx), ("c d e".to_string(), 5..5));
        // A field of several keeps them.
        let (input, cx) = lines("a\nb", cx);
        assert_eq!(state(&input, cx), ("a\nb".to_string(), 3..3));
        input.update(cx, |input, cx| input.set_text("c\nd", cx));
        assert_eq!(state(&input, cx).0, "c\nd");
    }
}
