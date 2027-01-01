//! [`AlertDialog`]: a question before something happens, with its answers as
//! buttons.

use super::{Dialog, body, content_palette, is_sheet, title};
use crate::input::CheckButton;
use crate::button::{Button, ButtonRole, ButtonSize};
use crate::feedback::badge::accent_text;
use crate::focus::Ring;
use crate::icons::icon;
use crate::motion::Phase;
use crate::style::{Style, radius, space, text};
use skaera::prelude::*;
use skaera::{
    AnyElement, App, Div, FocusHandle, FontWeight, Haptic, SharedString, Stateful, Window, div,
    px,
};
use std::rc::Rc;

/// An alert comparing two files is this wide, room for both side by side.
pub const COMPARE_WIDTH: f32 = 460.;
/// An alert's answers' corners: every button's, set in by the card's
/// padding, like its words.
const ANSWER_RADIUS: f32 = radius::BUTTON;
/// The room between the answers side by side.
const ANSWER_SPACING: f32 = 12.;
/// The room between an alert's words (or what's under them) and its answers.
const ANSWER_GAP: f32 = 24.;

type Handler = Rc<dyn Fn(&mut Window, &mut App)>;
type ResponseHandler = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;
type ToggleHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;

/// How an answer's button looks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ResponseAppearance {
    /// A plain button: Cancel, Skip.
    #[default]
    Default,
    /// The accent: the answer the alert suggests.
    Suggested,
    /// Tinted red: an answer that can't be taken back. An alert with one
    /// opens with the keyboard on its close answer (Cancel), so Enter never
    /// does it by accident.
    Destructive,
}

impl ResponseAppearance {
    /// The button role it's drawn with.
    pub fn role(self) -> ButtonRole {
        match self {
            ResponseAppearance::Default => ButtonRole::Neutral,
            ResponseAppearance::Suggested => ButtonRole::Primary,
            ResponseAppearance::Destructive => ButtonRole::Destructive,
        }
    }
}

/// One of an alert's answers: a button along its foot.
#[derive(Clone, Debug)]
pub struct Response {
    /// What [`AlertDialog::on_response`] is told; the button's element id
    /// and debug selector too.
    pub id: SharedString,
    pub label: SharedString,
    pub appearance: ResponseAppearance,
    pub disabled: bool,
}

/// Something more an alert's action can do, ticked or not: a tick box under
/// what it says ("Do the same for the other 2 files").
#[derive(Clone, Debug)]
pub struct Choice {
    pub label: SharedString,
    pub detail: Option<SharedString>,
    pub on: bool,
}

/// One side of a file comparison ([`AlertDialog::compare`]): the file
/// already there, or the one coming. Its picture (a thumbnail) or icon, what
/// it is ("Already there"), its size and when it was changed.
pub struct ComparedFile {
    caption: SharedString,
    size: SharedString,
    modified: SharedString,
    icon: SharedString,
    picture: Option<AnyElement>,
    newer: bool,
}

impl ComparedFile {
    /// `caption` says which it is ("Already there", "Pasting, newer").
    pub fn new(
        caption: impl Into<SharedString>,
        size: impl Into<SharedString>,
        modified: impl Into<SharedString>,
    ) -> Self {
        ComparedFile {
            caption: caption.into(),
            size: size.into(),
            modified: modified.into(),
            icon: "text-x-generic".into(),
            picture: None,
            newer: false,
        }
    }

    /// The icon shown without a picture, by name.
    pub fn icon(mut self, name: impl Into<SharedString>) -> Self {
        self.icon = name.into();
        self
    }

    /// Its thumbnail, drawn 48 points square with rounded corners, in place
    /// of the icon.
    pub fn picture(mut self, picture: impl IntoElement) -> Self {
        self.picture = Some(picture.into_any_element());
        self
    }

    /// The newer of the two: on the accent's tint, its caption in the
    /// accent.
    pub fn newer(mut self, newer: bool) -> Self {
        self.newer = newer;
        self
    }

    /// What screen readers hear it as: "Already there, 4.1 MB, Today, 08:14".
    fn spoken(&self) -> SharedString {
        format!("{}, {}, {}", self.caption, self.size, self.modified).into()
    }

    fn build(self, id: SharedString, style: &Style) -> Stateful<Div> {
        const PICTURE: f32 = 48.;
        let spoken = self.spoken();
        let tint = style.accent.opacity(if style.light { 0.15 } else { 0.22 });
        let picture = match self.picture {
            Some(picture) => div()
                .size(px(PICTURE))
                .flex_none()
                .rounded(px(crate::style::radius::CONTROL))
                .overflow_hidden()
                .child(picture),
            None => div()
                .size(px(PICTURE))
                .flex_none()
                .rounded(px(crate::style::radius::CONTROL))
                .bg(style.inset)
                .flex()
                .items_center()
                .justify_center()
                .child(icon(self.icon, 24.).text_color(style.muted)),
        };
        let selector = id.clone();
        div()
            .id(id)
            .debug_selector(move || selector.to_string())
            .role(skaera::Role::Group)
            .aria_label(spoken)
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(space::M))
            .p(px(10.))
            .rounded(px(radius::SURFACE))
            .bg(if self.newer { tint } else { style.fill })
            .child(picture)
            .child(
                div()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(text::CAPTION.px())
                            .line_height(text::CAPTION.line_px())
                            .when(self.newer, |caption| {
                                caption
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(accent_text(style))
                            })
                            .when(!self.newer, |caption| caption.text_color(style.muted))
                            .child(self.caption),
                    )
                    .child(
                        div()
                            .text_size(text::SECONDARY.px())
                            .line_height(text::SECONDARY.line_px())
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(self.size),
                    )
                    .child(
                        div()
                            .text_size(text::CAPTION.px())
                            .line_height(text::CAPTION.line_px())
                            .text_color(style.muted)
                            .child(self.modified),
                    ),
            )
    }
}

/// A question before something happens: maybe an icon, a heading, what it
/// means, maybe two files compared, a [`Choice`] or something of the app's,
/// and its answers as buttons along its foot, Cancel first and the action
/// last.
///
/// ```ignore
/// AlertDialog::new("confirm", "Uninstall Celeste?")
///     .body("Its saves stay.")
///     .response("cancel", "Cancel", ResponseAppearance::Default)
///     .response("uninstall", "Uninstall", ResponseAppearance::Destructive)
///     .default_response("uninstall")
///     .on_response(|id, window, cx| ...)
///     .on_close(|window, cx| ...)
/// ```
///
/// It closes, telling [`AlertDialog::on_close`], on Escape or a press on the
/// scrim. It opens with the keyboard on itself, so Enter answers with its
/// [`AlertDialog::default_response`]; but with a destructive answer it opens
/// on its close answer (Cancel), so Enter never does what can't be taken back
/// by accident. It stays in the middle of the window at a phone's width, its
/// answers stacked.
///
/// It's drawn on a [`Dialog`] called `id`; its tick box is `{id}-choice`,
/// the files compared `{id}-existing` and `{id}-incoming`.
#[derive(IntoElement)]
pub struct AlertDialog {
    id: SharedString,
    heading: SharedString,
    body: Option<SharedString>,
    icon: Option<SharedString>,
    choice: Option<Choice>,
    on_choice: Option<ToggleHandler>,
    compare: Option<(ComparedFile, ComparedFile)>,
    extra: Option<AnyElement>,
    responses: Vec<Response>,
    default_response: Option<SharedString>,
    close_response: Option<SharedString>,
    on_response: Option<ResponseHandler>,
    on_close: Option<Handler>,
    phase: Phase,
    sheet: Option<bool>,
    touch: bool,
    palette: Option<Style>,
    ring: Option<Ring>,
}

impl AlertDialog {
    pub fn new(id: impl Into<SharedString>, heading: impl Into<SharedString>) -> Self {
        AlertDialog {
            id: id.into(),
            heading: heading.into(),
            body: None,
            icon: None,
            choice: None,
            on_choice: None,
            compare: None,
            extra: None,
            responses: Vec::new(),
            default_response: None,
            close_response: None,
            on_response: None,
            on_close: None,
            phase: Phase::SHOWN,
            sheet: None,
            touch: false,
            palette: None,
            ring: None,
        }
    }

    /// The window's focus ring, round its tick box and buttons while they
    /// have the keyboard focus.
    pub fn focus_ring(mut self, ring: &Ring) -> Self {
        self.ring = Some(ring.clone());
        self
    }

    /// What it means, under the heading.
    pub fn body(mut self, body: impl Into<SharedString>) -> Self {
        self.body = Some(body.into());
        self
    }

    /// An icon over the heading, by name, in a round tint: red when an
    /// answer is destructive, the accent otherwise.
    pub fn icon(mut self, name: impl Into<SharedString>) -> Self {
        self.icon = Some(name.into());
        self
    }

    /// A tick box under the body. It's the app's to keep: it's told of a
    /// press ([`AlertDialog::on_choice`]) and draws the alert again.
    pub fn choice(mut self, choice: Choice) -> Self {
        self.choice = Some(choice);
        self
    }

    /// What a press on the tick box does, with what it's to become.
    pub fn on_choice(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_choice = Some(Rc::new(handler));
        self
    }

    /// Two files side by side under the body: the one `existing` already
    /// there and the one `incoming`, for a question such as Replace. Stacked
    /// at a phone's width.
    pub fn compare(mut self, existing: ComparedFile, incoming: ComparedFile) -> Self {
        self.compare = Some((existing, incoming));
        self
    }

    /// Something more under the body (and the tick box): a field to fill in.
    pub fn extra_child(mut self, child: impl IntoElement) -> Self {
        self.extra = Some(child.into_any_element());
        self
    }

    /// Adds an answer, after any earlier one.
    pub fn response(
        mut self,
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        appearance: ResponseAppearance,
    ) -> Self {
        self.responses.push(Response {
            id: id.into(),
            label: label.into(),
            appearance,
            disabled: false,
        });
        self
    }

    /// Draws the answer `id` faded, taking no press, unless `enabled`.
    pub fn response_enabled(mut self, id: &str, enabled: bool) -> Self {
        for response in &mut self.responses {
            if response.id == id {
                response.disabled = !enabled;
            }
        }
        self
    }

    /// The answer Enter gives while the alert itself has the keyboard.
    pub fn default_response(mut self, id: impl Into<SharedString>) -> Self {
        self.default_response = Some(id.into());
        self
    }

    /// The answer that's the way back: the keyboard starts on it when an
    /// answer is destructive. The first plain answer without.
    pub fn close_response(mut self, id: impl Into<SharedString>) -> Self {
        self.close_response = Some(id.into());
        self
    }

    /// What an answer does, with its id. The app closes the alert.
    pub fn on_response(
        mut self,
        handler: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_response = Some(Rc::new(handler));
        self
    }

    /// What Escape and a press on the scrim do: the app closes the alert.
    pub fn on_close(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(handler));
        self
    }

    /// See [`Dialog::phase`].
    pub fn phase(mut self, phase: Phase) -> Self {
        self.phase = phase;
        self
    }

    /// A bottom sheet (or not) whatever the window's width; without, it's
    /// one at a phone's width, as every dialog is, and a card in the
    /// middle wider.
    pub fn sheet(mut self, sheet: bool) -> Self {
        self.sheet = Some(sheet);
        self
    }

    /// Buttons sized for a touchscreen.
    pub fn touch(mut self, touch: bool) -> Self {
        self.touch = touch;
        self
    }

    /// The colours to draw it in; otherwise the [`Style`] global's.
    pub fn palette(mut self, style: &Style) -> Self {
        self.palette = Some(style.clone());
        self
    }

    /// The answer the keyboard starts on: the close answer where one is
    /// destructive.
    fn first_focus(&self) -> Option<SharedString> {
        let destructive = self
            .responses
            .iter()
            .any(|response| response.appearance == ResponseAppearance::Destructive);
        if !destructive {
            return None;
        }
        // A close answer that's faded, or isn't among them, can't be started on.
        let there = |id: &SharedString| self.responses.iter().any(|one| one.id == *id && !one.disabled);
        self.close_response.clone().filter(there).or_else(|| {
            self.responses
                .iter()
                .find(|response| {
                    response.appearance == ResponseAppearance::Default && !response.disabled
                })
                .map(|response| response.id.clone())
        })
    }
}

impl RenderOnce for AlertDialog {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let ring = self.ring.clone();
        let wrap = |element: Stateful<Div>, id: SharedString, radius: f32, cx: &App| match &ring {
            Some(ring) => ring.control(element, id.into(), radius, cx),
            None => element,
        };
        let palette = match self.palette.clone() {
            Some(style) => style,
            None => cx.global::<Style>().clone(),
        };
        // Frosted over a view that blurs: its tick box and buttons in the
        // glass palette.
        let style = content_palette(&palette);
        // Narrow: at a phone's width its answers stack, each the full width.
        let narrow = is_sheet(window);
        let first_focus = self.first_focus();
        let destructive = self
            .responses
            .iter()
            .any(|response| response.appearance == ResponseAppearance::Destructive);
        // As it comes up.
        if destructive {
            let id = SharedString::from(format!("{}-warned", self.id));
            window.use_keyed_state(id, cx, |window, _| window.haptic(Haptic::Warning));
        }
        let heading = div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(space::S))
            .text_center()
            .children(self.icon.clone().map(|name| {
                let (tint, ink) = if destructive {
                    (
                        style
                            .destructive
                            .opacity(if style.light { 0.13 } else { 0.32 }),
                        style.error,
                    )
                } else {
                    (
                        style.accent.opacity(if style.light { 0.15 } else { 0.22 }),
                        accent_text(&style),
                    )
                };
                div()
                    .size(px(52.))
                    .mb(px(space::XS))
                    .rounded(px(radius::PILL))
                    .bg(tint)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon(name, 24.).text_color(ink))
            }))
            .child(title(self.heading.clone()))
            .children(self.body.clone().map(|copy| body(copy, &style)));
        let choice = self.choice.map(|choice| {
            let on = choice.on;
            let id = SharedString::from(format!("{}-choice", self.id));
            let on_choice = self.on_choice.clone();
            // The standard check: its tick fading in, the ring round it and
            // its label, Space and Enter toggling it.
            let mut check = CheckButton::new(id, on)
                .label(choice.label)
                .touch(self.touch)
                .when_some(choice.detail, |check, detail| check.detail(detail));
            if let Some(ring) = &ring {
                check = check.focus_ring(ring);
            }
            if let Some(on_choice) = on_choice {
                check = check.on_toggle(move |on, window, cx| on_choice(on, window, cx));
            }
            check.build(&style, cx)
        });
        let comparing = self.compare.is_some();
        let compare = self.compare.map(|(existing, incoming)| {
            div()
                .flex()
                .when(narrow, |row| row.flex_col())
                .gap(px(10.))
                .child(existing.build(format!("{}-existing", self.id).into(), &style))
                .child(incoming.build(format!("{}-incoming", self.id).into(), &style))
        });
        let on_response = self.on_response;
        // One that's faded isn't given by Enter either.
        let default_response = self.default_response.filter(|default| {
            !self.responses.iter().any(|one| one.id == *default && one.disabled)
        });
        let default_destructive = default_response.as_ref().is_some_and(|default| {
            let destructive = |one: &Response| one.appearance == ResponseAppearance::Destructive;
            self.responses.iter().any(|one| one.id == *default && destructive(one))
        });
        let mut initial: Option<FocusHandle> = None;
        let buttons: Vec<_> = self
            .responses
            .into_iter()
            .map(|response| {
                let id = response.id.clone();
                let label = response.label.clone();
                let on_response = on_response.clone();
                let selector = id.clone();
                let button = Button::new(id.clone())
                    .role(response.appearance.role())
                    .size(ButtonSize::Large)
                    .corners(ANSWER_RADIUS)
                    .touch(self.touch)
                    .label(label)
                    .disabled(response.disabled)
                    .on_click(move |_, window, cx| {
                        if let Some(on_response) = &on_response {
                            on_response(&id, window, cx);
                        }
                    })
                    .build(&style)
                    .debug_selector(move || selector.to_string());
                // Side by side, the answers share the width evenly.
                let button = button
                    .when(narrow, |b| b.w_full())
                    .when(!narrow, |b| b.flex_1().min_w_0());
                let first = first_focus.as_ref() == Some(&response.id);
                if first && !response.disabled {
                    // The keyboard starts here: its handle is the ring's,
                    // or one kept for it.
                    let handle = match &ring {
                        Some(ring) => ring.handle(response.id.clone().into(), cx),
                        None => window
                            .use_keyed_state(
                                SharedString::from(format!("{}-{}-focus", self.id, response.id)),
                                cx,
                                |_, cx| cx.focus_handle().tab_stop(true),
                            )
                            .read(cx)
                            .clone(),
                    };
                    initial = Some(handle.clone());
                    let button = match &ring {
                        Some(_) => button,
                        None => button.track_focus(&handle),
                    };
                    wrap(button, response.id, ANSWER_RADIUS, cx)
                } else {
                    wrap(button, response.id, ANSWER_RADIUS, cx)
                }
            })
            .collect();
        // The answers in from the card's edges by its padding, as its words
        // are, a clear gap above them so they don't crowd the words.
        let footer = div()
            .flex()
            .gap(px(ANSWER_SPACING))
            .mt(px(ANSWER_GAP - space::L))
            .when(narrow, |footer| footer.flex_col())
            .children(buttons);
        let mut dialog = Dialog::new(self.id)
            .alert(true)
            .label(self.heading)
            .when_some(self.body, |dialog, body| dialog.description(body))
            .phase(self.phase)
            .sheet(self.sheet.unwrap_or(narrow))
            .palette(&palette)
            .content_width(if comparing {
                COMPARE_WIDTH
            } else {
                super::WIDTH
            })
            .gap(px(space::XL))
            .child(heading)
            .children(compare)
            .children(choice)
            .children(self.extra)
            .child(footer);
        if let Some(initial) = &initial {
            dialog = dialog.initial_focus(initial);
        }
        if let Some(close) = self.on_close {
            dialog = dialog.on_close(move |window, cx| close(window, cx));
        }
        // With no answer to start the keyboard on, it starts on the alert itself:
        // Enter there never gives one that can't be undone.
        let default_response = default_response.filter(|_| !(default_destructive && initial.is_none()));
        if let (Some(default), Some(on_response)) = (default_response, on_response) {
            dialog = dialog.on_enter(move |window, cx| on_response(&default, window, cx));
        }
        dialog
    }
}
