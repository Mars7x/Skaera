//! A window: a `UIWindow` over the whole screen, whose view's own layer is a
//! `CAMetalLayer` for `skaera-render` to draw in.
//!
//! Frames come from a `CADisplayLink`, which stands still while there's nothing
//! to draw. UIKit lays views out in the middle of calls into it, when the app
//! may be busy, so a new size or appearance only starts the link, and is seen
//! to at its next frame.
//!
//! The app is laid out in the part of the screen that's clear of the camera, the
//! home bar and the keyboard, and takes that to be the window. Its backgrounds
//! are drawn on to the screen's edges (`Scene::spread`).
//!
//! What moves is drawn for the display's own beat, and a slow frame holds it back
//! rather than skip it on (`skaera_core::clock::frame_time`), as on Linux.
//!
//! In the background the GPU may not be used at all: nothing is drawn there,
//! and the frame that comes with the app's return is drawn whether anything
//! changed or not.

use crate::haptics::Haptics;
use crate::platform::{IosPlatform, keep_screen_on};
use crate::typing::TypingView;
use crate::uikit::{UIResponder, UIView, appearance_of};
use anyhow::Result;
use objc2::rc::{Allocated, Retained};
use objc2::encode::{Encode, Encoding};
use objc2::runtime::{AnyClass, AnyObject, NSObject, Sel};
use objc2::{ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, class, define_class, msg_send, sel};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{NSArray, NSRunLoop, NSRunLoopCommonModes};
use objc2_quartz_core::{
    CACurrentMediaTime, CADisplayLink, CAFrameRateRange, CALayer, CAMetalLayer,
};
use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, RawWindowHandle, UiKitWindowHandle,
    WindowHandle,
};
use skaera_core::clock::{self, Beat};
use skaera_core::platform::keyboard_top::{Ahead, KeyboardTop, LaidOut};
use skaera_core::platform::touch::{self, Gesture, Touch};
use skaera_core::platform::{
    DispatchEventResult, KeyboardSlide, Platform as _, PlatformAtlas, PlatformDisplay, PlatformInputHandler,
    PlatformWindow, RequestFrameOptions, Scene,
};
use skaera_core::{
    AnyWindowHandle, Bounds, Capslock, GpuSpecs, Haptic, Modifiers, Pixels, PlatformInput,
    Point, ScrollDelta, ScrollWheelEvent, Size, TouchPhase, WindowAppearance,
    WindowBackgroundAppearance, WindowBounds, WindowControlArea, WindowControls, point, px, size,
};
use skaera_render::{BladeContext, BladeRenderer, BladeSurfaceConfig, gpu};
use std::cell::{Cell, RefCell};
use std::ptr::NonNull;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::{Duration, Instant};

type Callback<F> = RefCell<Option<Box<F>>>;

#[derive(Default)]
struct Callbacks {
    request_frame: Callback<dyn FnMut(RequestFrameOptions)>,
    input: Callback<dyn FnMut(PlatformInput) -> DispatchEventResult>,
    active: Callback<dyn FnMut(bool)>,
    resize: Callback<dyn FnMut(Size<Pixels>, f32)>,
    appearance: Callback<dyn FnMut()>,
}

/// Calls what the app gave for something, if it's there and isn't what's
/// calling.
fn call<F: ?Sized, R>(callback: &Callback<F>, with: impl FnOnce(&mut F) -> R) -> Option<R> {
    let mut taken = callback.borrow_mut().take()?;
    let result = with(&mut taken);
    *callback.borrow_mut() = Some(taken);
    Some(result)
}

/// The fingers on the screen.
#[derive(Default)]
struct Fingers {
    touch: Touch,
    /// Each one's `UITouch`, the same object until it lifts, with the number
    /// `touch` knows it by.
    down: Vec<(*const AnyObject, i32)>,
    next: i32,
}

pub struct WindowInner {
    handle: AnyWindowHandle,
    platform: Rc<IosPlatform>,
    window: Retained<AnyObject>,
    view: Retained<SkaeraView>,
    typing: Retained<TypingView>,
    keyboard: Keyboard,
    link: Retained<CADisplayLink>,
    renderer: RefCell<BladeRenderer>,
    callbacks: Callbacks,
    input_handler: RefCell<Option<PlatformInputHandler>>,
    haptics: Haptics,
    /// The whole view's size, and the part of it the app has.
    place: Cell<Place>,
    scale: Cell<f32>,
    appearance: Cell<WindowAppearance>,
    active: Cell<bool>,
    background: Cell<bool>,
    /// The next frame is shown even if nothing in it changed.
    present: Cell<bool>,
    /// The last frame was kept off the screen ([`WindowInner::keeps_off`]).
    kept_off: Cell<bool>,
    keyboard_requested: Cell<Option<Instant>>,
    /// How long the display shows a frame for, and the times they were drawn for.
    refresh: Duration,
    beat: Cell<Beat>,
    /// The last frame asked for another, as something was moving.
    following: Cell<bool>,
    early_frame: Cell<bool>,
    /// When something last moved.
    moved: Cell<Instant>,
    pointer: Cell<Point<Pixels>>,
    fingers: RefCell<Fingers>,
}

impl WindowInner {
    /// UIKit's own window, for what iOS shows over it.
    pub fn ui_window(&self) -> Retained<AnyObject> {
        self.window.clone()
    }

    pub fn handle(&self) -> AnyWindowHandle {
        self.handle
    }

    pub fn is_active(&self) -> bool {
        self.active.get()
    }

    /// Puts the window in `scene`, in front.
    pub fn show_in(&self, scene: &AnyObject) {
        // SAFETY: the methods' own types.
        unsafe {
            let _: () = msg_send![&*self.window, setWindowScene: scene];
            let _: () = msg_send![&*self.window, makeKeyAndVisible];
        }
        self.wake();
    }

    pub fn set_active(&self, active: bool) {
        if self.active.replace(active) != active {
            call(&self.callbacks.active, |callback| callback(active));
        }
    }

    pub fn set_background(&self, background: bool) {
        self.background.set(background);
        if background {
            self.link.setPaused(true);
            // iOS ends an app whose GPU still works for it in the background.
            self.renderer.borrow().finish();
        } else {
            self.present.set(true);
            self.wake();
        }
    }

    /// Has the next frame drawn.
    fn wake(&self) {
        if !self.background.get() {
            self.link.setPaused(false);
        }
    }

    /// Does `act`, and draws what comes of it as soon as that's over. The display link
    /// stands still while nothing changes, and once it's let go its first frame is one
    /// or two later.
    pub fn at_once<R>(&self, act: impl FnOnce() -> R) -> R {
        let still = self.link.isPaused();
        let result = act();
        if still {
            self.request_early_frame();
        }
        result
    }

    /// While the display link is still awake after motion, a key would
    /// otherwise wait a full beat even though nothing is animating.
    pub fn edited(&self) {
        self.keyboard_requested.set(None);
        if !self.following.get() && !self.keyboard.moving.get() {
            self.request_early_frame();
        }
    }

    fn request_early_frame(&self) {
        if self.link.isPaused() || self.early_frame.replace(true) {
            return;
        }
        let window = self.view.ivars().window.borrow().clone();
        self.platform
            .foreground()
            .spawn(async move {
                if let Some(window) = window.upgrade()
                    && window.early_frame.take()
                    && !window.link.isPaused()
                {
                    window.frame();
                }
            })
            .detach();
    }

    /// The display is ready for a frame.
    fn frame(&self) {
        self.early_frame.set(false);
        if self.background.get() {
            return;
        }
        let moving = self.look_again();
        self.keyboard.moving.set(moving);
        // Keep the display link running, but don't advance an opening
        // animation for a frame or two before UIKit is ready to move.
        if skaera_core::platform::keyboard_top::waiting_for_slide(
            self.keyboard_requested.get(), Instant::now(), moving, self.following.get(),
        ) {
            self.wake();
            return;
        }
        self.keyboard_requested.set(None);
        let options = RequestFrameOptions {
            require_presentation: self.present.take(),
        };
        let mut beat = self.beat.get();
        let at = clock::frame_time(&mut beat, Instant::now(), self.refresh, self.following.get());
        self.beat.set(beat);
        clock::during_frame(at, || {
            call(&self.callbacks.request_frame, |callback| callback(options))
        });
        self.typing.follow();
        // Now with the keyboard on its way.
        if self.kept_off.get() {
            self.present.set(true);
            self.wake();
        }
    }

    /// Whether the frame just drawn stays off the screen: a field in it has the focus, for which
    /// the keyboard is asked as soon as it's over. That takes iOS a few frames, in which
    /// nothing else is done. What opens along with the field, such as a search or a sheet, would
    /// show its first step and stand still. It sets off once the keyboard does instead, as
    /// motion's time is held meanwhile ([`clock::frame_time`]). Only skip one draw.
    fn keeps_off(&self) -> bool {
        let keeps = !self.kept_off.get()
            && self.input_handler.borrow().is_some()
            && self.typing.brings_keyboard();
        if keeps {
            self.keyboard_requested.set(Some(Instant::now()));
        }
        self.kept_off.set(keeps);
        keeps
    }

    /// Takes a new size or appearance, if there is one. Whether the keyboard is
    /// on its way in or out, for the next frame to look again.
    fn look_again(&self) -> bool {
        let slid = self.keyboard.slide.get().is_some();
        let ahead = self.link.targetTimestamp() - CACurrentMediaTime();
        let ahead = Duration::try_from_secs_f64(ahead).unwrap_or_default();
        let (place, scale, moving) = measure(&self.view, &self.keyboard, ahead);
        let (before, scale_before) = (self.place.replace(place), self.scale.replace(scale));
        if (place.whole, scale) != (before.whole, scale_before) {
            self.view.set_content_scale(scale);
            let pixels = place.whole.to_device_pixels(scale);
            self.renderer.borrow_mut().update_drawable_size(pixels);
        }
        // As a slide begins or ends it's drawn again, for what moves with it.
        let slides = self.keyboard.slide.get().is_some();
        if (place, scale, slides) != (before, scale_before, slid) {
            self.present.set(true);
            call(&self.callbacks.resize, |callback| callback(place.clear.size, scale));
        }
        let appearance = appearance_of(&self.view);
        if self.appearance.replace(appearance) != appearance {
            call(&self.callbacks.appearance, |callback| callback());
        }
        moving
    }

    /// Where on the screen the app's own corner is.
    pub fn origin(&self) -> Point<Pixels> {
        self.place.get().clear.origin
    }

    /// Asks the field with the focus, if there's one.
    pub fn with_typing<R>(&self, ask: impl FnOnce(&mut PlatformInputHandler) -> R) -> Option<R> {
        let mut handler = self.input_handler.borrow_mut().take()?;
        let answer = ask(&mut handler);
        self.input_handler.borrow_mut().get_or_insert(handler);
        Some(answer)
    }

    /// Gives the app `input`, and says what came of it.
    pub fn input(&self, input: PlatformInput) -> DispatchEventResult {
        if let PlatformInput::MouseMove(event) = &input {
            self.pointer.set(event.position);
        }
        call(&self.callbacks.input, |callback| callback(input)).unwrap_or_default()
    }

    /// Gives the app what a finger did, and tells the finger what came of it.
    fn act(&self, gesture: Option<Gesture>) {
        let Some(gesture) = gesture else {
            return;
        };
        self.at_once(|| {
            if let Gesture::Click { position, .. } = gesture {
                self.typing.tapped(position);
            }
            let taken = touch::give(gesture, Modifiers::default(), |input| self.input(input));
            self.fingers.borrow_mut().touch.answered(gesture, taken);
            if let Gesture::Click { .. } = gesture {
                self.wake();
            }
        });
    }

    /// Where a finger is scrolling from, with nothing scrolled.
    fn scroll(&self, position: Point<Pixels>, touch_phase: TouchPhase) -> bool {
        self.input(PlatformInput::ScrollWheel(ScrollWheelEvent {
            position,
            delta: ScrollDelta::Pixels(Point::default()),
            modifiers: Modifiers::default(),
            touch_phase,
        }))
        .default_prevented
    }

    /// Reads the finger again in a while, if it's still there.
    fn act_after(self: &Rc<Self>, wait: Duration, read: fn(&mut Touch, Instant) -> Option<Gesture>) {
        let this = Rc::downgrade(self);
        let background = self.platform.background().clone();
        let (began, timer) = (Instant::now(), background.timer(wait));
        self.platform
            .foreground()
            .spawn(async move {
                timer.await;
                // The app was busy, such as with a keyboard coming up. The finger may have
                // lifted meanwhile: that's heard of first, or a tap would be a hold.
                if began.elapsed() > wait + LATE {
                    background.timer(LATE).await;
                }
                if let Some(this) = this.upgrade() {
                    let gesture = read(&mut this.fingers.borrow_mut().touch, Instant::now());
                    this.act(gesture);
                }
            })
            .detach();
    }

    fn finger_down(
        self: &Rc<Self>,
        finger: *const AnyObject,
        position: Point<Pixels>,
        when: Instant,
    ) {
        let mut fingers = self.fingers.borrow_mut();
        let id = fingers.next;
        fingers.next = id.wrapping_add(1);
        fingers.down.push((finger, id));
        if fingers.touch.down(id, position, when) {
            drop(fingers);
            self.haptics.wake();
            self.act_after(touch::REST, Touch::rest);
            self.act_after(touch::HOLD, Touch::hold);
            self.act_after(touch::LONG_PRESS, Touch::long_press);
            // Said first, so what's still moving stops under it; what stopped
            // takes the touch for itself, and it's no tap.
            if self.scroll(position, TouchPhase::Started) {
                self.fingers.borrow_mut().touch.caught();
            } else {
                self.act(Some(Gesture::Touch { position }));
            }
            return;
        }
        let gesture = fingers.touch.second(id, position);
        drop(fingers);
        if gesture.is_none() {
            return;
        }
        self.act(gesture);
        // What the first was scrolling is let go, and stops.
        let from = self.fingers.borrow().touch.scrolled_from();
        if let Some(position) = from {
            self.scroll(position, TouchPhase::Ended);
            self.scroll(position, TouchPhase::Started);
        }
    }

    fn finger_moved(&self, finger: *const AnyObject, position: Point<Pixels>) {
        let mut fingers = self.fingers.borrow_mut();
        let known = fingers.down.iter().find(|(down, _)| *down == finger);
        let gesture = known.copied().and_then(|(_, id)| fingers.touch.motion(id, position));
        drop(fingers);
        self.act(gesture);
    }

    fn finger_up(&self, finger: *const AnyObject, when: Instant) {
        let mut fingers = self.fingers.borrow_mut();
        let Some(at) = fingers.down.iter().position(|(down, _)| *down == finger) else {
            return;
        };
        let (_, id) = fingers.down.swap_remove(at);
        let gesture = fingers.touch.up(id, when);
        drop(fingers);
        self.act(gesture);
    }

    /// iOS took the touches for itself: a swipe up to leave, a call.
    fn fingers_taken(&self) {
        let mut fingers = self.fingers.borrow_mut();
        fingers.down.clear();
        let gesture = fingers.touch.cancel();
        drop(fingers);
        self.act(gesture);
    }
}

/// How late a timer comes only where the app was busy, and how long that then waits for
/// the touches there were meanwhile.
const LATE: Duration = Duration::from_millis(30);

/// How long the display link goes on once nothing moves. One movement often follows another, and
/// let go again, the link's first frame is one or two late. Nothing is drawn meanwhile.
const READY: Duration = Duration::from_millis(150);

/// Where the app is on the screen.
#[derive(Clone, Copy, PartialEq)]
struct Place {
    /// The whole view's size.
    whole: Size<Pixels>,
    /// The part of it that's clear of the camera, home bar and keyboard.
    clear: Bounds<Pixels>,
}

/// Follows the keyboard: a view of no size, its top held to the keyboard's by
/// UIKit, or to the home bar's with the keyboard away. It moves as the keyboard
/// does, in step with it.
struct Keyboard {
    marker: Retained<AnyObject>,
    /// Whether it's on its way in or out.
    moving: Cell<bool>,
    /// Where the app has it.
    shown: Cell<KeyboardTop>,
    ahead: Cell<Ahead>,
    laid_out: Cell<LaidOut>,
    /// Whether the window's to be laid out once for a whole slide, and what the keyboard
    /// keeps on its way then.
    once: Cell<bool>,
    slide: KeyboardSlide,
}

impl Keyboard {
    fn of(view: &UIView) -> Self {
        // SAFETY: the methods' own types.
        let marker = unsafe {
            let marker: Retained<AnyObject> = msg_send![class!(UIView), new];
            let _: () = msg_send![&*marker, setTranslatesAutoresizingMaskIntoConstraints: false];
            let _: () = msg_send![view, addSubview: &*marker];
            let guide: Retained<AnyObject> = msg_send![view, keyboardLayoutGuide];
            let hold = |constraint: Retained<AnyObject>| {
                let _: () = msg_send![&*constraint, setActive: true];
            };
            let anchor = |of: &AnyObject, side: Sel| -> Retained<AnyObject> {
                msg_send![of, performSelector: side]
            };
            let (top, left) = (sel!(topAnchor), sel!(leftAnchor));
            let to = anchor(&guide, top);
            hold(msg_send![&*anchor(&marker, top), constraintEqualToAnchor: &*to]);
            let to = anchor(view, left);
            hold(msg_send![&*anchor(&marker, left), constraintEqualToAnchor: &*to]);
            for side in [sel!(widthAnchor), sel!(heightAnchor)] {
                hold(msg_send![&*anchor(&marker, side), constraintEqualToConstant: 0f64]);
            }
            marker
        };
        Keyboard {
            marker,
            moving: Cell::new(false),
            shown: Cell::default(),
            ahead: Cell::default(),
            laid_out: Cell::default(),
            once: Cell::new(false),
            slide: Rc::default(),
        }
    }

    /// Where its top is on the screen `ahead` of now, where it's to end up, and whether it's
    /// moving.
    fn top(&self, ahead: Duration) -> (f64, f64, bool) {
        let (at, to, moving) = self.top_now();
        let mut guess = self.ahead.get();
        let at = match moving {
            true => guess.at(at as f32, to as f32, Instant::now(), ahead).into(),
            false => {
                guess.rest();
                at
            }
        };
        self.ahead.set(guess);
        (at, to, moving)
    }

    fn top_now(&self) -> (f64, f64, bool) {
        // SAFETY: the methods' own types.
        unsafe {
            let layer: Retained<CALayer> = msg_send![&*self.marker, layer];
            let settled: CGRect = msg_send![&*layer, frame];
            // As it is on the screen, partway through its movement.
            let moving: Option<Retained<NSArray<AnyObject>>> = msg_send![&*layer, animationKeys];
            let shown: Option<Retained<CALayer>> = msg_send![&*layer, presentationLayer];
            match (moving, shown) {
                (Some(keys), Some(shown)) if !keys.is_empty() => {
                    let shown: CGRect = msg_send![&*shown, frame];
                    (shown.origin.y, settled.origin.y, true)
                }
                _ => (settled.origin.y, settled.origin.y, false),
            }
        }
    }
}

/// `UIEdgeInsets`.
#[repr(C)]
struct Insets {
    top: f64,
    left: f64,
    bottom: f64,
    right: f64,
}

// SAFETY: it's laid out as UIKit's is, and called what it's called.
unsafe impl Encode for Insets {
    const ENCODING: Encoding = Encoding::Struct(
        "UIEdgeInsets",
        &[f64::ENCODING, f64::ENCODING, f64::ENCODING, f64::ENCODING],
    );
}

thread_local! {
    /// As [`measure`] last found it. UIKit is all on one thread.
    static LARGER: Cell<f64> = const { Cell::new(1.) };
}

/// How many of iOS's points one of the app's is. A phone is held further off than the app's
/// points are made for: iOS's own words are 17 of its points high, and its buttons 44, where
/// the app's are 14 and 36. So all of it is drawn larger, in its own proportions.
pub fn larger() -> f64 {
    LARGER.get()
}

/// The same for a view of `size`: by as much as leaves the narrowest window an app is made
/// for. Lying on its side a phone has little height, and none to give up.
fn larger_in(size: CGSize) -> f64 {
    /// The narrowest window an app is made for (docs/hig.md).
    const NARROWEST: f64 = 360.;
    const LOWEST: f64 = 480.;
    const MOST: f64 = 1.15;
    (size.width / NARROWEST).min(size.height / LOWEST).clamp(1., MOST)
}

/// One of iOS's places, in the app's points.
pub fn from_ios(at: CGPoint) -> Point<Pixels> {
    point(px((at.x / larger()) as f32), px((at.y / larger()) as f32))
}

/// Where the app goes in the view, how many of the screen's own pixels one of
/// its points is, and whether the keyboard is moving, for a frame shown `ahead` of now.
fn measure(view: &SkaeraView, keyboard: &Keyboard, ahead: Duration) -> (Place, f32, bool) {
    // SAFETY: the methods' own types.
    unsafe {
        let bounds: CGRect = msg_send![view, bounds];
        let window: Option<Retained<AnyObject>> = msg_send![view, window];
        let scale: f64 = match window {
            Some(window) => {
                let screen: Retained<AnyObject> = msg_send![&*window, screen];
                msg_send![&*screen, nativeScale]
            }
            None => msg_send![view, contentScaleFactor],
        };
        let insets: Insets = msg_send![view, safeAreaInsets];
        let (width, height) = (bounds.size.width, bounds.size.height);
        // From here on in the app's points.
        let larger = larger_in(bounds.size);
        LARGER.set(larger);
        let (width, height) = (width / larger, height / larger);
        let scale = scale * larger;
        let (inset_top, inset_bottom) = (insets.top / larger, insets.bottom / larger);
        let (inset_left, inset_right) = (insets.left / larger, insets.right / larger);
        let (said, to, sliding) = keyboard.top(ahead);
        let (said, to) = (said / larger, to / larger);
        let mut shown = keyboard.shown.get();
        let (top, moving) = shown.follow(said as f32, sliding, height as f32, Instant::now());
        keyboard.shown.set(shown);
        let foot = height - inset_bottom;
        let mut laid_out = keyboard.laid_out.get();
        let (laid, slides) =
            laid_out.follow(top, to as f32, moving, keyboard.once.get(), height as f32);
        keyboard.laid_out.set(laid_out);
        let kept = height - f64::from(top).min(foot);
        keyboard.slide.set(slides.then(|| px(kept as f32)));
        let keyboard = f64::from(laid);
        let mut bottom = foot;
        // Before it's first laid out it's at the top.
        if keyboard > inset_top {
            bottom = bottom.min(keyboard);
        }
        // On whole pixels of the screen, for words to stay sharp.
        let whole = |at: f64| px(((at * scale).round() / scale) as f32);
        let clear = Bounds::from_corners(
            point(whole(inset_left), whole(inset_top)),
            point(whole(width - inset_right), whole(bottom.max(inset_top + 1.))),
        );
        let place = Place {
            whole: size(px(width as f32), px(height as f32)),
            clear,
        };
        (place, scale as f32, moving)
    }
}

pub struct ViewState {
    /// Set once the window around it is made.
    window: RefCell<Weak<WindowInner>>,
}

define_class!(
    // SAFETY: what's overridden calls `super` where UIKit asks for it, and
    // there's no `Drop`.
    #[unsafe(super(UIView, UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SkaeraView"]
    #[ivars = ViewState]
    pub struct SkaeraView;

    impl SkaeraView {
        #[unsafe(method(layerClass))]
        fn layer_class() -> &'static AnyClass {
            CAMetalLayer::class()
        }

        #[unsafe(method(layoutSubviews))]
        fn layout_subviews(&self) {
            // SAFETY: what's overridden.
            let _: () = unsafe { msg_send![super(self), layoutSubviews] };
            self.look_again();
        }

        #[unsafe(method(safeAreaInsetsDidChange))]
        fn safe_area_changed(&self) {
            // SAFETY: what's overridden.
            let _: () = unsafe { msg_send![super(self), safeAreaInsetsDidChange] };
            self.look_again();
        }

        // Replaced in iOS 17 by a way that needs a block; it's still called.
        #[unsafe(method(traitCollectionDidChange:))]
        fn traits_changed(&self, before: Option<&AnyObject>) {
            // SAFETY: what's overridden.
            let _: () = unsafe { msg_send![super(self), traitCollectionDidChange: before] };
            self.look_again();
        }

        #[unsafe(method(frame:))]
        fn frame(&self, _link: &AnyObject) {
            if let Some(window) = self.window() {
                window.frame();
            }
        }

        #[unsafe(method(touchesBegan:withEvent:))]
        fn touches_began(&self, touches: &AnyObject, _event: Option<&AnyObject>) {
            self.each_touch(touches, |window, finger, at, when| window.finger_down(finger, at, when));
        }

        #[unsafe(method(touchesMoved:withEvent:))]
        fn touches_moved(&self, touches: &AnyObject, _event: Option<&AnyObject>) {
            self.each_touch(touches, |window, finger, at, _| window.finger_moved(finger, at));
        }

        #[unsafe(method(touchesEnded:withEvent:))]
        fn touches_ended(&self, touches: &AnyObject, _event: Option<&AnyObject>) {
            self.each_touch(touches, |window, finger, _, when| window.finger_up(finger, when));
        }

        #[unsafe(method(touchesCancelled:withEvent:))]
        fn touches_cancelled(&self, _touches: &AnyObject, _event: Option<&AnyObject>) {
            if let Some(window) = self.window() {
                window.fingers_taken();
            }
        }
    }
);

impl SkaeraView {
    fn new(main_thread: MainThreadMarker, frame: CGRect) -> Retained<Self> {
        let view = Self::alloc(main_thread).set_ivars(ViewState {
            window: RefCell::default(),
        });
        // SAFETY: the methods' own types.
        unsafe {
            let view: Retained<Self> = msg_send![super(view), initWithFrame: frame];
            let _: () = msg_send![&*view, setMultipleTouchEnabled: true];
            view
        }
    }

    fn window(&self) -> Option<Rc<WindowInner>> {
        self.ivars().window.borrow().upgrade()
    }

    /// Something may have changed, for the next frame to see to.
    fn look_again(&self) {
        if let Some(window) = self.window() {
            window.wake();
        }
    }

    fn set_content_scale(&self, scale: f32) {
        // SAFETY: the method's own types.
        let _: () = unsafe { msg_send![self, setContentScaleFactor: f64::from(scale) / larger()] };
    }

    /// Each of a set of `UITouch`es, where it is, and when that was: the app may have been
    /// busy since.
    fn each_touch(
        &self,
        touches: &AnyObject,
        act: impl Fn(&Rc<WindowInner>, *const AnyObject, Point<Pixels>, Instant),
    ) {
        let Some(window) = self.window() else {
            return;
        };
        // SAFETY: the methods' own types.
        let origin = window.origin();
        let touches: Retained<NSArray<AnyObject>> = unsafe { msg_send![touches, allObjects] };
        // Touches are timed from when the phone started.
        // SAFETY: as above.
        let (now, uptime): (_, f64) = unsafe {
            let process: Retained<AnyObject> = msg_send![class!(NSProcessInfo), processInfo];
            (Instant::now(), msg_send![&*process, systemUptime])
        };
        for touch in touches.to_vec() {
            // SAFETY: as above.
            let at: CGPoint = unsafe { msg_send![&*touch, locationInView: self] };
            let at = from_ios(at) - origin;
            // SAFETY: as above.
            let when: f64 = unsafe { msg_send![&*touch, timestamp] };
            let ago = Duration::try_from_secs_f64(uptime - when).unwrap_or_default();
            act(&window, &raw const *touch, at, now.checked_sub(ago).unwrap_or(now));
        }
    }
}

pub struct IosWindow(Rc<WindowInner>);

impl IosWindow {
    pub fn open(
        handle: AnyWindowHandle,
        platform: Rc<IosPlatform>,
        gpu: &BladeContext,
        scene: &AnyObject,
    ) -> Result<Self> {
        let main_thread = MainThreadMarker::new().expect("windows open on the main thread");
        // SAFETY: the methods' own types.
        let (window, view, typing, keyboard) = unsafe {
            let window: Allocated<AnyObject> = msg_send![class!(UIWindow), alloc];
            let window: Retained<AnyObject> = msg_send![window, initWithWindowScene: scene];
            let bounds: CGRect = msg_send![&*window, bounds];
            let view = SkaeraView::new(main_thread, bounds);
            let controller: Retained<AnyObject> = msg_send![class!(UIViewController), new];
            let _: () = msg_send![&*controller, setView: &*view];
            let _: () = msg_send![&*window, setRootViewController: &*controller];
            let typing = TypingView::over(&view, main_thread);
            let keyboard = Keyboard::of(&view);
            let _: () = msg_send![&*window, makeKeyAndVisible];
            let _: () = msg_send![&*view, layoutIfNeeded];
            (window, view, typing, keyboard)
        };
        let (place, scale, _) = measure(&view, &keyboard, Duration::ZERO);
        view.set_content_scale(scale);
        let pixels = place.whole.to_device_pixels(scale);
        let renderer = BladeRenderer::new(
            gpu,
            &ViewHandle(&view),
            BladeSurfaceConfig {
                size: gpu::Extent {
                    width: pixels.width.0.max(1) as u32,
                    height: pixels.height.0.max(1) as u32,
                    depth: 1,
                },
                transparent: false,
            },
        )?;
        let rate = platform
            .primary_display()
            .and_then(|display| display.refresh_rate())
            .unwrap_or(60.);
        // SAFETY: the view has `frame:`, and takes what the link gives it.
        let link = unsafe {
            let link = CADisplayLink::displayLinkWithTarget_selector(&view, sel!(frame:));
            // Every refresh, where iOS would give an app 60 a second.
            link.setPreferredFrameRateRange(CAFrameRateRange {
                minimum: rate.min(80.),
                maximum: rate,
                preferred: rate,
            });
            link.addToRunLoop_forMode(&NSRunLoop::mainRunLoop(), NSRunLoopCommonModes);
            link
        };
        let appearance = appearance_of(&view);
        let inner = Rc::new(WindowInner {
            handle,
            platform,
            window,
            view,
            typing,
            keyboard,
            link,
            renderer: RefCell::new(renderer),
            callbacks: Callbacks::default(),
            input_handler: RefCell::default(),
            haptics: Haptics::new(),
            place: Cell::new(place),
            scale: Cell::new(scale),
            appearance: Cell::new(appearance),
            active: Cell::new(false),
            background: Cell::new(false),
            present: Cell::new(true),
            kept_off: Cell::new(false),
            keyboard_requested: Cell::new(None),
            refresh: Duration::from_secs_f32(1. / rate),
            beat: Cell::default(),
            following: Cell::new(false),
            early_frame: Cell::new(false),
            moved: Cell::new(Instant::now()),
            pointer: Cell::default(),
            fingers: RefCell::default(),
        });
        *inner.view.ivars().window.borrow_mut() = Rc::downgrade(&inner);
        inner.typing.set_window(&inner);
        Ok(Self(inner))
    }

    pub fn inner(&self) -> &Rc<WindowInner> {
        &self.0
    }
}

impl Drop for IosWindow {
    fn drop(&mut self) {
        self.hide();
        // The link holds the view until then.
        self.0.link.invalidate();
        self.0.renderer.borrow_mut().destroy();
    }
}

struct ViewHandle<'a>(&'a SkaeraView);

impl HasWindowHandle for ViewHandle<'_> {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let handle = UiKitWindowHandle::new(NonNull::from(self.0).cast());
        // SAFETY: the view lives as long as what borrows it.
        Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::UiKit(handle)) })
    }
}

impl HasWindowHandle for IosWindow {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let handle = UiKitWindowHandle::new(NonNull::from(&*self.0.view).cast());
        // SAFETY: the window has the view for as long as it lives.
        Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::UiKit(handle)) })
    }
}

impl HasDisplayHandle for IosWindow {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Ok(DisplayHandle::uikit())
    }
}

impl PlatformWindow for IosWindow {
    fn allows_backdrop(&self) -> bool {
        // SAFETY: UIKit on its main thread. The system setting can change.
        unsafe { !crate::uikit::UIAccessibilityIsReduceTransparencyEnabled().as_bool() }
    }

    fn bounds(&self) -> Bounds<Pixels> {
        Bounds {
            origin: Point::default(),
            size: self.content_size(),
        }
    }

    fn is_maximized(&self) -> bool {
        false
    }

    fn window_bounds(&self) -> WindowBounds {
        WindowBounds::Fullscreen(self.bounds())
    }

    fn content_size(&self) -> Size<Pixels> {
        self.0.place.get().clear.size
    }

    fn kept_below(&self) -> Pixels {
        let Place { whole, clear } = self.0.place.get();
        whole.height - clear.bottom()
    }

    fn keyboard_slide(&self) -> KeyboardSlide {
        self.0.keyboard.slide.clone()
    }

    fn slide_keyboard(&self, once: bool) {
        self.0.keyboard.once.set(once);
    }

    fn hold_keyboard(&self, held: bool) {
        self.0.typing.hold(held);
    }

    fn types_on_screen(&self) -> bool {
        true
    }

    /// The window is as large as the screen lets it be.
    fn resize(&mut self, _size: Size<Pixels>) {}

    fn scale_factor(&self) -> f32 {
        self.0.scale.get()
    }

    fn appearance(&self) -> WindowAppearance {
        self.0.appearance.get()
    }

    fn display(&self) -> Option<Rc<dyn PlatformDisplay>> {
        self.0.platform.primary_display()
    }

    fn mouse_position(&self) -> Point<Pixels> {
        self.0.pointer.get()
    }

    fn modifiers(&self) -> Modifiers {
        Modifiers::default()
    }

    fn capslock(&self) -> Capslock {
        Capslock::default()
    }

    fn set_input_handler(&mut self, input_handler: PlatformInputHandler) {
        *self.0.input_handler.borrow_mut() = Some(input_handler);
    }

    fn take_input_handler(&mut self) -> Option<PlatformInputHandler> {
        self.0.input_handler.borrow_mut().take()
    }

    fn activate(&self) {
        // SAFETY: the method's own types.
        let _: () = unsafe { msg_send![&*self.0.window, makeKeyAndVisible] };
    }

    fn hide(&self) {
        self.0.link.setPaused(true);
        // SAFETY: the method's own types.
        let _: () = unsafe { msg_send![&*self.0.window, setHidden: true] };
    }

    fn is_active(&self) -> bool {
        self.0.is_active()
    }

    fn is_hovered(&self) -> bool {
        false
    }

    fn set_title(&mut self, _title: &str) {}

    fn set_background_appearance(&self, _background_appearance: WindowBackgroundAppearance) {}

    fn minimize(&self) {}

    fn zoom(&self) {}

    fn toggle_fullscreen(&self) {}

    /// It always is, so there's nothing to offer.
    fn is_fullscreen(&self) -> bool {
        true
    }

    fn window_controls(&self) -> WindowControls {
        WindowControls {
            fullscreen: false,
            maximize: false,
            minimize: false,
            window_menu: false,
        }
    }

    fn on_request_frame(&self, callback: Box<dyn FnMut(RequestFrameOptions)>) {
        *self.0.callbacks.request_frame.borrow_mut() = Some(callback);
    }

    fn on_input(&self, callback: Box<dyn FnMut(PlatformInput) -> DispatchEventResult>) {
        *self.0.callbacks.input.borrow_mut() = Some(callback);
    }

    fn on_active_status_change(&self, callback: Box<dyn FnMut(bool)>) {
        *self.0.callbacks.active.borrow_mut() = Some(callback);
    }

    fn on_hover_status_change(&self, _callback: Box<dyn FnMut(bool)>) {}

    fn keep_screen_on(&self, on: bool) -> bool {
        keep_screen_on(on)
    }

    fn haptic(&self, what: Haptic, strength: f32) {
        self.0.haptics.play(what, strength);
    }

    fn on_resize(&self, callback: Box<dyn FnMut(Size<Pixels>, f32)>) {
        *self.0.callbacks.resize.borrow_mut() = Some(callback);
    }

    fn on_moved(&self, _callback: Box<dyn FnMut()>) {}

    /// Nobody closes a window on iOS: they leave the app.
    fn on_should_close(&self, _callback: Box<dyn FnMut() -> bool>) {}

    fn on_hit_test_window_control(&self, _callback: Box<dyn FnMut() -> Option<WindowControlArea>>) {}

    fn on_close(&self, _callback: Box<dyn FnOnce()>) {}

    fn on_appearance_changed(&self, callback: Box<dyn FnMut()>) {
        *self.0.callbacks.appearance.borrow_mut() = Some(callback);
    }

    fn draw(&self, scene: &Scene) {
        if self.0.background.get() || self.0.keeps_off() {
            return;
        }
        let mut renderer = self.0.renderer.borrow_mut();
        let Place { whole, clear } = self.0.place.get();
        if clear.size == whole {
            renderer.draw(scene);
        } else {
            let scale = self.0.scale.get();
            renderer.draw(&scene.spread(clear.scale(scale), whole.scale(scale)));
        }
        if renderer.device_lost() {
            // Nothing can be drawn again, and a window that stops drawing
            // looks hung: say why and stop, as when there's no GPU at startup.
            log::error!("the GPU was lost; Skaera can't draw any more and stops");
            eprintln!("error: the GPU was lost; the app can't draw any more");
            std::process::exit(1);
        }
    }

    fn completed_frame(&self, wants_another: bool) {
        self.0.following.set(wants_another);
        if wants_another || self.0.keyboard.moving.get() {
            self.0.moved.set(Instant::now());
        }
        let idle = self.0.moved.get().elapsed() > READY;
        self.0.link.setPaused(idle || self.0.background.get());
    }

    fn redraw_waker(&self) -> Option<Rc<dyn Fn()>> {
        let window = Rc::downgrade(&self.0);
        Some(Rc::new(move || {
            if let Some(window) = window.upgrade() {
                window.wake();
            }
        }))
    }

    fn sprite_atlas(&self) -> Arc<dyn PlatformAtlas> {
        self.0.renderer.borrow().sprite_atlas().clone()
    }

    fn gpu_specs(&self) -> Option<GpuSpecs> {
        Some(self.0.renderer.borrow().gpu_specs())
    }

    fn update_ime_position(&self, _bounds: Bounds<Pixels>) {}
}
