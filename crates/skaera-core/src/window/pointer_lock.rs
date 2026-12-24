//! A window holding the pointer, for a game that looks around with it, and
//! keeping the screen on.

use super::Window;
use crate::{App, Pixels, Point, PointerLockEvent};

type Handler = Box<dyn FnMut(&PointerLockEvent, &mut Window, &mut App)>;

/// The hold a window asked for.
#[derive(Default)]
pub(super) struct PointerLock {
    /// What hears of it, taken while it's called.
    handler: Option<Handler>,
    state: Hold,
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Hold {
    #[default]
    Free,
    /// Asked for: the desktop holds it once the window has the keyboard and
    /// the pointer is over it.
    Asked,
    Held,
}

impl Window {
    /// Holds the pointer where it is and hides it, telling `heard` how far
    /// it's moved instead ([`PointerLockEvent::Moved`]), with no edge to stop
    /// at. Its buttons and wheel are heard as ever. It's held from
    /// [`PointerLockEvent::Locked`], until [`Window::unlock_pointer`], or the
    /// desktop lets it go: [`PointerLockEvent::Unlocked`], as when another
    /// window takes the keyboard. Ask again then to hold it again.
    ///
    /// Asked again meanwhile, only what hears it changes. False, and `heard`
    /// never called, where the desktop can't hold it.
    pub fn lock_pointer(
        &mut self,
        heard: impl FnMut(&PointerLockEvent, &mut Window, &mut App) + 'static,
    ) -> bool {
        if !self.platform_window.lock_pointer() {
            return false;
        }
        self.pointer_lock.handler = Some(Box::new(heard));
        if self.pointer_lock.state == Hold::Free {
            self.pointer_lock.state = Hold::Asked;
        }
        true
    }

    /// Lets go of the pointer, or of having asked for it. It comes back at
    /// `to` in the window (the middle, as a game opens its inventory), or
    /// where it was held. What heard of it isn't told.
    pub fn unlock_pointer(&mut self, to: Option<Point<Pixels>>, cx: &mut App) {
        if self.pointer_lock.state == Hold::Free {
            return;
        }
        self.pointer_lock = PointerLock::default();
        self.platform_window.unlock_pointer(to);
        self.reset_cursor_style(cx);
    }

    /// Whether the pointer is held now.
    pub fn pointer_locked(&self) -> bool {
        self.pointer_lock.state == Hold::Held
    }

    /// Keeps the screen from dimming, blanking and locking while the window
    /// shows (a game or film playing), until it's called with false. Whether
    /// the desktop can.
    pub fn keep_screen_on(&self, on: bool) -> bool {
        self.platform_window.keep_screen_on(on)
    }

    /// Tells the app what the desktop says of the pointer it holds.
    pub(super) fn hear_pointer_lock(&mut self, event: PointerLockEvent, cx: &mut App) {
        let hold = &mut self.pointer_lock;
        match event {
            _ if hold.state == Hold::Free => return,
            PointerLockEvent::Locked => hold.state = Hold::Held,
            PointerLockEvent::Unlocked => hold.state = Hold::Free,
            PointerLockEvent::Moved { .. } if hold.state != Hold::Held => return,
            PointerLockEvent::Moved { .. } => {}
        }
        let Some(mut handler) = hold.handler.take() else {
            return;
        };
        if !matches!(event, PointerLockEvent::Moved { .. }) {
            self.reset_cursor_style(cx);
        }
        handler(&event, self, cx);
        // Unless it let go, or asked again with another.
        let hold = &mut self.pointer_lock;
        if hold.state != Hold::Free && hold.handler.is_none() {
            hold.handler = Some(handler);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        self as skaera, Context, CursorStyle, IntoElement, Pixels, Point, PointerLockEvent, Render,
        Styled, TestAppContext, VisualTestContext, Window, div, point, px,
    };
    use std::cell::RefCell;
    use std::rc::Rc;

    struct Game;

    impl Render for Game {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full()
        }
    }

    type Heard = Rc<RefCell<Vec<PointerLockEvent>>>;

    fn moved(x: f32) -> PointerLockEvent {
        PointerLockEvent::Moved {
            by: point(px(x), px(0.)),
            raw: point(px(x / 2.), px(0.)),
        }
    }

    fn lock(heard: &Heard, cx: &mut VisualTestContext) {
        let heard = heard.clone();
        assert!(cx.update(|window, _| {
            window.lock_pointer(move |event, _, _| heard.borrow_mut().push(*event))
        }));
    }

    #[skaera::test]
    fn a_held_pointer_is_hidden_and_says_how_far_it_moves(cx: &mut TestAppContext) {
        let (_, cx) = cx.add_window_view(|_, _| Game);
        cx.simulate_window_hover(true);
        let heard = Heard::default();
        lock(&heard, cx);
        // Not before it's held.
        cx.simulate_pointer_lock(moved(9.));
        assert!(heard.borrow().is_empty());
        assert!(!cx.update(|window, _| window.pointer_locked()));
        cx.simulate_pointer_lock(PointerLockEvent::Locked);
        cx.simulate_pointer_lock(moved(4000.));
        assert_eq!(*heard.borrow(), [PointerLockEvent::Locked, moved(4000.)]);
        assert_eq!(cx.cursor_style(), CursorStyle::None);
        // Let go in the middle, with the pointer seen again.
        let middle: Point<Pixels> = point(px(300.), px(200.));
        cx.update(|window, cx| window.unlock_pointer(Some(middle), cx));
        assert_eq!(cx.pointer_lock(), (false, Some(middle)));
        assert_eq!(cx.cursor_style(), CursorStyle::Arrow);
        cx.simulate_pointer_lock(moved(1.));
        assert_eq!(heard.borrow().len(), 2);
    }

    #[skaera::test]
    fn a_pointer_the_desktop_lets_go_is_held_again_when_asked(cx: &mut TestAppContext) {
        let (_, cx) = cx.add_window_view(|_, _| Game);
        cx.simulate_window_hover(true);
        let heard = Heard::default();
        lock(&heard, cx);
        cx.simulate_pointer_lock(PointerLockEvent::Locked);
        cx.simulate_pointer_lock(PointerLockEvent::Unlocked);
        assert_eq!(heard.borrow().last(), Some(&PointerLockEvent::Unlocked));
        assert!(!cx.update(|window, _| window.pointer_locked()));
        assert_eq!(cx.cursor_style(), CursorStyle::Arrow);
        cx.simulate_pointer_lock(moved(1.));
        assert_eq!(heard.borrow().len(), 2);
        lock(&heard, cx);
        assert!(cx.pointer_lock().0);
        cx.simulate_pointer_lock(PointerLockEvent::Locked);
        assert!(cx.update(|window, _| window.pointer_locked()));
    }

    /// What hears it may let go, or ask again, as it's told.
    #[skaera::test]
    fn what_hears_it_can_let_go(cx: &mut TestAppContext) {
        let (_, cx) = cx.add_window_view(|_, _| Game);
        let heard = Heard::default();
        let told = heard.clone();
        cx.update(|window, _| {
            window.lock_pointer(move |event, window, cx| {
                told.borrow_mut().push(*event);
                if matches!(event, PointerLockEvent::Moved { .. }) {
                    window.unlock_pointer(None, cx);
                }
            })
        });
        cx.simulate_pointer_lock(PointerLockEvent::Locked);
        cx.simulate_pointer_lock(moved(1.));
        cx.simulate_pointer_lock(moved(1.));
        assert_eq!(heard.borrow().len(), 2);
        assert!(!cx.pointer_lock().0);
    }

    #[skaera::test]
    fn the_screen_is_kept_on_until_told(cx: &mut TestAppContext) {
        let (_, cx) = cx.add_window_view(|_, _| Game);
        assert!(!cx.keeps_screen_on());
        assert!(cx.update(|window, _| window.keep_screen_on(true)));
        assert!(cx.keeps_screen_on());
        cx.update(|window, _| window.keep_screen_on(false));
        assert!(!cx.keeps_screen_on());
    }

    #[test]
    fn a_file_type_matches_capitals_too() {
        use crate::FileType;
        assert_eq!(FileType::new("Mods", ["jar"]).patterns(), ["*.[jJ][aA][rR]"]);
        assert_eq!(
            FileType::new("Music", [".mp3", "ogg"]).patterns(),
            ["*.[mM][pP]3", "*.[oO][gG][gG]"]
        );
        assert_eq!(FileType::any("All files").patterns(), ["*"]);
    }
}
