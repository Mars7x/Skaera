//! When a window draws: the decisions, apart from Wayland so they can be
//! tested.
//!
//! A window asks the compositor for a frame callback only while it wants
//! frames. An idle window commits nothing and asks for nothing, so it costs
//! nothing between frames; when the core marks it dirty (its redraw waker),
//! it draws at once if its last frame is older than a refresh, or asks for
//! a callback and draws when that comes. A DMA-BUF frame requests one
//! callback on its own commit so an arriving picture can use the next
//! refresh. An empty callback ends that chain. While a callback is
//! held back (the compositor considers the window hidden: covered, on
//! another workspace, or only shown in an overview) it draws on a timer, so
//! it's current whenever it's seen; time spent idle, asking for nothing,
//! isn't mistaken for that.

use std::time::{Duration, Instant};

/// How long a frame callback the window asked for goes unanswered before
/// the compositor counts as holding frames back; it answers within a
/// refresh while the window shows.
pub(crate) const FRAMES_WITHHELD: Duration = Duration::from_millis(50);
/// The pace of frames drawn while the compositor holds them back.
pub(crate) const WITHHELD_FRAME: Duration = Duration::from_millis(33);
/// A refresh, where the display's rate isn't known.
pub(crate) const DEFAULT_REFRESH: Duration = Duration::from_micros(16_667);

/// What to do next, from [`Pacer::wake`] and [`Pacer::end_frame`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Next {
    /// Nothing: a frame or timer on its way covers it, or nothing's wanted.
    Nothing,
    /// Run [`Pacer::fire`] with the timer's number after this long.
    Schedule(Duration, u64),
}

/// What a scheduled timer does ([`Pacer::fire`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fire {
    Nothing,
    /// Draw a frame now, without a callback.
    Draw,
    /// Ask for a frame callback, in a commit of its own.
    RequestCallback,
    /// Run [`Pacer::fire`] again after this long.
    Schedule(Duration, u64),
}

/// What ending a frame sends the compositor ([`Pacer::end_frame`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Completion {
    /// Ask for a frame callback with the commit.
    pub request_callback: bool,
    /// Commit the surface.
    pub commit: bool,
    pub next: Next,
}

/// A window's frame pacing.
#[derive(Debug, Default)]
pub(crate) struct Pacer {
    /// When the last frame began.
    last_frame: Option<Instant>,
    /// When the frame callback still to come was asked for.
    callback_since: Option<Instant>,
    /// A frame is being drawn.
    in_frame: bool,
    /// The first frame has begun; until then the first configure (or the
    /// colour it waits for) starts frames, and wakes do nothing.
    started: bool,
    /// A timer is scheduled.
    scheduled: bool,
    /// The scheduled timer's number: a frame drawn before it fires makes
    /// it stale, so it does nothing.
    timer: u64,
    /// The next frame commits even if it draws nothing: a configure was
    /// acknowledged, which the compositor takes on a commit.
    commit_wanted: bool,
    /// Ask for one callback with this frame, without keeping an animation running.
    stream_frame: bool,
    /// The compositor says the window can't be seen at all (xdg_toplevel's
    /// `suspended`): it draws nothing, not even on the withheld timer,
    /// until it can.
    suspended: bool,
    /// Woken while suspended: it draws once it isn't.
    wanted_while_suspended: bool,
}

impl Pacer {
    /// The core wants a frame: it marked the window dirty, or wants a
    /// callback run on the next frame.
    pub fn wake(&mut self, now: Instant) -> Next {
        if self.suspended {
            self.wanted_while_suspended = true;
            return Next::Nothing;
        }
        if !self.started || self.in_frame || self.scheduled {
            // The first frame, the frame being drawn (`end_frame`), or the
            // timer covers it.
            return Next::Nothing;
        }
        let wait = match self.callback_since {
            // A callback is on its way; draw anyway if it's held back.
            Some(since) => self.withheld_wait(since, now),
            None => Duration::ZERO,
        };
        Next::Schedule(wait, self.schedule())
    }

    fn schedule(&mut self) -> u64 {
        self.scheduled = true;
        self.timer += 1;
        self.timer
    }

    /// The next frame commits even if it draws nothing.
    pub fn want_commit(&mut self) {
        self.commit_wanted = true;
    }

    /// A live producer can deliver its next picture just before or just after
    /// the refresh. Ask with the buffer, avoiding a second commit and round trip.
    pub fn stream_frame(&mut self) {
        self.stream_frame = true;
    }

    /// How long until a frame drawn for a held-back callback asked for at
    /// `since`.
    fn withheld_wait(&self, since: Instant, now: Instant) -> Duration {
        let withheld = FRAMES_WITHHELD.saturating_sub(now.saturating_duration_since(since));
        let paced = self.last_frame.map_or(Duration::ZERO, |at| {
            WITHHELD_FRAME.saturating_sub(now.saturating_duration_since(at))
        });
        withheld.max(paced)
    }

    /// The scheduled timer fired; `refresh` is the display's.
    pub fn fire(&mut self, timer: u64, now: Instant, refresh: Duration) -> Fire {
        if !self.scheduled || timer != self.timer {
            return Fire::Nothing;
        }
        self.scheduled = false;
        if self.suspended {
            self.wanted_while_suspended = true;
            return Fire::Nothing;
        }
        if !self.started || self.in_frame {
            return Fire::Nothing;
        }
        if let Some(since) = self.callback_since {
            let wait = self.withheld_wait(since, now);
            if wait.is_zero() {
                return Fire::Draw;
            }
            return Fire::Schedule(wait, self.schedule());
        }
        // Idle until now: draw at once unless the last frame was within a
        // refresh, when a callback paces it. Not if a configure waits for a
        // commit: asking for the callback would take up the window's new size
        // with the old picture, stretched to it until the frame after.
        if self.commit_wanted
            || self
                .last_frame
                .is_none_or(|at| now.saturating_duration_since(at) >= refresh)
        {
            Fire::Draw
        } else {
            self.callback_since = Some(now);
            Fire::RequestCallback
        }
    }

    /// A frame begins: for a callback the compositor sent (`from_callback`),
    /// or otherwise (the first, or one drawn without a callback).
    pub fn begin_frame(&mut self, now: Instant, from_callback: bool) {
        if from_callback {
            self.callback_since = None;
        }
        self.started = true;
        self.in_frame = true;
        // The frame covers what a scheduled timer was for.
        self.scheduled = false;
        self.last_frame = Some(now);
    }

    /// The window was suspended, or no longer is; once it isn't, it draws
    /// if it was woken meanwhile.
    pub fn set_suspended(&mut self, suspended: bool, now: Instant) -> Next {
        if self.suspended == suspended {
            return Next::Nothing;
        }
        self.suspended = suspended;
        if !suspended && std::mem::take(&mut self.wanted_while_suspended) {
            // A callback asked for before is no longer awaited.
            self.callback_since = None;
            return self.wake(now);
        }
        Next::Nothing
    }

    /// Whether a frame is being drawn.
    pub fn in_frame(&self) -> bool {
        self.in_frame
    }

    /// The frame ends: it `presented` a new image or not, and the core
    /// `wants_another` (an animation, or the window dirtied as it drew).
    /// A frame that drew nothing and wants nothing more commits nothing.
    pub fn end_frame(&mut self, now: Instant, presented: bool, wants_another: bool) -> Completion {
        self.in_frame = false;
        let streaming = std::mem::take(&mut self.stream_frame) && presented;
        let request_callback =
            (wants_another || streaming) && self.callback_since.is_none() && !self.suspended;
        // An empty callback used no display slot. A picture arriving just
        // afterwards may draw immediately rather than wait another refresh.
        if !presented && !wants_another && self.callback_since.is_none() {
            self.last_frame = None;
        }
        if request_callback {
            self.callback_since = Some(now);
        }
        let wanted = std::mem::take(&mut self.commit_wanted);
        let commit = presented || request_callback || wanted;
        // Wanting another with a callback already asked for (and held
        // back, or the frame wouldn't have been drawn without it): the
        // withheld timer draws it.
        let next = if wants_another && !request_callback {
            self.wake(now)
        } else {
            Next::Nothing
        };
        Completion {
            request_callback,
            commit,
            next,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REFRESH: Duration = DEFAULT_REFRESH;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    /// A pacer past its first frame, which wanted nothing more, at `t0`.
    fn idle(t0: Instant) -> Pacer {
        let mut pacer = Pacer::default();
        pacer.begin_frame(t0, false);
        let done = pacer.end_frame(t0, true, false);
        assert_eq!(
            done,
            Completion {
                request_callback: false,
                commit: true,
                next: Next::Nothing
            }
        );
        pacer
    }

    #[test]
    fn wakes_before_the_first_frame_do_nothing() {
        let mut pacer = Pacer::default();
        assert_eq!(pacer.wake(Instant::now()), Next::Nothing);
    }

    #[test]
    fn an_idle_window_asks_for_nothing() {
        let t0 = Instant::now();
        let mut pacer = idle(t0);
        // A frame that draws nothing and wants nothing commits nothing.
        pacer.begin_frame(t0 + ms(5), false);
        let done = pacer.end_frame(t0 + ms(5), false, false);
        assert!(!done.commit && !done.request_callback);
        assert_eq!(done.next, Next::Nothing);
    }

    #[test]
    fn counts_frames_of_an_idle_window() {
        // Three seconds of an idle window driven by whatever the pacer asks
        // for: after its first frame, no callbacks and no commits.
        let t0 = Instant::now();
        let mut pacer = idle(t0);
        let (mut callbacks, mut commits) = (0, 0);
        let mut now = t0;
        while now < t0 + Duration::from_secs(3) {
            now += REFRESH;
            // No callback was asked for, so none comes, and no timer runs.
            if pacer.callback_since.is_some() {
                callbacks += 1;
                pacer.begin_frame(now, true);
                let done = pacer.end_frame(now, false, false);
                commits += done.commit as u32;
            }
        }
        assert_eq!((callbacks, commits), (0, 0));
    }

    #[test]
    fn a_wake_after_a_while_draws_at_once() {
        let t0 = Instant::now();
        let mut pacer = idle(t0);
        let now = t0 + Duration::from_secs(2);
        assert_eq!(pacer.wake(now), Next::Schedule(Duration::ZERO, 1));
        // Woken again before the timer: one timer.
        assert_eq!(pacer.wake(now), Next::Nothing);
        assert_eq!(pacer.fire(1, now, REFRESH), Fire::Draw);
    }

    /// A window being resized: its new size never goes with its old picture.
    #[test]
    fn a_configure_soon_after_a_frame_is_drawn_at_once() {
        let t0 = Instant::now();
        let mut pacer = idle(t0);
        let now = t0 + ms(4);
        pacer.want_commit();
        assert_eq!(pacer.wake(now), Next::Schedule(Duration::ZERO, 1));
        assert_eq!(pacer.fire(1, now, REFRESH), Fire::Draw);
        pacer.begin_frame(now, false);
        assert!(pacer.end_frame(now, true, false).commit);
        // That took it up: what comes next is paced as ever.
        assert_eq!(pacer.wake(now + ms(1)), Next::Schedule(Duration::ZERO, 2));
        assert_eq!(pacer.fire(2, now + ms(1), REFRESH), Fire::RequestCallback);
    }

    #[test]
    fn a_wake_soon_after_a_frame_waits_for_a_callback() {
        let t0 = Instant::now();
        let mut pacer = idle(t0);
        let now = t0 + ms(4);
        assert_eq!(pacer.wake(now), Next::Schedule(Duration::ZERO, 1));
        assert_eq!(pacer.fire(1, now, REFRESH), Fire::RequestCallback);
        // Further wakes wait for it.
        assert_eq!(
            pacer.wake(now + ms(1)),
            Next::Schedule(FRAMES_WITHHELD - ms(1), 2)
        );
        // It comes; the frame draws and wants nothing more.
        pacer.begin_frame(now + ms(12), true);
        let done = pacer.end_frame(now + ms(12), true, false);
        assert!(done.commit && !done.request_callback);
        // The timer set meanwhile is stale: the frame covered it.
        assert_eq!(pacer.fire(2, now + FRAMES_WITHHELD, REFRESH), Fire::Nothing);
        assert_eq!(pacer.callback_since, None);
    }

    #[test]
    fn live_frames_request_once_and_a_late_picture_can_use_an_empty_beat() {
        let t = Instant::now();
        let mut pacer = Pacer::default();
        pacer.begin_frame(t, false);
        pacer.stream_frame();
        let done = pacer.end_frame(t, true, false);
        assert!(done.request_callback && done.commit);
        assert_eq!(done.next, Next::Nothing);
        let Next::Schedule(_, timer) = pacer.wake(t + ms(10)) else {
            panic!()
        };
        pacer.begin_frame(t + ms(11), true);
        pacer.stream_frame();
        assert!(pacer.end_frame(t + ms(11), true, false).request_callback);
        pacer.begin_frame(t + ms(22), true);
        let empty = pacer.end_frame(t + ms(22), false, false);
        assert!(!empty.commit && !empty.request_callback);
        assert_eq!(empty.next, Next::Nothing);
        let now = t + ms(23);
        assert_eq!(pacer.fire(timer, now, ms(11)), Fire::Nothing);
        let Next::Schedule(Duration::ZERO, timer) = pacer.wake(now) else {
            panic!()
        };
        assert_eq!(pacer.fire(timer, now, ms(11)), Fire::Draw);
    }

    #[test]
    fn animations_ask_for_every_frame() {
        let t0 = Instant::now();
        let mut pacer = idle(t0);
        let mut now = t0 + ms(100);
        assert_eq!(pacer.wake(now), Next::Schedule(Duration::ZERO, 1));
        assert_eq!(pacer.fire(1, now, REFRESH), Fire::Draw);
        pacer.begin_frame(now, false);
        // Wakes while drawing are left to the frame's end.
        assert_eq!(pacer.wake(now), Next::Nothing);
        let done = pacer.end_frame(now, true, true);
        assert!(done.commit && done.request_callback);
        for _ in 0..10 {
            now += REFRESH;
            pacer.begin_frame(now, true);
            let done = pacer.end_frame(now, true, true);
            assert!(done.commit && done.request_callback);
            assert_eq!(done.next, Next::Nothing);
        }
        // It settles: the last frame asks for nothing.
        now += REFRESH;
        pacer.begin_frame(now, true);
        let done = pacer.end_frame(now, true, false);
        assert!(!done.request_callback);
        assert_eq!(pacer.callback_since, None);
    }

    #[test]
    fn withheld_callbacks_draw_on_a_timer() {
        let t0 = Instant::now();
        let mut pacer = idle(t0);
        // An animation asks for a callback the compositor holds back.
        pacer.begin_frame(t0 + ms(1), false);
        let done = pacer.end_frame(t0 + ms(1), true, true);
        assert!(done.request_callback);
        let since = t0 + ms(1);
        // The window wants drawing: the timer waits out FRAMES_WITHHELD.
        let now = since + ms(10);
        assert_eq!(pacer.wake(now), Next::Schedule(FRAMES_WITHHELD - ms(10), 1));
        let now = since + FRAMES_WITHHELD;
        assert_eq!(pacer.fire(1, now, REFRESH), Fire::Draw);
        pacer.begin_frame(now, false);
        // Still animating: the next comes a withheld frame later, with no
        // new callback asked for.
        let done = pacer.end_frame(now, true, true);
        assert!(done.commit && !done.request_callback);
        assert_eq!(done.next, Next::Schedule(WITHHELD_FRAME, 2));
        assert_eq!(pacer.fire(2, now + WITHHELD_FRAME, REFRESH), Fire::Draw);
    }

    #[test]
    fn a_suspended_window_draws_nothing_until_it_shows() {
        let t0 = Instant::now();
        let mut pacer = idle(t0);
        // Animating when it's suspended, a callback asked for.
        pacer.begin_frame(t0 + ms(1), false);
        assert!(pacer.end_frame(t0 + ms(1), true, true).request_callback);
        assert_eq!(pacer.set_suspended(true, t0 + ms(2)), Next::Nothing);
        // No withheld frames, however long the callback waits.
        assert_eq!(pacer.wake(t0 + Duration::from_secs(1)), Next::Nothing);
        // Shown again, it draws at once.
        let now = t0 + Duration::from_secs(2);
        assert_eq!(
            pacer.set_suspended(false, now),
            Next::Schedule(Duration::ZERO, 1)
        );
        assert_eq!(pacer.fire(1, now, REFRESH), Fire::Draw);
        // A timer from before the suspension that fires during it does
        // nothing, and isn't lost.
        pacer.begin_frame(now, false);
        assert!(pacer.end_frame(now, true, true).request_callback);
        let Next::Schedule(_, timer) = pacer.wake(now + ms(1)) else {
            panic!("no timer");
        };
        pacer.set_suspended(true, now + ms(2));
        assert_eq!(pacer.fire(timer, now + ms(60), REFRESH), Fire::Nothing);
        assert!(matches!(
            pacer.set_suspended(false, now + ms(90)),
            Next::Schedule(..)
        ));
    }

    #[test]
    fn an_acknowledged_configure_commits_once() {
        let t0 = Instant::now();
        let mut pacer = idle(t0);
        pacer.want_commit();
        pacer.begin_frame(t0 + ms(30), false);
        assert!(pacer.end_frame(t0 + ms(30), false, false).commit);
        pacer.begin_frame(t0 + ms(60), false);
        assert!(!pacer.end_frame(t0 + ms(60), false, false).commit);
    }
}
