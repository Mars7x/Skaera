//! What's under the pointer, said in the corner of its page:
//! [`HoverStatus`], a file's name in full and its size.
//!
//! A [`super::Tooltip`] says what a button does, beside it. On a page of
//! many things (files, pictures) one beside each would cover its
//! neighbours, so this says it in one place: a pill at the foot of the
//! page, at its end, [`INSET`] in. With the pointer down there itself it's
//! at the start instead, never over what it's about.
//!
//! It's frosted, as a toast is, the page showing through; solid with blur
//! turned off (`style::allow_blur`).
//!
//! It keeps a tooltip's time: it shows once the pointer has rested on
//! something for [`super::tooltip::DELAY`], follows from one thing to the
//! next while it's up, and goes when the pointer has been on nothing for
//! [`LINGER`], so it doesn't blink over the gaps between them. It takes no
//! presses, and screen readers don't hear it: what it's about says the
//! same for itself.

use super::tooltip::{self, DELAY};
use crate::motion::{self, Phase, Track};
use crate::style::Style;
use skaera::prelude::*;
use skaera::{
    App, Bounds, Context, DispatchPhase, Div, MouseMoveEvent, Pixels, Point, SharedString, Task,
    Window, canvas, div, px, relative,
};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

/// The room between the pill and the page's edges.
pub const INSET: f32 = 8.;
/// How long it stays once the pointer is on nothing.
pub const LINGER: Duration = Duration::from_millis(250);

/// The pill's words: a name, faded where it doesn't fit, and what goes
/// after it, always whole.
type Words = (SharedString, Option<SharedString>);

/// `HoverStatus::new("status").about("Beach.jpg").detail("131.7 kB")`,
/// over a page: a child of its `relative` element, drawn every frame,
/// with nothing to say or something.
#[derive(IntoElement)]
pub struct HoverStatus {
    id: SharedString,
    about: Option<SharedString>,
    detail: Option<SharedString>,
}

impl HoverStatus {
    pub fn new(id: impl Into<SharedString>) -> Self {
        HoverStatus {
            id: id.into(),
            about: None,
            detail: None,
        }
    }

    /// What's under the pointer, by name.
    pub fn about(mut self, name: impl Into<SharedString>) -> Self {
        self.about = Some(name.into());
        self
    }

    /// A fact about it, in brackets after its name: a size, a count. It can
    /// come later than the name.
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }
}

struct State {
    /// What's under the pointer now.
    wanted: Option<Words>,
    /// What the pill says: the last it was told while it goes.
    says: Words,
    shown: bool,
    track: Track,
    /// Until it shows, or goes.
    timer: Option<Task<()>>,
    /// At the page's start, out of the pointer's way.
    at_start: bool,
    page: Rc<Cell<Bounds<Pixels>>>,
}

impl State {
    fn new() -> Self {
        State {
            wanted: None,
            says: Default::default(),
            shown: false,
            track: Track::new(motion::ENTER, motion::EXIT, 0.),
            timer: None,
            at_start: false,
            page: Rc::default(),
        }
    }

    fn tell(&mut self, wanted: Option<Words>, cx: &mut Context<Self>) {
        if self.wanted == wanted {
            return;
        }
        let same = matches!((&self.wanted, &wanted), (Some(was), Some(now)) if was.0 == now.0);
        self.wanted = wanted;
        let up = self.shown || self.track.sample().0 > 0.;
        match &self.wanted {
            Some(words) if up => {
                self.says = words.clone();
                self.timer = None;
                self.show(true, cx);
            }
            // Its size, come while the pointer rests.
            Some(_) if same => {}
            Some(_) => self.after(DELAY, cx),
            None if self.shown => self.after(LINGER, cx),
            None => self.timer = None,
        }
    }

    /// Shows what's wanted `wait` from now, or goes.
    fn after(&mut self, wait: Duration, cx: &mut Context<Self>) {
        self.timer = Some(cx.spawn(async move |state, cx| {
            cx.background_executor().timer(wait).await;
            let _ = state.update(cx, |state, cx| {
                if let Some(words) = &state.wanted {
                    state.says = words.clone();
                }
                state.show(state.wanted.is_some(), cx);
                cx.notify();
            });
        }));
    }

    fn show(&mut self, shown: bool, cx: &App) {
        if self.shown != shown {
            self.shown = shown;
            self.track.set(shown, motion::animate(cx));
        }
    }

    /// Whether the pointer is where the pill would be, at the page's end.
    fn in_the_way(&self, pointer: Point<Pixels>) -> bool {
        let page = self.page.get();
        page.contains(&pointer)
            && pointer.x > page.center().x
            && pointer.y > page.bottom() - px(tooltip::HEIGHT + 2. * INSET)
    }
}

impl RenderOnce for HoverStatus {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        let state = window.use_keyed_state(self.id.clone(), cx, |_, _| State::new());
        let wanted = self.about.map(|name| (name, self.detail));
        let (t, moving) = state.update(cx, |state, cx| {
            state.tell(wanted, cx);
            state.at_start = state.in_the_way(window.mouse_position());
            state.track.sample()
        });
        if moving {
            motion::next_frame(window);
        }
        let (says, shown, at_start, page) = {
            let state = state.read(cx);
            (
                state.says.clone(),
                state.shown,
                state.at_start,
                state.page.clone(),
            )
        };
        let selector = self.id;
        let pill = (shown || t > 0.).then(|| {
            let pill = card(says, &style).debug_selector(move || selector.to_string());
            let phase = Phase { t, leaving: !shown };
            div().max_w(relative(0.5)).child(phase.fading(pill))
        });
        div()
            .absolute()
            .inset_0()
            .p(px(INSET))
            .flex()
            .items_end()
            .when(!at_start, |page| page.justify_end())
            .child(
                canvas(
                    move |bounds, _, _| page.set(bounds),
                    move |_, _, window, _| {
                        if !shown {
                            return;
                        }
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                            if phase != DispatchPhase::Bubble {
                                return;
                            }
                            state.update(cx, |state, cx| {
                                if state.in_the_way(event.position) != state.at_start {
                                    cx.notify();
                                }
                            });
                        });
                    },
                )
                .absolute()
                .inset_0(),
            )
            .children(pill)
    }
}

fn card((name, detail): Words, style: &Style) -> Div {
    let glass = style.on_glass();
    tooltip::card(&glass)
        .when(crate::style::blur_allowed(), |pill| pill.glass(glass.main))
        .gap(px(5.))
        .child(div().min_w_0().text_fade().child(name))
        .children(detail.map(|detail| div().flex_none().child(format!("({detail})"))))
}
