//! Toasts: a short message in a strip at the window's foot, centred,
//! that goes by itself after a while.
//!
//! - [`Toast`]: what one says, and what more it carries: a symbol or a
//!   picture with a tick or an alert on it, a detail, buttons, a progress
//!   line, a ring round its close button for the time it has left.
//! - [`Toasts`]: the entity holding the one shown, its timing and its hold
//!   while the pointer is on it. An app keeps a handle to it and
//!   [`Toasts::push`]es to it from anywhere.
//! - [`ToastOverlay`]: the element drawing it, which tells the app of a
//!   press on a toast's button ([`ToastOverlay::on_action`]).
//!
//! One toast shows at a time: a new one takes the place of the one showing,
//! or waits for it if that has Undo or the like ([`Toasts::queue`]).
//! A toast rises and fades in from the foot ([`Presence`]), and fades out
//! as it goes. It goes after the timeout [`Toasts::new`] is given (or its
//! own), counted only while the pointer isn't on it; a failure
//! ([`Toast::failed`]) stays until it's closed.
//!
//! Work under way that the app tracks itself (a copy's progress, say) can
//! stand in the same stack, above the timed toast, as a live toast
//! ([`ToastOverlay::live`]): drawn alike, but from the app's state each
//! frame, with no timing of its own.
//!
//! Escape takes away the one showing, before it does anything to the page. A
//! menu or a dialog the focus is in closes first. A swipe down closes it too,
//! with a finger or a touchpad: it goes down with the fingers, and comes back up
//! if they let go before halfway.
//!
//! Times are read from Skaera's executor, so tests move them with its clock.
//!
//! Screen readers are told of a toast as it comes, without it taking the
//! focus: a status (an alert, said at once, for a failure) called by its
//! title, its detail as its description. Its buttons and its close button
//! are Tab stops, ringed by the window's focus ring when given one
//! ([`ToastOverlay::focus_ring`]).

use crate::button::{Button, ButtonRole, ButtonSize};
use crate::dialog::sheet::SheetSwipe;
use crate::focus::Ring;
use crate::icons::icon;
use crate::motion::{self, Phase, Presence, Track};
use crate::press::{Fill, press_fill};
use crate::progress::ProgressBar;
use crate::style::{Style, radius, space, text};
use skaera::prelude::*;
use skaera::{
    AnyElement, AnyWindowHandle, App, Bounds, Context, Div, Entity, FontWeight, Hsla, KeyContext,
    Path, PathBuilder, Pixels, SharedString, Stateful, Subscription, Task, WeakEntity, Window, canvas, div, point, px,
};
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// How far above the window's foot toasts sit, in points.
pub const BOTTOM: f32 = 24.;
/// The widest a toast grows, in points.
pub const MAX_WIDTH: f32 = 560.;
/// How wide a toast with a progress line is, so the line doesn't change
/// length as its words do.
pub const PROGRESS_WIDTH: f32 = 400.;
/// How large a toast's picture is drawn, in points.
pub const PICTURE: f32 = 36.;

/// Which toast: the one [`Toasts::push`] gave back, or one a live toast was
/// given ([`Toast::id`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ToastId(pub u64);

/// How what a toast reports went: a tick or an alert on its picture, or,
/// without one, a symbol in the colour of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Success,
    Failure,
}

/// A button on a toast.
#[derive(Clone, Debug)]
pub struct ToastButton {
    /// What [`ToastOverlay::on_action`] is told; the button's element id and
    /// debug selector too.
    pub id: SharedString,
    pub label: SharedString,
    pub role: ButtonRole,
}

/// A press on a toast's button: which toast, and which button.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToastAction {
    pub toast: ToastId,
    pub action: SharedString,
}

/// Draws a toast's picture, [`PICTURE`] points wide.
type Picture = Rc<dyn Fn(f32, &mut Window, &mut App) -> AnyElement>;

/// How long a toast stays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stay {
    /// The timeout [`Toasts`] was given.
    Usual,
    /// Until it's closed.
    Closed,
    For(Duration),
}

/// What a toast says, and what more it carries.
///
/// ```ignore
/// Toast::new("Moved 3 items to Trash").action("undo", "Undo")
/// Toast::new("Couldn't finish copying").detail(error).failed()
/// ```
#[derive(Clone)]
pub struct Toast {
    id: Option<ToastId>,
    title: SharedString,
    detail: Option<SharedString>,
    icon: Option<SharedString>,
    picture: Option<Picture>,
    outcome: Option<Outcome>,
    actions: Vec<ToastButton>,
    progress: Option<f32>,
    stay: Stay,
    drain: bool,
    closes: bool,
}

impl Toast {
    pub fn new(title: impl Into<SharedString>) -> Self {
        Toast {
            id: None,
            title: title.into(),
            detail: None,
            icon: None,
            picture: None,
            outcome: None,
            actions: Vec::new(),
            progress: None,
            stay: Stay::Usual,
            drain: false,
            closes: true,
        }
    }

    /// A line under the title, muted.
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// A symbol before the words, by icon name.
    pub fn icon(mut self, name: impl Into<SharedString>) -> Self {
        self.icon = Some(name.into());
        self
    }

    /// A picture before the words (what it acted on), drawn at the size
    /// it's given; with an [`Outcome`], a tick or an alert sits on its
    /// corner.
    pub fn picture(
        mut self,
        draw: impl Fn(f32, &mut Window, &mut App) -> AnyElement + 'static,
    ) -> Self {
        self.picture = Some(Rc::new(draw));
        self
    }

    /// It reports something done: a tick on its picture, or, without one,
    /// a tick in the success colour.
    pub fn succeeded(mut self) -> Self {
        self.outcome = Some(Outcome::Success);
        self
    }

    /// It reports a failure: an alert on its picture or in its place. It
    /// stays until it's closed.
    pub fn failed(mut self) -> Self {
        self.outcome = Some(Outcome::Failure);
        self.stay = Stay::Closed;
        self
    }

    /// A button, after any earlier one: a neutral one.
    pub fn action(self, id: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        self.action_with_role(id, label, ButtonRole::Neutral)
    }

    /// A button, after any earlier one, in `role`.
    pub fn action_with_role(
        mut self,
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        role: ButtonRole,
    ) -> Self {
        self.actions.push(ToastButton {
            id: id.into(),
            label: label.into(),
            role,
        });
        self
    }

    /// A progress line under the words, `fraction` full.
    pub fn progress(mut self, fraction: f32) -> Self {
        self.progress = Some(fraction);
        self
    }

    /// Stays until it's closed.
    pub fn stays(mut self) -> Self {
        self.stay = Stay::Closed;
        self
    }

    /// Stays for `timeout`, not the usual time.
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.stay = Stay::For(timeout);
        self
    }

    /// A ring round its close button empties over the time it has left. Off by
    /// default.
    pub fn drain(mut self, drain: bool) -> Self {
        self.drain = drain;
        self
    }

    /// Whether it has a button to close it: on by default; a live toast
    /// never has.
    pub fn closes(mut self, closes: bool) -> Self {
        self.closes = closes;
        self
    }

    /// The id a live toast is told by in [`ToastOverlay::on_action`].
    pub fn id(mut self, id: ToastId) -> Self {
        self.id = Some(id);
        self
    }

    /// What it says.
    pub fn title(&self) -> &SharedString {
        &self.title
    }

    /// Its line under the title.
    pub fn detail_text(&self) -> Option<&SharedString> {
        self.detail.as_ref()
    }

    /// Its buttons.
    pub fn actions(&self) -> &[ToastButton] {
        &self.actions
    }

    /// How it went, if it says.
    pub fn outcome(&self) -> Option<Outcome> {
        self.outcome
    }
}

/// The toast showing, and its timing.
#[derive(Clone)]
struct Shown {
    id: ToastId,
    toast: Toast,
    /// When it showed, by the executor's clock.
    since: Instant,
    /// How long the pointer held it before now.
    held: Duration,
    /// Since when the pointer holds it now.
    holding: Option<Instant>,
}

impl Shown {
    /// How long it has stayed at `now`, not counting while it was held.
    fn stayed(&self, now: Instant) -> Duration {
        let holding = self
            .holding
            .map_or(Duration::ZERO, |since| now.saturating_duration_since(since));
        now.saturating_duration_since(self.since)
            .saturating_sub(self.held + holding)
    }
}

/// The toast showing in a window, its timing and its hold: an entity an app
/// keeps a handle to, drawn by a [`ToastOverlay`].
pub struct Toasts {
    timeout: Duration,
    next: u64,
    shown: Option<Shown>,
    presence: Presence<Shown>,
    timer: Option<Task<()>>,
    /// Those waiting their turn: [`Toasts::queue`].
    waiting: VecDeque<(ToastId, Toast)>,
}

impl Toasts {
    /// No toast yet; each stays for `timeout` unless it says otherwise.
    pub fn new(timeout: Duration) -> Self {
        Toasts {
            timeout,
            next: 1,
            shown: None,
            presence: Presence::new(),
            timer: None,
            waiting: VecDeque::new(),
        }
    }

    /// Shows `toast` in place of any showing, and gives back its id.
    pub fn push(&mut self, toast: Toast, cx: &mut Context<Self>) -> ToastId {
        let id = self.next_id();
        self.show(id, toast, cx);
        id
    }

    /// Shows `toast` once the one showing has gone, if that has a button that
    /// goes with it, such as Undo. Otherwise it's shown at once, in its place.
    ///
    /// One that stays till it's closed isn't waited for, and goes after the
    /// usual time while others wait.
    pub fn queue(&mut self, toast: Toast, cx: &mut Context<Self>) -> ToastId {
        let waits = self.shown.as_ref().is_some_and(|shown| {
            let goes = !shown.toast.actions.is_empty() && self.stay(&shown.toast).is_some();
            goes || !self.waiting.is_empty()
        });
        if !waits {
            return self.push(toast, cx);
        }
        let id = self.next_id();
        self.waiting.push_back((id, toast));
        id
    }

    fn next_id(&mut self) -> ToastId {
        let id = ToastId(self.next);
        self.next += 1;
        id
    }

    fn show(&mut self, id: ToastId, toast: Toast, cx: &mut Context<Self>) {
        self.shown = Some(Shown {
            id,
            toast,
            since: cx.background_executor().now(),
            held: Duration::ZERO,
            holding: None,
        });
        self.schedule(cx);
        cx.notify();
    }

    /// Takes the toast `id` away, if it's showing or waiting. It fades out, or
    /// the next one waiting takes its place.
    pub fn dismiss(&mut self, id: ToastId, cx: &mut Context<Self>) {
        self.waiting.retain(|(waiting, _)| *waiting != id);
        if self.shown.as_ref().is_some_and(|shown| shown.id == id) {
            self.shown = None;
            self.timer = None;
            if let Some((next, toast)) = self.waiting.pop_front() {
                self.show(next, toast, cx);
            }
            cx.notify();
        }
    }

    /// Takes away whatever toast is showing, and those waiting.
    pub fn dismiss_all(&mut self, cx: &mut Context<Self>) {
        self.waiting.clear();
        if let Some(shown) = &self.shown {
            let id = shown.id;
            self.dismiss(id, cx);
        }
    }

    /// The toast showing, if any (not one fading out).
    pub fn current(&self) -> Option<(ToastId, &Toast)> {
        self.shown.as_ref().map(|shown| (shown.id, &shown.toast))
    }

    /// Escape was pressed: takes away the toast showing, if it can be closed.
    /// Whether there was one.
    fn escape(&mut self, cx: &mut Context<Self>) -> bool {
        let closes = self.shown.as_ref().filter(|shown| shown.toast.closes);
        let id = closes.map(|shown| shown.id);
        id.inspect(|id| self.dismiss(*id, cx)).is_some()
    }

    /// The pointer came onto toast `id` or left it: its time stands still
    /// while it's on it.
    pub fn hold(&mut self, id: ToastId, inside: bool, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        let Some(shown) = self.shown.as_mut().filter(|shown| shown.id == id) else {
            return;
        };
        match (inside, shown.holding) {
            (true, None) => {
                shown.holding = Some(now);
                self.timer = None;
            }
            (false, Some(since)) => {
                shown.held += now.saturating_duration_since(since);
                shown.holding = None;
                self.schedule(cx);
            }
            _ => {}
        }
        cx.notify();
    }

    /// How long `toast` stays, if not until it's closed.
    fn stay(&self, toast: &Toast) -> Option<Duration> {
        match toast.stay {
            Stay::Usual => Some(self.timeout),
            Stay::Closed => (!self.waiting.is_empty()).then_some(self.timeout),
            Stay::For(timeout) => Some(timeout),
        }
    }

    /// How much of the showing toast's time is left at `now`, 1 to 0, while
    /// it drains: what its ring shows, and whether it's moving.
    fn left(&self, now: Instant) -> Option<(f32, bool)> {
        let shown = self.shown.as_ref()?;
        let stay = self.stay(&shown.toast)?;
        let left = 1. - shown.stayed(now).as_secs_f32() / stay.as_secs_f32();
        Some((left.clamp(0., 1.), shown.holding.is_none()))
    }

    /// Times the showing toast out after what's left of its stay, unless
    /// it stays or the pointer holds it.
    fn schedule(&mut self, cx: &mut Context<Self>) {
        self.timer = None;
        let Some(shown) = &self.shown else {
            return;
        };
        let Some(stay) = self.stay(&shown.toast) else {
            return;
        };
        if shown.holding.is_some() {
            return;
        }
        let (id, stayed) = (shown.id, shown.stayed(cx.background_executor().now()));
        if stayed >= stay {
            self.dismiss(id, cx);
            return;
        }
        let wait = stay - stayed;
        self.timer = Some(cx.spawn(async move |toasts, cx| {
            cx.background_executor().timer(wait).await;
            let _ = toasts.update(cx, |toasts, cx| {
                if toasts.shown.as_ref().is_some_and(|shown| shown.id == id) {
                    toasts.schedule(cx);
                }
            });
        }));
    }
}

type ActionHandler = Rc<dyn Fn(&ToastAction, &mut Window, &mut App)>;

/// Draws the toasts in [`Toasts`], and any live ones, at the foot of the
/// element it's put in (it's absolutely placed, across its width): put it
/// last in the window's content, over the page.
///
/// A live toast rises and fades in as the timed one does, the first frame
/// it's drawn under its id; it goes at once, when the app stops giving it.
///
/// The timed toast's debug selector is `toast`, a live one's
/// `toast-live`; their parts' are `toast-dismiss`, `toast-picture`,
/// `toast-success` or `toast-failure` (the badge), `toast-detail`,
/// `toast-progress` and `toast-ring`, and each button's its id.
#[derive(IntoElement)]
pub struct ToastOverlay {
    toasts: Entity<Toasts>,
    live: Vec<Toast>,
    on_action: Option<ActionHandler>,
    palette: Option<Style>,
    ring: Option<Ring>,
}

impl ToastOverlay {
    pub fn new(toasts: &Entity<Toasts>) -> Self {
        ToastOverlay {
            toasts: toasts.clone(),
            live: Vec::new(),
            on_action: None,
            palette: None,
            ring: None,
        }
    }

    /// The window's focus ring, round a toast's buttons while they have the
    /// keyboard focus.
    pub fn focus_ring(mut self, ring: &Ring) -> Self {
        self.ring = Some(ring.clone());
        self
    }

    /// A live toast above the timed one: drawn from the app's state each
    /// frame, without a close button or timing. Give it an id
    /// ([`Toast::id`]) to tell its buttons apart.
    pub fn live(mut self, toast: Toast) -> Self {
        self.live.push(toast);
        self
    }

    /// What a press on a toast's button does. A timed toast goes first.
    pub fn on_action(
        mut self,
        handler: impl Fn(&ToastAction, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_action = Some(Rc::new(handler));
        self
    }

    /// The colours to draw in, raised ([`Style::raised`]);
    /// otherwise the [`Style`] global's.
    pub fn palette(mut self, style: &Style) -> Self {
        self.palette = Some(style.clone());
        self
    }
}

impl RenderOnce for ToastOverlay {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = match self.palette {
            Some(style) => style,
            None => cx.global::<Style>().clone(),
        };
        let style = style.raised();
        let animate = motion::animate(cx);
        // Drawn again whenever the toasts change (pushed, timed out,
        // dismissed), wherever that happens.
        let toasts = self.toasts.clone();
        let this_window = window.window_handle();
        window.use_keyed_state(("toasts", toasts.entity_id()), cx, |_, cx| {
            let changed = cx.observe(&toasts, |_, _, cx| cx.notify());
            (changed, closes_on_escape(toasts.downgrade(), this_window, cx))
        });
        let now = cx.background_executor().now();
        let (shown, left) = self.toasts.update(cx, |toasts, _| {
            toasts.presence.sync(toasts.shown.as_ref(), animate);
            let shown = toasts
                .presence
                .shown()
                .map(|(shown, phase)| (shown.clone(), phase));
            (shown, toasts.left(now))
        });
        let live: Vec<AnyElement> = self
            .live
            .into_iter()
            .enumerate()
            .map(|(index, toast)| {
                let id = toast.id.unwrap_or(ToastId(index as u64));
                // It rises and fades in as the timed one does, from when
                // it was first drawn.
                let track = window.use_keyed_state(("toast-live", id.0), cx, |_, _| {
                    let mut track = Track::new(motion::ENTER, motion::EXIT, 0.);
                    track.set(true, animate);
                    track
                });
                let track = *track.read(cx);
                Phase::new(track.sample().0, false)
                    .along(track)
                    .panel(
                        Strip {
                            id,
                            toast,
                            queued: None,
                            leaving: false,
                            drain: None,
                            on_action: self.on_action.clone(),
                            ring: self.ring.clone(),
                        }
                        .build(&style, window, cx),
                    )
                    .into_any_element()
            })
            .collect();
        let timed = shown.map(|(shown, phase)| {
            // Draining only while it's the one showing, not fading out;
            // with animations off it stands still, as drawn last.
            let drain = left
                .filter(|_| shown.toast.drain && !phase.leaving)
                .inspect(|(_, moving)| {
                    if *moving && animate {
                        motion::next_frame(window);
                    }
                })
                .map(|(left, _)| left);
            phase.panel(
                Strip {
                    id: shown.id,
                    toast: shown.toast,
                    queued: Some(self.toasts.clone()),
                    leaving: phase.leaving,
                    drain,
                    on_action: self.on_action.clone(),
                    ring: self.ring.clone(),
                }
                .build(&style, window, cx),
            )
        });
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom(px(above_foot(window, cx)))
            .px(px(space::L))
            .flex()
            .flex_col()
            .items_center()
            .child(
                // As wide as the room it's given, up to MAX_WIDTH: a long
                // message wraps rather than running off a phone's sides.
                div()
                    .w_full()
                    .max_w(px(MAX_WIDTH))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(space::S))
                    .children(live)
                    .children(timed),
            )
    }
}

/// How far toasts are from the window's foot: over the tabs, where they float there.
fn above_foot(window: &Window, cx: &App) -> f32 {
    let foot = crate::navigation::reach(window, cx).map_or(BOTTOM, |bar| bar + space::S);
    // Over a keyboard that the page goes on under.
    let keyboard = f32::from(window.under_keyboard());
    if keyboard > 0. { foot.max(keyboard + space::S) } else { foot }
}

/// Escape in `window` takes away the toast showing, and does nothing else.
/// First, wherever the focus is, but for what's open over the page, and for
/// what's being dragged, which it puts back.
fn closes_on_escape(
    toasts: WeakEntity<Toasts>,
    window: AnyWindowHandle,
    cx: &mut App,
) -> Subscription {
    cx.intercept_keystrokes(move |event, pressed_in, cx| {
        let key = &event.keystroke;
        let open = |context: &KeyContext| {
            context.contains(crate::menu::MENU_CONTEXT) || context.contains(crate::dialog::DIALOG_CONTEXT)
        };
        if key.key != "escape"
            || key.modifiers.modified()
            || pressed_in.window_handle() != window
            || cx.has_active_drag()
            || event.context_stack.iter().any(open)
        {
            return;
        }
        if toasts.update(cx, |toasts, cx| toasts.escape(cx)).unwrap_or(false) {
            cx.stop_propagation();
        }
    })
}

/// One toast drawn.
struct Strip {
    id: ToastId,
    toast: Toast,
    /// The entity it's from, for a timed toast.
    queued: Option<Entity<Toasts>>,
    /// It's on its way out.
    leaving: bool,
    /// How much of the ring round its close button is left.
    drain: Option<f32>,
    on_action: Option<ActionHandler>,
    ring: Option<Ring>,
}

impl Strip {
    /// The strip in `style` (the raised palette).
    fn build(self, style: &Style, window: &mut Window, cx: &mut App) -> Stateful<Div> {
        let Strip {
            id,
            toast,
            queued,
            leaving,
            drain,
            on_action,
            ring,
        } = self;
        let wrap = |element: Stateful<Div>, id: SharedString, radius: f32, cx: &App| match &ring {
            Some(ring) => ring.control(element, id.into(), radius, cx),
            None => element,
        };
        let live = queued.is_none();
        let selector = if live { "toast-live" } else { "toast" };
        let leading = leading(&toast, style, window, cx);
        let words = div()
            .debug_selector(|| "toast-words".into())
            .flex_auto()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(toast.title.clone())
            .children(toast.detail.clone().map(|detail| {
                div()
                    .debug_selector(|| "toast-detail".into())
                    .truncate()
                    .text_size(text::CAPTION.px())
                    .text_color(style.muted)
                    .font_weight(FontWeight::NORMAL)
                    .child(detail)
            }))
            .children(toast.progress.map(|fraction| {
                div().pt(px(6.)).pb(px(4.)).child(
                    ProgressBar::new(fraction)
                        .glide(("toast-progress", id.0))
                        .build(style)
                        .debug_selector(|| "toast-progress".into()),
                )
            }));
        let actions = toast
            .actions
            .iter()
            .map(|action| {
                let selector = action.id.clone();
                let pressed = ToastAction {
                    toast: id,
                    action: action.id.clone(),
                };
                let (queued, on_action) = (queued.clone(), on_action.clone());
                let button = Button::new(action.id.clone())
                    .role(action.role)
                    .size(ButtonSize::Small)
                    .label(action.label.clone())
                    .on_click(move |_, window, cx| {
                        if let Some(toasts) = &queued {
                            toasts.update(cx, |toasts, cx| toasts.dismiss(pressed.toast, cx));
                        }
                        if let Some(on_action) = &on_action {
                            on_action(&pressed, window, cx);
                        }
                    });
                let corners = button.radius();
                let button = button.build(style).debug_selector(move || selector.to_string());
                wrap(button, action.id.clone(), corners, cx)
            })
            .collect::<Vec<_>>();
        let dismiss = queued.clone().filter(|_| toast.closes).map(|toasts| {
            let stays = toast.stay == Stay::Closed;
            let button = dismiss_button(id, toasts, drain, stays, style);
            // No ring either, where it takes no focus.
            match stays {
                true => wrap(button, "toast-dismiss".into(), 15., cx),
                false => button,
            }
        });
        let failed = toast.outcome == Some(Outcome::Failure);
        let swiped = queued.clone().filter(|_| toast.closes).map(|toasts| {
            let swipe = window.use_keyed_state(("toast-swipe", id.0), cx, |_, _| SheetSwipe::default());
            let swipe = swipe.read(cx).clone();
            if leaving {
                swipe.leave();
            }
            let close = Rc::new(move |_: &mut Window, cx: &mut App| {
                toasts.update(cx, |toasts, cx| toasts.dismiss(id, cx));
            });
            let down = crate::pixels::whole(px(swipe.down()), window);
            (down, (!leaving).then(|| swipe.listen(above_foot(window, cx), close)))
        });
        let (down, swipe) = swiped.unwrap_or_default();
        let hold = queued;
        div()
            .id(("toast", id.0))
            .debug_selector(move || selector.into())
            .role(if failed {
                skaera::Role::Alert
            } else {
                skaera::Role::Status
            })
            .aria_live(if failed {
                skaera::Live::Assertive
            } else {
                skaera::Live::Polite
            })
            .aria_label(toast.title.clone())
            .when_some(toast.detail.clone(), |strip, detail| {
                strip.aria_description(detail)
            })
            .occlude()
            .relative()
            .top(down)
            .children(swipe)
            .max_w_full()
            .when(toast.progress.is_some(), |strip| strip.w(px(PROGRESS_WIDTH)))
            .pl(px(if leading.is_some() { 10. } else { 18. }))
            .pr(px(6.))
            .py(px(6.))
            .flex()
            .items_center()
            .gap(px(space::M))
            .rounded(px(radius::STRIP))
            .bg(style.surface)
            .border_1()
            .border_color(style.edge)
            .shadow(vec![crate::dialog::shadow(style)])
            .text_color(style.text)
            .text_size(text::SECONDARY.px())
            // At least as tall as one with a button, held up from inside: a
            // least height of its own is measured before words wrap, and then
            // two lines of them stood out of it.
            .child(div().flex_none().w_0().h(px(28.)).mr(px(-space::M)))
            .children(leading)
            .child(words)
            .children(actions)
            .children(dismiss)
            // It stays while the pointer is on it, to be read.
            .when_some(hold, |strip, toasts| {
                strip.on_hover(move |inside, _, cx| {
                    toasts.update(cx, |toasts, cx| toasts.hold(id, *inside, cx))
                })
            })
    }
}

/// What goes before a toast's words: its picture, with a badge for how it
/// went, or its symbol.
fn leading(toast: &Toast, style: &Style, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let colour = |outcome: Outcome| match outcome {
        Outcome::Success => style.success,
        Outcome::Failure => style.destructive,
    };
    if let Some(picture) = &toast.picture {
        let badge = toast.outcome.map(|outcome| {
            let (name, glyph) = match outcome {
                Outcome::Success => ("toast-success", "object-select"),
                Outcome::Failure => ("toast-failure", "window-close"),
            };
            div()
                .debug_selector(move || name.into())
                .absolute()
                .right(px(-5.))
                .bottom(px(-5.))
                .size(px(16.))
                .rounded(px(radius::PILL))
                .bg(colour(outcome))
                .flex()
                .items_center()
                .justify_center()
                .child(icon(glyph, 10.).text_color(crate::style::ink_on(colour(outcome))))
        });
        return Some(
            div()
                .debug_selector(|| "toast-picture".into())
                .flex_none()
                .relative()
                // As tall as it's drawn, so the badge sits on its corner.
                .w(px(PICTURE))
                .child(picture(PICTURE, window, cx))
                .children(badge)
                .into_any_element(),
        );
    }
    let name = toast.icon.clone().or_else(|| {
        toast.outcome.map(|outcome| {
            match outcome {
                Outcome::Success => "object-select",
                Outcome::Failure => "dialog-warning",
            }
            .into()
        })
    })?;
    // On the toast itself a failure is in the red of an error, which reads there.
    let tint: Hsla = match toast.outcome {
        None => style.muted,
        Some(Outcome::Failure) => style.error,
        Some(Outcome::Success) => style.success,
    };
    Some(icon(name, 20.).text_color(tint).into_any_element())
}

/// Highlight the dismiss glyph with a circle. A ring can show time left.
fn dismiss_button(
    id: ToastId,
    toasts: Entity<Toasts>,
    left: Option<f32>,
    stays: bool,
    style: &Style,
) -> Stateful<Div> {
    let feedback = style.translucent_highlights();
    div()
        .id("toast-dismiss")
        .debug_selector(|| "toast-dismiss".into())
        // As no close button, it's no Tab stop, but on a toast that stays
        // until it's closed: the keyboard has no other way to close that.
        .when(stays, |button| button.tab_index(0))
        .role(skaera::Role::Button)
        .aria_label("Dismiss")
        .relative()
        .size(px(30.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .on_click(move |_, _, cx| toasts.update(cx, |toasts, cx| toasts.dismiss(id, cx)))
        .child(press_fill(
            "toast-dismiss",
            Fill {
                rest: feedback.hover.opacity(0.),
                hover: feedback.hover,
                pressed: feedback.pressed,
                radius: crate::press::ROUND,
                spring: false,
            },
        ))
        .children(left.map(|left| ring_left(left, style)))
        .child(icon("window-close", if left.is_some() { 12. } else { 14. }).text_color(style.muted))
}

/// How wide the ring of the time left is drawn.
const RING: f32 = 2.;

/// The ring round a toast's close button, `left` of it still to go: from the
/// top, it empties clockwise, over a faint one that stays.
fn ring_left(left: f32, style: &Style) -> impl IntoElement {
    let (track, colour) = (style.text.opacity(0.12), style.text.opacity(0.7));
    div()
        .debug_selector(|| "toast-ring".into())
        .absolute()
        .inset(px(1.))
        .rounded(px(radius::PILL))
        .border(px(RING))
        .border_color(track)
        .child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    if let Some(arc) = arc_left(bounds, left) {
                        window.paint_path(arc, colour);
                    }
                },
            )
            // Over the faint one, which its parent's edge is.
            .absolute()
            .inset(px(-RING)),
        )
}

/// The part of a ring just inside `bounds` with `left` of it (0 to 1) still to
/// go, ending at the top.
fn arc_left(bounds: Bounds<Pixels>, left: f32) -> Option<Path<Pixels>> {
    if left <= 0.004 {
        return None;
    }
    let radius = (bounds.size.width - px(RING)) / 2.;
    let centre = bounds.center();
    let at = |turn: f32| {
        let (sin, cos) = (turn * std::f32::consts::TAU).sin_cos();
        point(centre.x + radius * sin, centre.y - radius * cos)
    };
    let mut arc = PathBuilder::stroke(px(RING));
    let from = 1. - left.min(1.);
    arc.move_to(at(from));
    // In two, as one arc can't be a whole ring.
    for to in [(1. + from) / 2., 1.] {
        arc.arc_to(point(radius, radius), px(0.), false, true, at(to));
    }
    arc.build().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use skaera::{Modifiers, Render, TestAppContext, VisualTestContext, point};
    use std::cell::RefCell;

    const TIMEOUT: Duration = Duration::from_secs(6);

    struct Page {
        toasts: Entity<Toasts>,
        pressed: Rc<RefCell<Vec<ToastAction>>>,
    }

    impl Render for Page {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let pressed = self.pressed.clone();
            div().size_full().relative().child(
                ToastOverlay::new(&self.toasts)
                    .on_action(move |action, _, _| pressed.borrow_mut().push(action.clone())),
            )
        }
    }

    fn open(
        cx: &mut TestAppContext,
    ) -> (Entity<Toasts>, Rc<RefCell<Vec<ToastAction>>>, &mut VisualTestContext) {
        cx.update(|cx| {
            cx.set_global(Style::for_scheme("Inter".into(), false, crate::style::DEFAULT_ACCENT));
            cx.set_animations_enabled(false);
        });
        let toasts = cx.new(|_| Toasts::new(TIMEOUT));
        let pressed = Rc::new(RefCell::new(Vec::new()));
        let (_, window) = cx.add_window_view(|_, _| Page {
            toasts: toasts.clone(),
            pressed: pressed.clone(),
        });
        window.run_until_parked();
        (toasts, pressed, window)
    }

    fn push(window: &mut VisualTestContext, toasts: &Entity<Toasts>, toast: Toast) -> ToastId {
        let id = window.update(|_, cx| toasts.update(cx, |toasts, cx| toasts.push(toast, cx)));
        window.run_until_parked();
        id
    }

    fn wait(window: &mut VisualTestContext, time: Duration) {
        window.executor().advance_clock(time);
        window.run_until_parked();
    }

    fn showing(window: &mut VisualTestContext, toasts: &Entity<Toasts>) -> bool {
        window.update(|_, cx| toasts.read(cx).current().is_some())
    }

    #[skaera::test]
    fn a_toast_goes_after_its_time(cx: &mut TestAppContext) {
        let (toasts, _, window) = open(cx);
        push(window, &toasts, Toast::new("Refused"));
        assert!(window.debug_bounds("toast").is_some());
        wait(window, TIMEOUT - Duration::from_millis(100));
        assert!(showing(window, &toasts));
        wait(window, Duration::from_millis(200));
        assert!(!showing(window, &toasts));
        assert!(window.debug_bounds("toast").is_none());
    }

    #[skaera::test]
    fn dismiss_hover_is_a_circle_around_the_countdown(cx: &mut TestAppContext) {
        let (toasts, _, window) = open(cx);
        push(window, &toasts, Toast::new("Saved").drain(true));
        let close = window.debug_bounds("toast-dismiss").unwrap();
        assert_eq!(close.center(), window.debug_bounds("toast-ring").unwrap().center());
        window.simulate_mouse_move(close.center(), None, Modifiers::default());
        window.run_until_parked();
        window.update(|window, _| {
            let bounds = close.scale(window.scale_factor());
            let scene = window.rendered_scene();
            let fill = scene.quads().iter().find(|q| q.bounds == bounds).unwrap();
            assert_eq!(fill.corner_radii.top_left.0 * 2., bounds.size.width.0);
        });
    }

    /// With animations off, the ring stands still: it asks for no
    /// frames.
    #[skaera::test]
    fn a_toasts_ring_asks_for_no_frames_with_animations_off(cx: &mut TestAppContext) {
        let (toasts, _, window) = open(cx);
        push(window, &toasts, Toast::new("Moved to Trash").drain(true));
        let before = crate::motion::frames_requested();
        window.update(|window, _| window.refresh());
        window.run_until_parked();
        assert!(window.debug_bounds("toast-ring").is_some());
        assert_eq!(crate::motion::frames_requested(), before);
    }

    /// The ring ends at the top and loses its start, round clockwise.
    #[test]
    fn a_ring_empties_clockwise_from_the_top() {
        let bounds = Bounds::new(point(px(0.), px(0.)), skaera::size(px(28.), px(28.)));
        let reach = |left| arc_left(bounds, left).map(|arc| *arc.bounds());
        let whole = reach(1.).unwrap();
        assert!((f32::from(whole.size.width) - 28.).abs() < 0.6, "{whole:?}");
        // Half gone: the right half is.
        let half = reach(0.5).unwrap();
        assert!(half.right() < px(15.5) && half.left() < px(0.6), "{half:?}");
        assert!((f32::from(half.size.height) - 28.).abs() < 0.6, "{half:?}");
        // A quarter left: the upper left one.
        let quarter = reach(0.25).unwrap();
        assert!(quarter.bottom() < px(15.5) && quarter.right() < px(15.5), "{quarter:?}");
        assert!(reach(0.).is_none());
    }

    #[skaera::test]
    fn a_toast_stays_while_the_pointer_is_on_it(cx: &mut TestAppContext) {
        let (toasts, _, window) = open(cx);
        push(window, &toasts, Toast::new("Moved to Trash").drain(true));
        wait(window, Duration::from_secs(2));
        let strip = window.debug_bounds("toast").unwrap();
        window.simulate_mouse_move(strip.center(), None, Modifiers::default());
        window.run_until_parked();
        wait(window, Duration::from_secs(30));
        assert!(showing(window, &toasts), "it went while held");
        assert!(window.debug_bounds("toast-ring").is_some());
        // Let go, it has the four seconds it had left.
        window.simulate_mouse_move(point(px(1.), px(1.)), None, Modifiers::default());
        window.run_until_parked();
        wait(window, Duration::from_millis(3900));
        assert!(showing(window, &toasts));
        wait(window, Duration::from_millis(200));
        assert!(!showing(window, &toasts));
    }

    #[skaera::test]
    fn a_failure_stays_until_closed(cx: &mut TestAppContext) {
        let (toasts, _, window) = open(cx);
        push(window, &toasts, Toast::new("Couldn't copy").failed());
        wait(window, Duration::from_secs(60));
        assert!(showing(window, &toasts));
        assert!(window.debug_bounds("toast-failure").is_none(), "no picture, no badge");
        let close = window.debug_bounds("toast-dismiss").unwrap();
        window.simulate_click(close.center(), Modifiers::default());
        window.run_until_parked();
        assert!(!showing(window, &toasts));
    }

    #[skaera::test]
    fn escape_takes_the_toast_away_but_not_one_that_cant_be_closed(cx: &mut TestAppContext) {
        let (toasts, _, window) = open(cx);
        push(window, &toasts, Toast::new("Couldn't copy").failed());
        window.simulate_keystrokes("ctrl-escape");
        assert!(showing(window, &toasts));
        window.simulate_keystrokes("escape");
        assert!(!showing(window, &toasts));
        // The next one waiting comes, and goes the same way.
        push(window, &toasts, Toast::new("Moved to Trash").action("undo", "Undo"));
        window.update(|_, cx| toasts.update(cx, |toasts, cx| toasts.queue(Toast::new("Synced"), cx)));
        window.simulate_keystrokes("escape");
        let title = |window: &mut VisualTestContext| {
            window.update(|_, cx| toasts.read(cx).current().map(|(_, toast)| toast.title().clone()))
        };
        assert_eq!(title(window), Some("Synced".into()));
        window.simulate_keystrokes("escape");
        assert_eq!(title(window), None);
        push(window, &toasts, Toast::new("Copying").closes(false));
        window.simulate_keystrokes("escape");
        assert!(showing(window, &toasts));
    }

    /// Escape does one thing at a time: what's open over the page, the toast,
    /// then the page.
    #[skaera::test]
    fn escape_closes_a_dialog_before_the_toast_and_the_toast_before_the_page(cx: &mut TestAppContext) {
        struct Over {
            toasts: Entity<Toasts>,
            focus: skaera::FocusHandle,
            dialog: bool,
            heard: usize,
        }
        impl Render for Over {
            fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                div()
                    .size_full()
                    .track_focus(&self.focus)
                    .when(self.dialog, |page| page.key_context(crate::dialog::DIALOG_CONTEXT))
                    .on_key_down(cx.listener(|this, _, _, _| this.heard += 1))
                    .child(ToastOverlay::new(&self.toasts))
            }
        }
        cx.update(|cx| {
            cx.set_global(Style::for_scheme("Inter".into(), false, crate::style::DEFAULT_ACCENT));
            cx.set_animations_enabled(false);
        });
        let toasts = cx.new(|_| Toasts::new(TIMEOUT));
        let (page, window) = cx.add_window_view(|window, cx| {
            let focus = cx.focus_handle();
            window.focus(&focus);
            Over { toasts: toasts.clone(), focus, dialog: true, heard: 0 }
        });
        push(window, &toasts, Toast::new("Moved to Trash"));
        let mut escape = |dialog: bool| {
            page.update(window, |page, cx| {
                page.dialog = dialog;
                cx.notify();
            });
            window.run_until_parked();
            window.simulate_keystrokes("escape");
            (page.read_with(window, |page, _| page.heard), showing(window, &toasts))
        };
        assert_eq!(escape(true), (1, true));
        assert_eq!(escape(false), (1, false));
        assert_eq!(escape(false), (2, false));
    }

    #[skaera::test]
    fn a_swipe_down_closes_a_toast_and_a_short_one_lets_it_back(cx: &mut TestAppContext) {
        let (toasts, _, window) = open(cx);
        push(window, &toasts, Toast::new("Moved to Trash").action("undo", "Undo"));
        let shown = window.debug_bounds("toast").unwrap();
        let swipe = |window: &mut VisualTestContext, by: &[f32]| {
            for by in by {
                window.simulate_event(skaera::ScrollWheelEvent {
                    position: shown.center(),
                    delta: skaera::ScrollDelta::Pixels(point(px(0.), px(*by))),
                    ..Default::default()
                });
                window.run_until_parked();
            }
        };
        let lift = |window: &mut VisualTestContext| {
            // Long enough after they moved to be no flick.
            std::thread::sleep(Duration::from_millis(120));
            window.simulate_event(skaera::ScrollWheelEvent {
                position: shown.center(),
                touch_phase: skaera::TouchPhase::Ended,
                ..Default::default()
            });
            window.run_until_parked();
        };
        // It goes with the fingers, and comes back from less than halfway.
        swipe(window, &[10., 10.]);
        let pulled = window.debug_bounds("toast").unwrap();
        assert!((pulled.top() - shown.top() - px(20.)).abs() <= px(1.), "{pulled:?}");
        lift(window);
        assert!(showing(window, &toasts));
        assert_eq!(window.debug_bounds("toast").unwrap(), shown);
        // Up is nothing.
        swipe(window, &[-20., -20.]);
        lift(window);
        assert!(showing(window, &toasts));
        swipe(window, &[20., 20., 10.]);
        assert!(showing(window, &toasts), "not before they lift");
        lift(window);
        assert!(!showing(window, &toasts));
        // One that can't be closed stays where it is.
        push(window, &toasts, Toast::new("Copying").closes(false));
        let still = window.debug_bounds("toast").unwrap();
        swipe(window, &[20., 20., 10.]);
        assert_eq!(window.debug_bounds("toast").unwrap(), still);
        lift(window);
        assert!(showing(window, &toasts));
    }

    #[skaera::test]
    fn a_toasts_button_says_which_and_closes_it(cx: &mut TestAppContext) {
        let (toasts, pressed, window) = open(cx);
        let id = push(
            window,
            &toasts,
            Toast::new("Moved to Trash").action("undo", "Undo").progress(0.5),
        );
        assert!(window.debug_bounds("toast-progress").is_some());
        let undo = window.debug_bounds("undo").unwrap();
        window.simulate_click(undo.center(), Modifiers::default());
        window.run_until_parked();
        assert_eq!(
            *pressed.borrow(),
            [ToastAction {
                toast: id,
                action: "undo".into()
            }]
        );
        assert!(!showing(window, &toasts));
    }

    #[skaera::test]
    fn a_new_toast_takes_the_old_ones_place(cx: &mut TestAppContext) {
        let (toasts, _, window) = open(cx);
        push(window, &toasts, Toast::new("One"));
        wait(window, Duration::from_secs(5));
        push(window, &toasts, Toast::new("Two"));
        // The first one's timer doesn't take the second away.
        wait(window, Duration::from_secs(2));
        let title = window.update(|_, cx| toasts.read(cx).current().map(|(_, t)| t.title().clone()));
        assert_eq!(title.as_ref().map(|t| t.as_ref()), Some("Two"));
    }

    #[skaera::test]
    fn a_queued_toast_waits_for_one_with_a_button(cx: &mut TestAppContext) {
        let (toasts, _, window) = open(cx);
        let queue = |window: &mut VisualTestContext, toast| {
            let id = window.update(|_, cx| toasts.update(cx, |toasts, cx| toasts.queue(toast, cx)));
            window.run_until_parked();
            id
        };
        let says = |window: &mut VisualTestContext| {
            let title = |cx: &App| toasts.read(cx).current().map(|(_, t)| t.title().to_string());
            window.update(|_, cx| title(cx))
        };
        // Nothing with a button shows: it's as if it was pushed.
        queue(window, Toast::new("One"));
        let gone = queue(window, Toast::new("Deleted").action("undo", "Undo"));
        assert_eq!(says(window).as_deref(), Some("Deleted"));
        queue(window, Toast::new("Two"));
        let taken_back = queue(window, Toast::new("Three"));
        queue(window, Toast::new("Four"));
        assert_eq!(says(window).as_deref(), Some("Deleted"));
        window.update(|_, cx| toasts.update(cx, |toasts, cx| toasts.dismiss(taken_back, cx)));
        window.update(|_, cx| toasts.update(cx, |toasts, cx| toasts.dismiss(gone, cx)));
        assert_eq!(says(window).as_deref(), Some("Two"));
        // Each has its own time.
        wait(window, Duration::from_secs(7));
        assert_eq!(says(window).as_deref(), Some("Four"));
        wait(window, Duration::from_secs(7));
        assert_eq!(says(window), None);
        // One that stays till it's closed keeps nobody waiting, before or after.
        queue(window, Toast::new("Deleted").action("undo", "Undo"));
        queue(window, Toast::new("Failed").failed());
        queue(window, Toast::new("Gone").action("undo", "Undo"));
        wait(window, Duration::from_secs(7));
        assert_eq!(says(window).as_deref(), Some("Failed"));
        wait(window, Duration::from_secs(7));
        assert_eq!(says(window).as_deref(), Some("Gone"));
        wait(window, Duration::from_secs(7));
        queue(window, Toast::new("Full").action("storage", "Storage").stays());
        queue(window, Toast::new("Five"));
        assert_eq!(says(window).as_deref(), Some("Five"));
    }

    #[skaera::test]
    fn screen_readers_are_told_of_a_toast_and_the_keyboard_reaches_it(cx: &mut TestAppContext) {
        use crate::a11y_tests::{find, focused};
        use skaera::{Live, Role};
        let (toasts, pressed, window) = open(cx);
        push(
            window,
            &toasts,
            Toast::new("Moved to Trash")
                .detail("notes.txt")
                .action("undo", "Undo"),
        );
        let nodes = window.a11y_tree();
        let status = find(&nodes, Role::Status, "Moved to Trash");
        assert_eq!(status.live(), Some(Live::Polite));
        assert_eq!(status.description(), Some("notes.txt"));
        find(&nodes, Role::Button, "Undo");
        find(&nodes, Role::Button, "Dismiss");
        // Its buttons are Tab stops; Enter presses one.
        window.update(|window, _| window.focus_next());
        assert_eq!(focused(window), Some((Role::Button, "Undo".into())));
        window.update(|window, _| window.focus_next());
        assert_ne!(focused(window), Some((Role::Button, "Dismiss".into())));
        window.update(|window, _| window.focus_prev());
        window.simulate_keystrokes("enter");
        assert_eq!(pressed.borrow().len(), 1);
        assert!(!showing(window, &toasts));
        // A failure is said at once.
        push(window, &toasts, Toast::new("Couldn't copy").failed());
        let nodes = window.a11y_tree();
        assert_eq!(
            find(&nodes, Role::Alert, "Couldn't copy").live(),
            Some(Live::Assertive)
        );
        // It stays, so the keyboard can close it.
        window.update(|window, _| window.focus_next());
        assert_eq!(focused(window), Some((Role::Button, "Dismiss".into())));
    }

    /// Whatever its words' lengths, they're all inside it.
    #[skaera::test]
    fn a_toast_is_as_tall_as_its_words(cx: &mut TestAppContext) {
        let (toasts, _, window) = open(cx);
        window.simulate_resize(skaera::size(px(1120.), px(760.)));
        let words = |letters: usize| "abcd ".repeat(letters / 5 + 1)[..letters].to_owned();
        for (title, detail) in [(11, 20), (27, 60), (90, 9), (90, 60), (90, 120), (5, 0), (90, 0)] {
            toasts.update(window, |toasts, cx| {
                toasts.dismiss_all(cx);
                let toast = Toast::new(words(title));
                toasts.push(
                    match detail {
                        0 => toast,
                        letters => toast.detail(words(letters)),
                    },
                    cx,
                );
            });
            window.run_until_parked();
            let toast = window.debug_bounds("toast").unwrap();
            let words = window.debug_bounds("toast-words").unwrap();
            assert!(
                words.top() >= toast.top() + px(5.) && words.bottom() <= toast.bottom() - px(5.),
                "{title} and {detail}: {words:?} in {toast:?}"
            );
            assert!(toast.size.height >= px(41.), "{toast:?}");
        }
    }

    #[skaera::test]
    fn a_long_toast_wraps_inside_a_phones_width(cx: &mut TestAppContext) {
        let (toasts, _, window) = open(cx);
        window.simulate_resize(skaera::size(px(360.), px(700.)));
        let long = "To add and play Flatpak games, let Cubby start other Flatpaks: turn on \
                    org.freedesktop.Flatpak under Session Bus in Flatseal, or run one command";
        window.update(|_, cx| toasts.update(cx, |toasts, cx| toasts.push(Toast::new(long), cx)));
        window.run_until_parked();
        let toast = window.debug_bounds("toast").unwrap();
        assert!(toast.left() >= px(0.) && toast.right() <= px(360.), "{toast:?}");
        // Wrapped onto more than one line.
        assert!(toast.size.height > px(42.), "{toast:?}");
    }

}
