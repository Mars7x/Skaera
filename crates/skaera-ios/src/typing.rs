//! Typing. A view nobody sees, over the window's own, is what iOS types into
//! (`UITextInput`): it asks the field with the focus, and tells iOS when the
//! field changes by itself. The keyboard shows while a field has the focus.
//!
//! iOS counts text in UTF-16, as a field's handler does.
//!
//! UIKit is only told of changes between frames, never while the app is busy,
//! as it asks about the text before it returns.

use crate::uikit::{UIResponder, UITextInput, UITextPosition, UITextRange, UIView};
use crate::window::{WindowInner, from_ios, larger};
use objc2::rc::{Retained, Weak as WeakObject};
use objc2::runtime::{AnyObject, NSObject};
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, class, define_class, msg_send,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{NSArray, NSComparisonResult, NSRange, NSString};
use skaera_core::platform::PlatformInputHandler;
use skaera_core::{
    Bounds, KeyDownEvent, KeyUpEvent, Keystroke, Pixels, PlatformInput, Point, TextKind, point, px,
};
use std::cell::{Cell, OnceCell, RefCell};
use std::ops::Range;
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

/// How far outside a field a tap still is on it: its frame is drawn round it.
const ROUND_FIELD: f32 = 16.;

/// How long after the app selects something iOS may not undo that ([`TypingView::undoes`]).
const SETTLES: Duration = Duration::from_millis(400);

/// `NSNotFound`.
const NOT_FOUND: usize = isize::MAX as usize;

define_class!(
    // SAFETY: there's nothing to do for a subclass, and no `Drop`.
    #[unsafe(super(UITextPosition, NSObject))]
    #[name = "SkaeraTextPosition"]
    #[ivars = usize]
    struct Position;

    impl Position {
        #[unsafe(method(isEqual:))]
        fn is_equal(&self, other: Option<&AnyObject>) -> bool {
            other
                .and_then(|other| other.downcast_ref::<Position>())
                .is_some_and(|other| other.ivars() == self.ivars())
        }

        #[unsafe(method(hash))]
        fn hash_of(&self) -> usize {
            *self.ivars()
        }
    }
);

impl Position {
    fn new(at: usize) -> Retained<Self> {
        let this = Self::alloc().set_ivars(at);
        // SAFETY: the method's own types.
        unsafe { msg_send![super(this), init] }
    }
}

define_class!(
    // SAFETY: what has to be overridden is, and there's no `Drop`.
    #[unsafe(super(UITextRange, NSObject))]
    #[name = "SkaeraTextRange"]
    #[ivars = Range<usize>]
    struct TextRange;

    impl TextRange {
        #[unsafe(method_id(start))]
        fn start(&self) -> Retained<Position> {
            Position::new(self.ivars().start)
        }

        #[unsafe(method_id(end))]
        fn end(&self) -> Retained<Position> {
            Position::new(self.ivars().end)
        }

        #[unsafe(method(isEmpty))]
        fn is_empty(&self) -> bool {
            self.ivars().is_empty()
        }

        #[unsafe(method(isEqual:))]
        fn is_equal(&self, other: Option<&AnyObject>) -> bool {
            other
                .and_then(|other| other.downcast_ref::<TextRange>())
                .is_some_and(|other| other.ivars() == self.ivars())
        }

        #[unsafe(method(hash))]
        fn hash_of(&self) -> usize {
            self.ivars().start ^ self.ivars().end.rotate_left(16)
        }
    }
);

impl TextRange {
    fn new(range: Range<usize>) -> Retained<Self> {
        let this = Self::alloc().set_ivars(range);
        // SAFETY: the method's own types.
        unsafe { msg_send![super(this), init] }
    }
}

/// Where one of our positions is.
fn at(position: Option<&AnyObject>) -> usize {
    position
        .and_then(|position| position.downcast_ref::<Position>())
        .map_or(0, |position| *position.ivars())
}

/// What one of our ranges covers.
fn of(range: Option<&AnyObject>) -> Option<Range<usize>> {
    range?.downcast_ref::<TextRange>().map(|range| range.ivars().clone())
}

/// Where the character beside `at` ends, going on or back: an emoji is many
/// UTF-16 units long, and one character.
fn step(text: &NSString, at: usize, on: bool) -> usize {
    // A place iOS kept from before the field was emptied is past its end.
    let (length, at) = (text.length(), at.min(text.length()));
    if on && at == length || !on && at == 0 {
        return at;
    }
    let unit = if on { at } else { at - 1 };
    // SAFETY: the method's own types, and `unit` is within the text.
    let whole: NSRange = unsafe { msg_send![text, rangeOfComposedCharacterSequenceAtIndex: unit] };
    if on { whole.location + whole.length } else { whole.location }
}

/// What iOS takes to be in the field.
#[derive(Debug, PartialEq)]
struct Known {
    text: String,
    selected: Range<usize>,
    kind: TextKind,
}

impl Known {
    fn read(handler: &mut PlatformInputHandler) -> Self {
        Known {
            text: handler.text_for_range(0..usize::MAX, &mut None).unwrap_or_default(),
            selected: handler.selected_text_range().map_or(0..0, |selection| selection.range),
            kind: handler.text_kind(),
        }
    }

    /// As it is with `new` typed over `range`, and the caret after it.
    fn typed(&mut self, range: Range<usize>, new: &str) {
        self.selected = crate::edit::replace(&mut self.text, range, new);
    }
}

pub struct TypingState {
    window: RefCell<Weak<WindowInner>>,
    /// What iOS takes to be in the field with the focus; nothing with none.
    known: RefCell<Option<Known>>,
    /// Where that field is.
    field: Cell<Option<Bounds<Pixels>>>,
    /// Where a finger tapped since the last frame.
    tapped: Cell<Option<Point<Pixels>>>,
    /// Whether the keyboard stays with nothing to type in ([`TypingView::hold`]), and did at
    /// the last frame.
    held: Cell<bool>,
    was_held: Cell<bool>,
    /// While a finger held on the space bar carries the caret: how far that is
    /// from where iOS has the finger.
    carrying: Cell<Option<Point<Pixels>>>,
    /// When the app last selected something by itself, as a double tap does.
    chose: Cell<Option<Instant>>,
    /// Who iOS has hear of changes.
    delegate: RefCell<Option<WeakObject<AnyObject>>>,
    tokenizer: OnceCell<Retained<AnyObject>>,
}

define_class!(
    // SAFETY: what `UITextInput` requires is here, and there's no `Drop`.
    #[unsafe(super(UIView, UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SkaeraTyping"]
    #[ivars = TypingState]
    pub struct TypingView;

    // What it requires is all in the class itself, below.
    unsafe impl UITextInput for TypingView {}

    impl TypingView {
        #[unsafe(method(canBecomeFirstResponder))]
        fn can_become_first_responder(&self) -> bool {
            true
        }

        /// Touches are the window's.
        #[unsafe(method(pointInside:withEvent:))]
        fn point_inside(&self, _point: CGPoint, _event: Option<&AnyObject>) -> bool {
            false
        }

        // UITextInputTraits.

        #[unsafe(method(isSecureTextEntry))]
        fn is_secure(&self) -> bool {
            self.kind() == TextKind::Secret
        }

        /// Said for every field: they're all this one view to iOS, which took
        /// it for a password's for good once it had been, and offered those
        /// over the keyboard in place of words.
        #[unsafe(method_id(textContentType))]
        fn content_type(&self) -> Option<Retained<NSString>> {
            let secret = self.kind() == TextKind::Secret;
            Some(NSString::from_str(if secret { "password" } else { "" }))
        }

        /// None, or each sentence's first letter.
        #[unsafe(method(autocapitalizationType))]
        fn capitals(&self) -> isize {
            if self.kind() == TextKind::Plain { 2 } else { 0 }
        }

        /// As iOS sees fit, or not at all.
        #[unsafe(method(autocorrectionType))]
        fn corrects(&self) -> isize {
            if self.kind() == TextKind::Secret { 1 } else { 0 }
        }

        /// Said as "return", or as "search".
        #[unsafe(method(returnKeyType))]
        fn return_key(&self) -> isize {
            if self.kind() == TextKind::Search { 6 } else { 0 }
        }

        // UIKeyInput.

        #[unsafe(method(hasText))]
        fn has_text(&self) -> bool {
            self.text().length() > 0
        }

        #[unsafe(method(insertText:))]
        fn insert_text(&self, text: &NSString) {
            let text = text.to_string();
            match text.as_str() {
                "\n" => self.press("enter"),
                "\t" => self.press("tab"),
                _ => {
                    let range = self.typed_over();
                    self.expect(range, &text);
                    self.edit(|handler| handler.replace_text_in_range(None, &text));
                }
            }
        }

        #[unsafe(method(deleteBackward))]
        fn delete_backward(&self) {
            let mut range = self.selected();
            if range.is_empty() {
                range.start = step(&self.text(), range.start, false);
            }
            self.expect(range, "");
            self.press("backspace");
        }

        // UITextInput: what's there.

        #[unsafe(method_id(textInRange:))]
        fn text_in(&self, range: Option<&AnyObject>) -> Option<Retained<NSString>> {
            of(range)
                .and_then(|range| self.ask(|handler| handler.text_for_range(range, &mut None)))
                .flatten()
                .map(|text| NSString::from_str(&text))
        }

        #[unsafe(method(replaceRange:withText:))]
        fn replace(&self, range: Option<&AnyObject>, text: &NSString) {
            let Some(range) = of(range) else {
                return;
            };
            let text = text.to_string();
            // What's there already: typed again, it would no longer be selected.
            let there = self.ask(|handler| handler.text_for_range(range.clone(), &mut None));
            if there.flatten().as_ref() == Some(&text) && self.undoes(range.end) {
                return;
            }
            self.expect(range.clone(), &text);
            self.edit(|handler| handler.replace_text_in_range(Some(range), &text));
        }

        #[unsafe(method_id(selectedTextRange))]
        fn selected_range(&self) -> Option<Retained<TextRange>> {
            let selection = self.ask(|handler| handler.selected_text_range()).flatten();
            selection.map(|selection| TextRange::new(selection.range))
        }

        #[unsafe(method(setSelectedTextRange:))]
        fn select(&self, range: Option<&AnyObject>) {
            let Some(range) = of(range) else {
                return;
            };
            // The finger that carries the caret says where it is.
            if self.ivars().carrying.get().is_some() {
                return;
            }
            if range.is_empty() && self.undoes(range.start) {
                return;
            }
            if let Some(known) = self.ivars().known.borrow_mut().as_mut() {
                known.selected = range.clone();
            }
            self.ask(|handler| handler.select_range(range));
        }

        #[unsafe(method_id(markedTextRange))]
        fn marked_range(&self) -> Option<Retained<TextRange>> {
            let marked = self.ask(|handler| handler.marked_text_range()).flatten();
            marked.map(TextRange::new)
        }

        /// It's drawn as Skaera draws it.
        #[unsafe(method_id(markedTextStyle))]
        fn marked_style(&self) -> Option<Retained<AnyObject>> {
            None
        }

        #[unsafe(method(setMarkedTextStyle:))]
        fn set_marked_style(&self, _style: Option<&AnyObject>) {}

        #[unsafe(method(setMarkedText:selectedRange:))]
        fn mark(&self, text: Option<&NSString>, selected: NSRange) {
            let text = text.map(|text| text.to_string()).unwrap_or_default();
            let range = self.typed_over();
            let start = range.start;
            self.expect(range, &text);
            let selected = (selected.location != NOT_FOUND)
                .then(|| selected.location..selected.location + selected.length);
            if let (Some(selected), Some(known)) =
                (&selected, self.ivars().known.borrow_mut().as_mut())
            {
                known.selected = start + selected.start..start + selected.end;
            }
            self.edit(|handler| handler.replace_and_mark_text_in_range(None, &text, selected));
        }

        #[unsafe(method(unmarkText))]
        fn unmark(&self) {
            self.ask(|handler| handler.unmark_text());
        }

        // UITextInput: going about in it.

        #[unsafe(method_id(beginningOfDocument))]
        fn beginning(&self) -> Retained<Position> {
            Position::new(0)
        }

        #[unsafe(method_id(endOfDocument))]
        fn end(&self) -> Retained<Position> {
            Position::new(self.text().length())
        }

        #[unsafe(method_id(textRangeFromPosition:toPosition:))]
        fn range_between(
            &self,
            from: Option<&AnyObject>,
            to: Option<&AnyObject>,
        ) -> Retained<TextRange> {
            let (from, to) = (at(from), at(to));
            TextRange::new(from.min(to)..from.max(to))
        }

        #[unsafe(method_id(positionFromPosition:offset:))]
        fn position_by(&self, from: Option<&AnyObject>, by: isize) -> Option<Retained<Position>> {
            at(from)
                .checked_add_signed(by)
                .filter(|to| *to <= self.text().length())
                .map(Position::new)
        }

        /// Right is 2, left 3, up 4 and down 5.
        #[unsafe(method_id(positionFromPosition:inDirection:offset:))]
        fn position_towards(
            &self,
            from: Option<&AnyObject>,
            direction: isize,
            by: isize,
        ) -> Option<Retained<Position>> {
            let text = self.text();
            let mut to = at(from);
            for _ in 0..by.unsigned_abs() {
                to = match direction {
                    4 | 5 => self.row_from(to, direction == 5, text.length()),
                    _ => step(&text, to, (direction == 2) == (by > 0)),
                };
            }
            Some(Position::new(to))
        }

        #[unsafe(method(comparePosition:toPosition:))]
        fn compare(&self, one: Option<&AnyObject>, other: Option<&AnyObject>) -> NSComparisonResult {
            at(one).cmp(&at(other)).into()
        }

        #[unsafe(method(offsetFromPosition:toPosition:))]
        fn offset(&self, from: Option<&AnyObject>, to: Option<&AnyObject>) -> isize {
            at(to) as isize - at(from) as isize
        }

        #[unsafe(method_id(positionWithinRange:farthestInDirection:))]
        fn farthest(&self, range: Option<&AnyObject>, direction: isize) -> Option<Retained<Position>> {
            let first = matches!(direction, 3 | 4);
            of(range).map(|range| Position::new(if first { range.start } else { range.end }))
        }

        #[unsafe(method_id(characterRangeByExtendingPosition:inDirection:))]
        fn extend(&self, from: Option<&AnyObject>, direction: isize) -> Retained<TextRange> {
            let from = at(from);
            TextRange::new(match direction {
                3 | 4 => 0..from,
                _ => from..self.text().length().max(from),
            })
        }

        /// The text's own direction, always.
        #[unsafe(method(baseWritingDirectionForPosition:inDirection:))]
        fn writing_direction(&self, _position: Option<&AnyObject>, _direction: isize) -> isize {
            -1
        }

        #[unsafe(method(setBaseWritingDirection:forRange:))]
        fn set_writing_direction(&self, _direction: isize, _range: Option<&AnyObject>) {}

        #[unsafe(method_id(tokenizer))]
        fn tokenizer(&self) -> Retained<AnyObject> {
            let made = self.ivars().tokenizer.get_or_init(|| {
                // SAFETY: the methods' own types. It doesn't keep the view.
                unsafe {
                    let new = msg_send![class!(UITextInputStringTokenizer), alloc];
                    let new: objc2::rc::Allocated<AnyObject> = new;
                    msg_send![new, initWithTextInput: self]
                }
            });
            made.clone()
        }

        #[unsafe(method_id(inputDelegate))]
        fn input_delegate(&self) -> Option<Retained<AnyObject>> {
            self.delegate()
        }

        #[unsafe(method(setInputDelegate:))]
        fn set_delegate(&self, delegate: Option<&AnyObject>) {
            let delegate = delegate.map(WeakObject::from);
            *self.ivars().delegate.borrow_mut() = delegate;
        }

        // UITextInput: where it is.

        #[unsafe(method(firstRectForRange:))]
        fn first_rect(&self, range: Option<&AnyObject>) -> CGRect {
            self.rect(of(range).unwrap_or_default())
        }

        #[unsafe(method(caretRectForPosition:))]
        fn caret_rect(&self, position: Option<&AnyObject>) -> CGRect {
            let at = at(position);
            let mut rect = self.rect(at..at);
            rect.size.width = 2.;
            rect
        }

        /// Skaera draws what's selected.
        #[unsafe(method_id(selectionRectsForRange:))]
        fn selection_rects(&self, _range: Option<&AnyObject>) -> Retained<NSArray<AnyObject>> {
            NSArray::new()
        }

        /// A finger held on the space bar picks the caret up.
        #[unsafe(method(beginFloatingCursorAtPoint:))]
        fn pick_up(&self, finger: CGPoint) {
            let caret = self.ask(|handler| {
                let at = handler.selected_text_range()?.range.end;
                handler.bounds_for_range(at..at)
            });
            if let Some(caret) = caret.flatten() {
                self.ivars().carrying.set(Some(caret.center() - from_ios(finger)));
                self.carry(finger);
            }
        }

        #[unsafe(method(updateFloatingCursorAtPoint:))]
        fn carry_to(&self, finger: CGPoint) {
            self.carry(finger);
        }

        #[unsafe(method(endFloatingCursor))]
        fn put_down(&self) {
            self.ivars().carrying.set(None);
            self.ask(|handler| handler.carry_caret(None));
        }

        #[unsafe(method_id(closestPositionToPoint:))]
        fn closest(&self, to: CGPoint) -> Retained<Position> {
            Position::new(self.nearest(to))
        }

        #[unsafe(method_id(closestPositionToPoint:withinRange:))]
        fn closest_within(&self, to: CGPoint, range: Option<&AnyObject>) -> Retained<Position> {
            let nearest = self.nearest(to);
            Position::new(match of(range) {
                Some(range) => nearest.clamp(range.start, range.end),
                None => nearest,
            })
        }

        #[unsafe(method_id(characterRangeAtPoint:))]
        fn character_at(&self, point: CGPoint) -> Option<Retained<TextRange>> {
            let start = self.nearest(point);
            let end = step(&self.text(), start, true);
            (end > start).then(|| TextRange::new(start..end))
        }
    }
);

impl TypingView {
    /// Over all of `view`, for what iOS shows beside the text to find it.
    pub fn over(view: &UIView, main_thread: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(main_thread).set_ivars(TypingState {
            window: RefCell::default(),
            known: RefCell::default(),
            field: Cell::default(),
            tapped: Cell::default(),
            held: Cell::default(),
            was_held: Cell::default(),
            carrying: Cell::default(),
            chose: Cell::default(),
            delegate: RefCell::default(),
            tokenizer: OnceCell::new(),
        });
        // SAFETY: the methods' own types.
        unsafe {
            let bounds: CGRect = msg_send![view, bounds];
            let this: Retained<Self> = msg_send![super(this), initWithFrame: bounds];
            // As wide and as high as what it's in, whatever size that becomes.
            let _: () = msg_send![&*this, setAutoresizingMask: 2usize | 16usize];
            let _: () = msg_send![view, addSubview: &*this];
            this
        }
    }

    pub fn set_window(&self, window: &Rc<WindowInner>) {
        *self.ivars().window.borrow_mut() = Rc::downgrade(window);
    }

    fn window(&self) -> Option<Rc<WindowInner>> {
        self.ivars().window.borrow().upgrade()
    }

    /// Asks the field with the focus.
    fn ask<R>(&self, ask: impl FnOnce(&mut PlatformInputHandler) -> R) -> Option<R> {
        let window = self.window()?;
        window.at_once(|| window.with_typing(ask))
    }

    fn edit(&self, edit: impl FnOnce(&mut PlatformInputHandler)) {
        if let Some(window) = self.window()
            && window.with_typing(edit).is_some()
        {
            window.edited();
        }
    }

    fn delegate(&self) -> Option<Retained<AnyObject>> {
        self.ivars().delegate.borrow().as_ref()?.load()
    }

    fn text(&self) -> Retained<NSString> {
        let text = self.ask(|handler| handler.text_for_range(0..usize::MAX, &mut None));
        NSString::from_str(&text.flatten().unwrap_or_default())
    }

    fn selected(&self) -> Range<usize> {
        let selected = self.ask(|handler| handler.selected_text_range()).flatten();
        selected.map_or(0..0, |selection| selection.range)
    }

    /// Whether a caret at `at` would undo what the app has just selected. Told of a
    /// selection, the keyboard now and then puts the caret back at its end a moment
    /// later, where it takes the tap to have put it: a double tap selected everything
    /// for two frames. This can go if the keyboard stops doing so.
    fn undoes(&self, at: usize) -> bool {
        let selected = self.selected();
        if selected.is_empty() || at != selected.start && at != selected.end {
            return false;
        }
        let told = self.ivars().known.borrow().as_ref().is_some_and(|known| known.selected == selected);
        let just = self.ivars().chose.get().is_some_and(|chose| chose.elapsed() < SETTLES);
        !told || just
    }

    fn kind(&self) -> TextKind {
        self.ivars().known.borrow().as_ref().map_or(TextKind::Plain, |known| known.kind)
    }

    /// What typing goes in place of: what's being composed, or selected.
    fn typed_over(&self) -> Range<usize> {
        let marked = self.ask(|handler| handler.marked_text_range()).flatten();
        marked.unwrap_or_else(|| self.selected())
    }

    /// iOS types `new` over `range`, and takes that to be what happens. Where
    /// the app makes something else of it, the next frame says so.
    fn expect(&self, range: Range<usize>, new: &str) {
        if let Some(known) = self.ivars().known.borrow_mut().as_mut() {
            known.typed(range, new);
        }
    }

    /// Presses a key, for the app to do with what it does with a keyboard's.
    fn press(&self, key: &str) {
        let (Some(window), Ok(keystroke)) = (self.window(), Keystroke::parse(key)) else {
            return;
        };
        window.at_once(|| {
            window.input(PlatformInput::KeyDown(KeyDownEvent {
                keystroke: keystroke.clone(),
                is_held: false,
                keycode: None,
            }));
            window.input(PlatformInput::KeyUp(KeyUpEvent {
                keystroke,
                keycode: None,
            }));
        });
        window.edited();
    }

    fn rect(&self, range: Range<usize>) -> CGRect {
        let found = self.window().and_then(|window| {
            let bounds = window.with_typing(|handler| handler.bounds_for_range(range))??;
            Some((bounds, window.origin()))
        });
        let (bounds, by) = found.unwrap_or_default();
        let ios = |length: Pixels| f64::from(f32::from(length)) * larger();
        CGRect::new(
            CGPoint::new(ios(bounds.origin.x + by.x), ios(bounds.origin.y + by.y)),
            CGSize::new(ios(bounds.size.width), ios(bounds.size.height)),
        )
    }

    fn carry(&self, finger: CGPoint) {
        if let Some(by) = self.ivars().carrying.get() {
            self.ask(|handler| handler.carry_caret(Some(from_ios(finger) + by)));
        }
    }

    /// The place between letters that's nearest `to`. iOS asks with a finger that
    /// carries the caret, which wanders above and below the field: there it's
    /// the nearest along the closest row, not the text's end.
    fn nearest(&self, to: CGPoint) -> usize {
        let origin = self.window().map(|window| window.origin()).unwrap_or_default();
        let to = from_ios(to) - origin;
        let text = self.text();
        self.ask(|handler| {
            let at = match handler.element_bounds() {
                Some(field) => point(
                    to.x.min(field.right() - px(1.)).max(field.left()),
                    to.y.min(field.bottom() - px(1.)).max(field.top()),
                ),
                None => to,
            };
            // Nothing is there past the end of the text.
            let Some(under) = handler.character_index_for_point(at) else {
                return text.length();
            };
            // It's on a letter: before that, or after it.
            let after = step(&text, under, true);
            let mut caret = |at| handler.bounds_for_range(at..at);
            match (caret(under), caret(after)) {
                (Some(left), Some(right))
                    if left.top() == right.top()
                        && (right.left() - at.x).abs() < (left.left() - at.x).abs() =>
                {
                    after
                }
                _ => under,
            }
        })
        .unwrap_or(0)
    }

    /// The place a row down or up from `from`, or the text's end or start.
    fn row_from(&self, from: usize, down: bool, end: usize) -> usize {
        self.ask(|handler| {
            let caret = handler.bounds_for_range(from..from)?;
            let height = caret.size.height;
            let row = caret.center() + point(px(0.), if down { height } else { -height });
            let field = handler.element_bounds()?;
            (row.y > field.top() && row.y < field.bottom())
                .then(|| handler.character_index_for_point(row))?
        })
        .flatten()
        .unwrap_or(if down { end } else { 0 })
    }

    fn is_typing(&self) -> bool {
        // SAFETY: the method's own types.
        unsafe { msg_send![self, isFirstResponder] }
    }

    fn show_keyboard(&self, show: bool) {
        if self.is_typing() == show {
            return;
        }
        // SAFETY: the methods' own types.
        let _: bool = unsafe {
            match show {
                true => msg_send![self, becomeFirstResponder],
                false => msg_send![self, resignFirstResponder],
            }
        };
    }

    /// Whether a field that has the focus now, where none had, brings the keyboard up.
    pub fn brings_keyboard(&self) -> bool {
        self.ivars().known.borrow().is_none() && !self.is_typing()
    }

    /// A finger tapped: on a field brings the keyboard back, and beside it leaves the
    /// field, which puts the keyboard away. Seen to after the next frame, which has the focus
    /// where the tap put it. Told before the app is, whose menu goes with the tap.
    pub fn tapped(&self, at: Point<Pixels>) {
        let menu = self.ask(|handler| handler.menu_bounds()).flatten();
        // One on Cut or Copy is on the field's own menu: all stays as it is.
        if !menu.is_some_and(|menu| menu.contains(&at)) {
            self.ivars().tapped.set(Some(at));
        }
    }

    /// Whether the keyboard stays as it is with nothing to type in, as a menu's open.
    pub fn hold(&self, held: bool) {
        self.ivars().held.set(held);
    }

    /// Follows the focus, and what the app did to the field, after a frame.
    pub fn follow(&self) {
        let state = self.ivars();
        // A menu is open, or was at the last frame: the tap was on it.
        let held = state.held.get();
        if state.was_held.replace(held) || held {
            state.tapped.set(None);
        }
        // The keyboard stays, for the field that has the focus back once it's closed.
        if held && self.ask(|_| ()).is_none() {
            return;
        }
        // Told where the caret is part way, the keyboard would take it for
        // moved by the app. It's told once it's down.
        if state.carrying.get().is_some() {
            return;
        }
        let read = self.ask(|handler| (Known::read(handler), handler.element_bounds()));
        let (now, field) = read.map_or((None, None), |(known, field)| (Some(known), field));
        let tapped = state.tapped.take();
        let field_before = state.field.replace(field);
        // UIKit asks about the text as it's told, so nothing is held by then.
        let before = state.known.take();
        let Some(now) = now else {
            return self.show_keyboard(false);
        };
        let Some(before) = before else {
            state.known.replace(Some(now));
            return self.show_keyboard(true);
        };
        let text_changed = before.text != now.text;
        let selection_changed = before.selected != now.selected;
        let kind_changed = before.kind != now.kind;
        if selection_changed && !now.selected.is_empty() {
            state.chose.set(Some(Instant::now()));
        }
        state.known.replace(Some(now));
        if kind_changed {
            // SAFETY: the method's own types.
            let _: () = unsafe { msg_send![self, reloadInputViews] };
        }
        if let Some(delegate) = self.delegate() {
            // SAFETY: the methods of a `UITextInputDelegate`.
            unsafe {
                if text_changed {
                    let _: () = msg_send![&*delegate, textWillChange: self];
                    let _: () = msg_send![&*delegate, textDidChange: self];
                }
                if selection_changed {
                    let _: () = msg_send![&*delegate, selectionWillChange: self];
                    let _: () = msg_send![&*delegate, selectionDidChange: self];
                }
            }
        }
        if let Some(tapped) = tapped {
            let on_it = field.is_none_or(|mut field| {
                field.origin = field.origin - point(px(ROUND_FIELD), px(ROUND_FIELD));
                field.size.width += px(2. * ROUND_FIELD);
                field.size.height += px(2. * ROUND_FIELD);
                field.contains(&tapped)
            });
            // Another field that took the focus is typed in, wherever it is.
            if on_it || field != field_before {
                self.show_keyboard(true);
            } else {
                // The field is left too, for the app to know. The keyboard goes with it.
                self.ask(|handler| handler.leave());
            }
        }
    }
}
