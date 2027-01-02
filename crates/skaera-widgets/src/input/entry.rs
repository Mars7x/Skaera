//! Text entries: the app's [`TextInput`] in a filled frame, its label above it.
//!
//! - [`Entry`]: a label over the field, an optional icon before the text
//!   and things after it (a Browse button), an error drawn as a red ring
//!   with its message under the field, and a disabled state.
//! - [`PasswordEntry`]: an [`Entry`] for a [`TextInput::secret`] field,
//!   with an eye to show and hide the password and a warning while Caps
//!   Lock is on and the field has the keyboard.
//!
//! The field is the app's own entity, so the app keeps what's typed and
//! hears its [`crate::TextInputEvent`]s as before. The entry names it for
//! screen readers by its label, its error as its description (and the
//! field said to be invalid), and makes it a Tab stop unless it's
//! disabled. A press anywhere on the frame puts the caret in the field.
//!
//! Its element id and debug selector are its `id`; the frame's are
//! `{id}-field`.

use crate::button::{Button, ButtonSize};
use crate::focus::Ring;
use crate::icons::icon;
use crate::press::field_fill;
use crate::style::{Style, size, text};
use crate::text_input::TextInput;
use skaera::prelude::*;
use skaera::{
    AnyElement, App, Div, Entity, Focusable, FontWeight, Hsla, MouseButton, SharedString, Stateful,
    Window, div, px,
};

/// The room between the label, the field and the line under it.
pub const LABEL_GAP: f32 = 6.;

/// What a password entry says while Caps Lock is on.
pub const CAPS_LOCK: &str = "Caps Lock is on";

/// The room at either end of a text field.
pub const FIELD_PADDING: f32 = 14.;

/// A field's height: 36 points to the pointer, 40 to touch (a little less than
/// the buttons).
pub fn field_height(touch: bool) -> f32 {
    if touch {
        size::control_height(true) - 8.
    } else {
        36.
    }
}

/// The filled frame round a field, which [`Entry`], [`PasswordEntry`],
/// [`crate::SearchEntry`] and [`crate::EntryRow`] share.
pub(crate) struct Field {
    pub id: SharedString,
    pub input: Entity<TextInput>,
    pub prefix: Option<AnyElement>,
    pub suffix: Vec<AnyElement>,
    pub error: bool,
    pub disabled: bool,
    /// Drawn at full strength but taking nothing: a field fading out.
    pub passive: bool,
    pub touch: bool,
    pub ring: Option<Ring>,
}

impl Field {
    pub fn new(id: SharedString, input: Entity<TextInput>) -> Self {
        Field {
            id,
            input,
            prefix: None,
            suffix: Vec::new(),
            error: false,
            disabled: false,
            passive: false,
            touch: false,
            ring: None,
        }
    }

    /// The frame, called `{id}-field`.
    pub fn build(self, style: &Style, cx: &App) -> Stateful<Div> {
        let Field {
            id,
            input,
            prefix,
            suffix,
            error,
            disabled,
            passive,
            touch,
            ring,
        } = self;
        let focus = input.read(cx).focus_handle(cx);
        // One of several lines is as tall as they are.
        let lines = input.read(cx).has_lines();
        // Taking no input either way; only a disabled one fades.
        let inert = disabled || passive;
        let field_id = SharedString::from(format!("{id}-field"));
        let selector = field_id.clone();
        let text: AnyElement = if inert {
            TextInput::passive(input).into_any_element()
        } else {
            input.into_any_element()
        };
        let held = focus.clone();
        let corner = crate::style::radius::FIELD;
        div()
            .id(field_id.clone())
            .debug_selector(move || selector.to_string())
            .relative()
            .w_full()
            .px(px(FIELD_PADDING))
            .flex()
            .map(|field| match lines {
                true => field.py(px(8.)).items_start(),
                false => field.h(px(field_height(touch))).items_center(),
            })
            .gap(px(8.))
            .rounded(px(corner))
            .text_size(text::BODY.px())
            // Preserve the entire field as a target while drawing a standard
            // single-line surface around its vertically centered content.
            .child({
                let inset = if lines { 0. } else { (field_height(touch) - field_height(false)) / 2. };
                div()
                    .absolute()
                    .inset_0()
                    .top(px(inset))
                    .bottom(px(inset))
                    .rounded(px(corner))
                    .bg(style.fill)
                    .when(error, |frame| frame.border_2().border_color(style.error))
                    .when(!error, |frame| crate::button::rim(frame, style))
                    .when(!inert, |frame| frame.child(field_fill(
                        format!("{field_id}-hover"),
                        style.window_button_hover,
                        corner,
                    )))
            })
            .when(!inert, |field| {
                field
                    .cursor_text()
                    // A press anywhere on it puts the caret in it.
                    .on_mouse_down(MouseButton::Left, move |_, window, _| {
                        if !held.is_focused(window) {
                            window.focus(&held);
                        }
                    })
            })
            .children(prefix.map(|prefix| div().relative().flex_none().child(prefix)))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .when(!lines, |inner| inner.h_full())
                    .child(text),
            )
            .children(
                suffix
                    .into_iter()
                    .map(|end| div().relative().flex_none().child(end)),
            )
            .when(disabled, |field| field.opacity(0.5))
            .when_some(ring.filter(|_| !inert), |field, ring| {
                field.child(ring.marker(
                    field_id.into(),
                    corner,
                    Some(focus),
                ))
            })
    }
}

/// Names `input` for screen readers by `label`, with `error` (or else
/// `warning`) as its description, and makes it a Tab stop unless `disabled`. Done as the
/// entry is drawn, before the field draws itself, so it takes no redraw.
pub(crate) fn name_field(
    input: &Entity<TextInput>,
    label: Option<SharedString>,
    error: Option<SharedString>,
    warning: Option<SharedString>,
    disabled: bool,
    cx: &mut App,
) {
    input.update(cx, |input, _| {
        input.name_from_frame(label, error, warning);
        input.set_tab_stop(!disabled);
    });
}

/// A field's label, over it: small, in semibold, in the text colour.
pub fn label_above(label: SharedString, style: &Style) -> Div {
    div()
        .text_size(text::CAPTION.px())
        .line_height(text::CAPTION.line_px())
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(style.text)
        .child(label)
}

/// A line under a field, in `colour`: an error, or a warning.
pub(crate) fn note_under(note: SharedString, colour: Hsla) -> Div {
    div()
        .text_size(text::CAPTION.px())
        .line_height(text::CAPTION.line_px())
        .font_weight(FontWeight::MEDIUM)
        .text_color(colour)
        .child(note)
}

/// What's wrong with a field, under it. It's announced as soon as it's there.
pub(crate) fn error_under(error: SharedString, style: &Style) -> Stateful<Div> {
    inline_error("error", error, style)
}

/// A form-level error announced as an alert. Use Entry::error for a single field.
pub fn inline_error(id: impl Into<skaera::ElementId>, error: impl Into<SharedString>, style: &Style) -> Stateful<Div> {
    let error = error.into();
    note_under(error.clone(), style.error)
        .id(id)
        .role(skaera::Role::Alert)
        .aria_live(skaera::Live::Assertive)
        .aria_label(error)
}

/// A text entry: the app's [`TextInput`] in a filled frame, its label
/// above.
///
/// ```ignore
/// Entry::new("folder", self.folder.clone())
///     .label("Install folder")
///     .error(self.folder_error.clone())
///     .build(&style, cx)
/// ```
#[derive(IntoElement)]
pub struct Entry {
    id: SharedString,
    input: Entity<TextInput>,
    label: Option<SharedString>,
    icon: Option<SharedString>,
    suffix: Vec<AnyElement>,
    error: Option<SharedString>,
    disabled: bool,
    passive: bool,
    touch: bool,
    ring: Option<Ring>,
}

impl Entry {
    /// The entry called `id`, showing `input`.
    pub fn new(id: impl Into<SharedString>, input: Entity<TextInput>) -> Self {
        Entry {
            id: id.into(),
            input,
            label: None,
            icon: None,
            suffix: Vec::new(),
            error: None,
            disabled: false,
            passive: false,
            touch: false,
            ring: None,
        }
    }

    /// What it's for, over the field, and the field's name for screen
    /// readers. Without one, the field is called by its placeholder.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// An icon before the text, muted.
    pub fn icon(mut self, name: impl Into<SharedString>) -> Self {
        self.icon = Some(name.into());
        self
    }

    /// Something after the text, inside the frame: a small button. Each one
    /// adds another, in order.
    pub fn suffix(mut self, suffix: impl IntoElement) -> Self {
        self.suffix.push(suffix.into_any_element());
        self
    }

    /// What's wrong with what's typed, or `None`: a red ring round the
    /// field, the message under it.
    pub fn error(mut self, error: Option<impl Into<SharedString>>) -> Self {
        self.error = error.map(Into::into);
        self
    }

    /// Drawn faded, its text as it stands, taking no input or focus.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Drawn as it stands, at full strength, taking no input, focus or
    /// pointer: for a field still showing as it fades out after closing.
    pub fn passive(mut self, passive: bool) -> Self {
        self.passive = passive;
        self
    }

    /// Sized for a touchscreen.
    pub fn touch(mut self, touch: bool) -> Self {
        self.touch = touch;
        self
    }

    /// The window's focus ring, round the field while it has the keyboard.
    pub fn focus_ring(mut self, ring: &Ring) -> Self {
        self.ring = Some(ring.clone());
        self
    }

    /// The entry drawn in `style`, with `note` (a warning) under the field
    /// when there's no error to show.
    fn build_noted(
        self,
        style: &Style,
        note: Option<(SharedString, Hsla)>,
        cx: &mut App,
    ) -> Stateful<Div> {
        let Entry {
            id,
            input,
            label,
            icon: symbol,
            suffix,
            error,
            disabled,
            passive,
            touch,
            ring,
        } = self;
        let warning = note.as_ref().map(|(note, _)| note.clone());
        name_field(
            &input,
            label.clone(),
            error.clone(),
            warning,
            disabled || passive,
            cx,
        );
        let mut field = Field::new(id.clone(), input);
        field.prefix =
            symbol.map(|name| icon(name, 16.).text_color(style.muted).into_any_element());
        field.suffix = suffix;
        field.error = error.is_some();
        field.disabled = disabled;
        field.passive = passive;
        field.touch = touch;
        field.ring = ring;
        let under = match error {
            Some(error) => Some(error_under(error, style).into_any_element()),
            None => note.map(|(note, colour)| note_under(note, colour).into_any_element()),
        };
        let selector = id.clone();
        div()
            .id(id)
            .debug_selector(move || selector.to_string())
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(LABEL_GAP))
            .children(label.map(|label| label_above(label, style)))
            .child(field.build(style, cx))
            .children(under)
    }

    /// The entry drawn in `style`.
    pub fn build(self, style: &Style, cx: &mut App) -> Stateful<Div> {
        self.build_noted(style, None, cx)
    }
}

impl RenderOnce for Entry {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        self.build(&style, cx)
    }
}

/// The eye that shows and hides a password, for a field called `id` holding
/// `input`: a flat circular button, pressed while the password shows. It isn't
/// a Tab stop: Tab goes on from the field.
pub(crate) fn reveal_button(
    id: &SharedString,
    input: &Entity<TextInput>,
    style: &Style,
    cx: &App,
) -> Stateful<Div> {
    let shown = input.read(cx).is_revealed();
    let button_id = SharedString::from(format!("{id}-reveal"));
    let selector = button_id.clone();
    let input = input.clone();
    Button::new(button_id)
        .flat()
        .circular()
        .size(ButtonSize::Small)
        .icon(if shown { "view-conceal" } else { "view-reveal" })
        .label(if shown {
            "Hide password"
        } else {
            "Show password"
        })
        .chosen(shown)
        .on_click(move |_, window, cx| {
            input.update(cx, |input, cx| input.set_revealed(!shown, cx));
            // The caret stays in the field.
            let focus = input.read(cx).focus_handle(cx);
            window.focus(&focus);
        })
        // Not a Tab stop of its own; screen readers still find it, and can
        // press it.
        .tab_stop(false)
        // The field is lit too while the pointer is on this.
        .build(&style.on(style.window_button_hover))
        .size(px(28.))
        .debug_selector(move || selector.to_string())
}

/// Whether Caps Lock warns on `input`: it's on, and the field has the
/// keyboard.
pub(crate) fn caps_lock_warns(input: &Entity<TextInput>, window: &Window, cx: &App) -> bool {
    window.capslock().on && input.read(cx).focus_handle(cx).is_focused(window)
}

/// The Caps Lock warning's icon, at the field's end.
pub(crate) fn caps_lock_icon(style: &Style) -> AnyElement {
    icon("dialog-warning", 16.)
        .text_color(crate::feedback::warning(style))
        .into_any_element()
}

/// Draws again when Caps Lock changes, while the focus is in `element`
/// (the field's frame): the warning comes and goes with it.
pub(crate) fn follow_caps_lock(element: Stateful<Div>, warned: bool) -> Stateful<Div> {
    element.on_modifiers_changed(move |event, window, _| {
        if event.capslock.on != warned {
            window.refresh();
        }
    })
}

/// A password entry: an [`Entry`] for a [`TextInput::secret`] field, with
/// an eye at its end to show the password as it is and hide it again, and
/// "Caps Lock is on" under it, with a warning sign in the field, while
/// Caps Lock is on and the field has the keyboard.
///
/// Screen readers hear a password field (dots for its value, even while
/// it shows); the eye is a toggle button, "Show password", pressed while
/// the password shows. The Caps Lock warning is the field's description.
#[derive(IntoElement)]
pub struct PasswordEntry {
    entry: Entry,
    palette: Option<Style>,
}

impl PasswordEntry {
    /// The entry called `id`, showing `input`, which should be
    /// [`TextInput::secret`].
    pub fn new(id: impl Into<SharedString>, input: Entity<TextInput>) -> Self {
        PasswordEntry {
            entry: Entry::new(id, input),
            palette: None,
        }
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.entry = self.entry.label(label);
        self
    }

    pub fn error(mut self, error: Option<impl Into<SharedString>>) -> Self {
        self.entry = self.entry.error(error);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.entry = self.entry.disabled(disabled);
        self
    }

    pub fn touch(mut self, touch: bool) -> Self {
        self.entry = self.entry.touch(touch);
        self
    }

    pub fn focus_ring(mut self, ring: &Ring) -> Self {
        self.entry = self.entry.focus_ring(ring);
        self
    }

    /// Drawn in `style` rather than the window's [`Style`], where it's used
    /// as an element (it reads Caps Lock as it's drawn): a dialog on glass.
    pub fn palette(mut self, style: &Style) -> Self {
        self.palette = Some(style.clone());
        self
    }

    /// The entry drawn in `style`.
    pub fn build(self, style: &Style, window: &Window, cx: &mut App) -> Stateful<Div> {
        let mut entry = self.entry;
        let warns = !entry.disabled && !entry.passive && caps_lock_warns(&entry.input, window, cx);
        let mut ends = Vec::new();
        if warns {
            ends.push(caps_lock_icon(style));
        }
        if !entry.disabled && !entry.passive {
            ends.push(reveal_button(&entry.id, &entry.input, style, cx).into_any_element());
        }
        entry.suffix.splice(0..0, ends);
        let note = warns.then(|| {
            (
                SharedString::from(CAPS_LOCK),
                crate::feedback::warning(style),
            )
        });
        follow_caps_lock(entry.build_noted(style, note, cx), warns)
    }
}

impl RenderOnce for PasswordEntry {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = self
            .palette
            .take()
            .unwrap_or_else(|| cx.global::<Style>().clone());
        self.build(&style, window, cx)
    }
}
