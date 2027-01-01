//! The app: UIKit's two delegates, and what Skaera asks of the platform.
//!
//! UIKit gives the app a scene, its place on the screen, once it runs. The app
//! is only then told it has launched, so that its first window has somewhere
//! to go. iOS may take the scene away while the app is in the background, and
//! give it another when it's opened again: the windows then move to that.

use crate::dispatcher::IosDispatcher;
use crate::uikit::{
    UIApplicationDelegate, UIApplicationMain, UIResponder, UIWindowSceneDelegate, appearance_of,
    application,
};
use crate::window::{IosWindow, WindowInner, from_ios};
use anyhow::Result;
use futures::channel::oneshot;
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol};
use objc2::{ClassType, MainThreadOnly, Message, class, define_class, msg_send};
use objc2_core_foundation::{CGPoint, CGRect};
use objc2_foundation::NSString;
use skaera_core::platform::{
    CosmicTextSystem, DummyKeyboardMapper, Platform, PlatformDisplay, PlatformKeyboardLayout,
    PlatformKeyboardMapper, PlatformTextSystem, PlatformWindow, WindowParams,
};
use skaera_core::{
    AnyWindowHandle, BackgroundExecutor, Bounds, ClipboardItem, CursorStyle, DisplayId, FileType,
    ForegroundExecutor, PathPromptOptions, Pixels, WindowAppearance, WindowKind, point, px,
};
use skaera_render::BladeContext;
use std::cell::{OnceCell, RefCell};
use std::ffi::c_char;
use std::path::{Path, PathBuf};
use std::ptr::null;
use std::rc::{Rc, Weak};
use std::sync::Arc;

thread_local! {
    /// The platform that runs, for the delegates, which UIKit makes.
    static RUNNING: OnceCell<Rc<IosPlatform>> = const { OnceCell::new() };
}

fn running() -> Option<Rc<IosPlatform>> {
    RUNNING.with(|running| running.get().cloned())
}

pub struct IosPlatform {
    this: Weak<IosPlatform>,
    background_executor: BackgroundExecutor,
    foreground_executor: ForegroundExecutor,
    text_system: Arc<dyn PlatformTextSystem>,
    gpu: BladeContext,
    launched: RefCell<Option<Box<dyn FnOnce()>>>,
    quit: RefCell<Option<Box<dyn FnMut()>>>,
    scene: RefCell<Option<Retained<AnyObject>>>,
    windows: RefCell<Vec<Weak<WindowInner>>>,
}

impl IosPlatform {
    pub fn new() -> Rc<Self> {
        // Reading the fonts takes a while, and so does starting the GPU.
        let fonts = std::thread::Builder::new()
            .name("skaera fonts".into())
            .spawn(|| CosmicTextSystem::new().ready_for_windows())
            .expect("starting the font loading thread");
        let gpu = match BladeContext::new() {
            Ok(gpu) => gpu,
            Err(error) => {
                log::error!("Couldn't start the GPU: {error:#}");
                eprintln!("This app draws with Metal, and couldn't start it: {error:#}");
                std::process::exit(1);
            }
        };
        skaera_core::mark_startup("GPU ready");
        let text_system = Arc::new(fonts.join().expect("loading the system's fonts"));
        skaera_core::mark_startup("fonts ready");
        let dispatcher = Arc::new(IosDispatcher);
        Rc::new_cyclic(|this| Self {
            this: this.clone(),
            background_executor: BackgroundExecutor::new(dispatcher.clone()),
            foreground_executor: ForegroundExecutor::new(dispatcher),
            text_system,
            gpu,
            launched: RefCell::default(),
            quit: RefCell::default(),
            scene: RefCell::default(),
            windows: RefCell::default(),
        })
    }

    pub fn background(&self) -> &BackgroundExecutor {
        &self.background_executor
    }

    pub fn foreground(&self) -> &ForegroundExecutor {
        &self.foreground_executor
    }

    /// The windows still open.
    fn windows(&self) -> Vec<Rc<WindowInner>> {
        let mut windows = self.windows.borrow_mut();
        windows.retain(|window| window.strong_count() > 0);
        windows.iter().filter_map(Weak::upgrade).collect()
    }

    /// The app got its place on the screen, for the first time or again.
    fn connected(&self, scene: &AnyObject) {
        *self.scene.borrow_mut() = Some(scene.retain());
        for window in self.windows() {
            window.show_in(scene);
        }
        let launched = self.launched.borrow_mut().take();
        if let Some(launched) = launched {
            skaera_core::mark_startup("scene ready");
            launched();
        }
    }
}

/// Hands every window what happened to the scene.
fn each_window(tell: impl Fn(&WindowInner)) {
    for window in running().iter().flat_map(|platform| platform.windows()) {
        tell(&window);
    }
}

define_class!(
    // SAFETY: `UIResponder` asks nothing of its subclasses, and there's no `Drop`.
    #[unsafe(super(UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SkaeraAppDelegate"]
    struct AppDelegate;

    unsafe impl NSObjectProtocol for AppDelegate {}
    unsafe impl UIApplicationDelegate for AppDelegate {}

    impl AppDelegate {
        /// Scenes are ours: said here, apps needn't name the class in their
        /// `Info.plist`.
        #[unsafe(method_id(application:configurationForConnectingSceneSession:options:))]
        fn scene_configuration(
            &self,
            _app: &AnyObject,
            session: &AnyObject,
            _options: &AnyObject,
        ) -> Retained<AnyObject> {
            // SAFETY: the methods' own types.
            unsafe {
                let role: Retained<NSString> = msg_send![session, role];
                let configuration: Allocated<AnyObject> =
                    msg_send![class!(UISceneConfiguration), alloc];
                let configuration: Retained<AnyObject> =
                    msg_send![configuration, initWithName: None::<&NSString>, sessionRole: &*role];
                let _: () = msg_send![&*configuration, setDelegateClass: SceneDelegate::class()];
                configuration
            }
        }

        #[unsafe(method(application:didFinishLaunchingWithOptions:))]
        fn launched(&self, _app: &AnyObject, _options: Option<&AnyObject>) -> bool {
            crate::notices::show_while_open(self.mtm());
            true
        }

        #[unsafe(method(applicationWillTerminate:))]
        fn will_terminate(&self, _app: &AnyObject) {
            let quit = running().and_then(|platform| platform.quit.borrow_mut().take());
            if let Some(mut quit) = quit {
                quit();
            }
        }
    }
);

define_class!(
    // SAFETY: `UIResponder` asks nothing of its subclasses, and there's no `Drop`.
    #[unsafe(super(UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SkaeraSceneDelegate"]
    struct SceneDelegate;

    unsafe impl NSObjectProtocol for SceneDelegate {}
    unsafe impl UIWindowSceneDelegate for SceneDelegate {}

    impl SceneDelegate {
        #[unsafe(method(scene:willConnectToSession:options:))]
        fn connected(&self, scene: &AnyObject, _session: &AnyObject, _options: &AnyObject) {
            if let Some(platform) = running() {
                platform.connected(scene);
            }
        }

        #[unsafe(method(sceneDidDisconnect:))]
        fn disconnected(&self, _scene: &AnyObject) {
            if let Some(platform) = running() {
                *platform.scene.borrow_mut() = None;
            }
        }

        #[unsafe(method(sceneDidBecomeActive:))]
        fn became_active(&self, _scene: &AnyObject) {
            each_window(|window| window.set_active(true));
        }

        #[unsafe(method(sceneWillResignActive:))]
        fn will_resign_active(&self, _scene: &AnyObject) {
            each_window(|window| window.set_active(false));
        }

        #[unsafe(method(sceneWillEnterForeground:))]
        fn will_enter_foreground(&self, _scene: &AnyObject) {
            each_window(|window| window.set_background(false));
        }

        #[unsafe(method(sceneDidEnterBackground:))]
        fn entered_background(&self, _scene: &AnyObject) {
            each_window(|window| window.set_background(true));
        }
    }
);

/// The phone's screen, as the app has it.
#[derive(Debug)]
struct IosDisplay {
    bounds: Bounds<Pixels>,
    refresh_rate: f32,
}

impl PlatformDisplay for IosDisplay {
    fn id(&self) -> DisplayId {
        DisplayId::new(1)
    }

    fn bounds(&self) -> Bounds<Pixels> {
        self.bounds
    }

    fn refresh_rate(&self) -> Option<f32> {
        Some(self.refresh_rate)
    }
}

/// Keys are the system keyboard's, whatever its layout.
struct IosKeyboardLayout;

impl PlatformKeyboardLayout for IosKeyboardLayout {
    fn id(&self) -> &str {
        "ios"
    }

    fn name(&self) -> &str {
        "iOS"
    }
}

impl Platform for IosPlatform {
    fn background_executor(&self) -> BackgroundExecutor {
        self.background_executor.clone()
    }

    fn foreground_executor(&self) -> ForegroundExecutor {
        self.foreground_executor.clone()
    }

    fn text_system(&self) -> Arc<dyn PlatformTextSystem> {
        self.text_system.clone()
    }

    /// Never returns: iOS ends the app itself.
    fn run(&self, on_finish_launching: Box<dyn 'static + FnOnce()>) {
        *self.launched.borrow_mut() = Some(on_finish_launching);
        if let Some(this) = self.this.upgrade() {
            RUNNING.with(|running| running.set(this).ok());
        }
        // Registers it, for UIKit to find by its name.
        let delegate = AppDelegate::class().name().to_string_lossy();
        let mut arguments = [null::<c_char>().cast_mut()];
        // SAFETY: on the main thread, with no arguments and a class that's there.
        unsafe {
            UIApplicationMain(
                0,
                arguments.as_mut_ptr(),
                None,
                Some(&NSString::from_str(&delegate)),
            );
        }
    }

    /// An iOS app doesn't quit: the person leaves it.
    fn quit(&self) {}

    fn activate(&self, _ignoring_other_apps: bool) {}

    fn displays(&self) -> Vec<Rc<dyn PlatformDisplay>> {
        self.primary_display().into_iter().collect()
    }

    fn primary_display(&self) -> Option<Rc<dyn PlatformDisplay>> {
        let scene = self.scene.borrow();
        let scene = scene.as_deref()?;
        // SAFETY: the methods' own types.
        let (bounds, rate): (CGRect, isize) = unsafe {
            let screen: Retained<AnyObject> = msg_send![scene, screen];
            (msg_send![&*screen, bounds], msg_send![&*screen, maximumFramesPerSecond])
        };
        Some(Rc::new(IosDisplay {
            bounds: Bounds {
                origin: point(px(0.), px(0.)),
                size: from_ios(CGPoint::new(bounds.size.width, bounds.size.height)).into(),
            },
            refresh_rate: rate as f32,
        }))
    }

    fn active_window(&self) -> Option<AnyWindowHandle> {
        self.windows()
            .iter()
            .rev()
            .find(|window| window.is_active())
            .map(|window| window.handle())
    }

    /// Every window is the whole screen, whatever size it asks for.
    fn open_window(
        &self,
        handle: AnyWindowHandle,
        options: WindowParams,
    ) -> Result<Box<dyn PlatformWindow>> {
        if options.kind == WindowKind::PopUp {
            anyhow::bail!("iOS has no popup windows");
        }
        let scene = self.scene.borrow().clone();
        let Some(scene) = scene else {
            anyhow::bail!("the app isn't on the screen");
        };
        let platform = self.this.upgrade().expect("it's running");
        let window = IosWindow::open(handle, platform, &self.gpu, &scene)?;
        self.windows.borrow_mut().push(Rc::downgrade(window.inner()));
        Ok(Box::new(window))
    }

    fn window_appearance(&self) -> WindowAppearance {
        let scene = self.scene.borrow();
        scene.as_deref().map(appearance_of).unwrap_or_default()
    }

    fn open_url(&self, url: &str) {
        // SAFETY: the methods' own types. The handler may be nil.
        unsafe {
            let url: Option<Retained<AnyObject>> =
                msg_send![class!(NSURL), URLWithString: &*NSString::from_str(url)];
            let (Some(url), Some(app)) = (url, application()) else {
                return log::warn!("that isn't a link iOS can open");
            };
            let options: Retained<AnyObject> = msg_send![class!(NSDictionary), dictionary];
            let handler: Option<&AnyObject> = None;
            let _: () =
                msg_send![&*app, openURL: &*url, options: &*options, completionHandler: handler];
        }
    }

    fn on_open_urls(&self, _callback: Box<dyn FnMut(Vec<String>)>) {}

    fn prompt_for_paths(
        &self,
        options: PathPromptOptions,
        types: Vec<FileType>,
    ) -> oneshot::Receiver<Result<Option<Vec<PathBuf>>>> {
        let window = self.windows().first().map(|window| window.ui_window());
        crate::files::open(window.as_deref(), &options, &types)
    }

    fn prompt_for_new_path(
        &self,
        _directory: &Path,
        suggested_name: Option<&str>,
    ) -> oneshot::Receiver<Result<Option<PathBuf>>> {
        let window = self.windows().first().map(|window| window.ui_window());
        crate::files::save(window.as_deref(), suggested_name.unwrap_or("Untitled"))
    }

    fn reveal_path(&self, _path: &Path) {}

    fn open_with_system(&self, _path: &Path) {
        log::warn!("files can't be opened in other apps on iOS yet");
    }

    fn on_quit(&self, callback: Box<dyn FnMut()>) {
        *self.quit.borrow_mut() = Some(callback);
    }

    fn compositor_name(&self) -> &'static str {
        "iOS"
    }

    fn app_path(&self) -> Result<PathBuf> {
        Ok(std::env::current_exe()?)
    }

    fn set_cursor_style(&self, _style: CursorStyle) {}

    fn write_to_primary(&self, _item: ClipboardItem) {}

    fn write_to_clipboard(&self, item: ClipboardItem) {
        let Some(text) = item.text() else {
            return;
        };
        // SAFETY: the methods' own types.
        unsafe {
            let board: Retained<AnyObject> = msg_send![class!(UIPasteboard), generalPasteboard];
            let _: () = msg_send![&*board, setString: &*NSString::from_str(&text)];
        }
    }

    fn read_from_primary(&self) -> Option<ClipboardItem> {
        None
    }

    fn read_from_clipboard(&self) -> Option<ClipboardItem> {
        // SAFETY: the methods' own types.
        let text: Option<Retained<NSString>> = unsafe {
            let board: Retained<AnyObject> = msg_send![class!(UIPasteboard), generalPasteboard];
            msg_send![&*board, string]
        };
        text.map(|text| ClipboardItem::new_string(text.to_string()))
    }

    fn keyboard_layout(&self) -> Box<dyn PlatformKeyboardLayout> {
        Box::new(IosKeyboardLayout)
    }

    fn keyboard_mapper(&self) -> Rc<dyn PlatformKeyboardMapper> {
        Rc::new(DummyKeyboardMapper)
    }

    fn on_keyboard_layout_change(&self, _callback: Box<dyn FnMut()>) {}
}

/// Keeps the screen from turning off by itself, or lets it again.
pub fn keep_screen_on(on: bool) -> bool {
    let Some(app) = application() else {
        return false;
    };
    // SAFETY: the method's own types.
    let _: () = unsafe { msg_send![&*app, setIdleTimerDisabled: on] };
    true
}

pub(crate) fn picker_window() -> Option<Retained<AnyObject>> {
    running()?.windows().first().map(|window| window.ui_window())
}
