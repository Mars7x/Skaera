//! The seam between Skaera's core and the platform it runs on: the traits a
//! platform backend implements, and what the core hands it to draw.
//!
//! The core (`skaera-core`) knows nothing of Wayland, UIKit or the GPU. It
//! drives an app through these traits:
//!
//! - [`Platform`]: the app's side of the desktop: its event loop and
//!   executors ([`PlatformDispatcher`]), windows, displays, the clipboard,
//!   file choosers and opening links, the keyboard layout
//!   ([`PlatformKeyboardLayout`], [`PlatformKeyboardMapper`]) and the text
//!   system ([`PlatformTextSystem`]).
//! - [`PlatformWindow`]: one window: its size and state, the input it
//!   receives (as [`PlatformInput`], handed to the core's callbacks), text
//!   input through a [`PlatformInputHandler`], and its frames: the core
//!   paints a [`Scene`] each frame and passes it to [`PlatformWindow::draw`].
//! - [`PlatformDisplay`]: a monitor.
//! - The renderer's side: the [`Scene`] a frame paints into (its
//!   primitives, sorted into [`PrimitiveBatch`]es in drawing order), the
//!   [`PlatformAtlas`] a window rasterizes glyphs, icons and pictures into
//!   (a [`PlatformWindow::sprite_atlas`]), and the window's
//!   [`DisplayColour`]: whether it's drawn in HDR.
//!
//! Skaera's own backends are crates of their own: `skaera-wayland` (the
//! Wayland platform, with a headless fallback), `skaera-ios` (UIKit) and
//! `skaera-render` (the Blade renderer both draw with). The `skaera`
//! facade wires them in, so apps never name them. The test platform, which
//! `TestAppContext` runs on, is here in the core, as is
//! [`CosmicTextSystem`], the text system any platform can use.
//!
//! The types apps use (window options, cursors, the clipboard's items and
//! so on) are defined here too and re-exported at the crate root, where
//! apps name them; the traits and the renderer's types are only here.

mod display_colour;
mod keyboard;
#[cfg(any(test, feature = "test-support"))]
mod test;
pub mod keyboard_top;
pub mod touch;

use crate::{
    AnyWindowHandle, App, AsyncWindowContext, BackgroundExecutor, Bounds, Capslock,
    DEFAULT_WINDOW_SIZE, DevicePixels, Font, FontId, FontMetrics, FontRun, ForegroundExecutor,
    GlyphId, GpuSpecs, ImageSource, LineLayout, Modifiers, Pixels, PlatformInput, Point,
    RenderImage, ShapedGlyph, ShapedRun, SharedString, Size, SvgRenderer, TaskLabel, Window,
    WindowControlArea, hash, point, px, size,
};
use anyhow::Result;
use async_task::Runnable;
use futures::channel::oneshot;
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::hash::{Hash, Hasher};
use std::time::{Duration, Instant};
use std::{
    fmt::{self, Debug},
    ops::Range,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

pub use display_colour::DisplayColour;
pub use keyboard::*;
#[cfg(any(test, feature = "test-support"))]
pub(crate) use test::*;

#[cfg(any(test, feature = "test-support"))]
pub use test::TestDispatcher;

// The renderer's side of the seam, defined with the scene and the text
// system they belong to.
pub use crate::render::scene::{
    Backdrop, DrawOrder, MonochromeSprite, PaintSurface, PathId, PathVertex, PolychromeSprite,
    PrimitiveBatch, Quad, Scene, Shadow, SurfaceSource, Underline,
};
pub use crate::text::{RenderGlyphParams, cosmic::CosmicTextSystem};
pub use crate::util::ResultExt;
pub use crate::{app::RenderImageParams, render::RenderSvgParams, window::DispatchEventResult};

/// The app's side of the desktop, which the core runs an app on: the event
/// loop and executors, windows and displays, the clipboard, file choosers
/// and links. Skaera's is `skaera-wayland`'s; tests run on the
/// core's test platform.
pub trait Platform: 'static {
    /// The executor for work off the main thread.
    fn background_executor(&self) -> BackgroundExecutor;
    /// The executor for work on the main thread.
    fn foreground_executor(&self) -> ForegroundExecutor;
    /// The text system: fonts, shaping and glyph rasterizing.
    fn text_system(&self) -> Arc<dyn PlatformTextSystem>;

    /// Runs the event loop, calling `on_finish_launching` once it's ready;
    /// returns when the app quits.
    fn run(&self, on_finish_launching: Box<dyn 'static + FnOnce()>);
    /// Stops the event loop.
    fn quit(&self);
    /// Brings the app forward.
    fn activate(&self, ignoring_other_apps: bool);

    /// The monitors.
    fn displays(&self) -> Vec<Rc<dyn PlatformDisplay>>;
    /// The main monitor, where the platform knows one.
    fn primary_display(&self) -> Option<Rc<dyn PlatformDisplay>>;
    /// The window with keyboard focus.
    fn active_window(&self) -> Option<AnyWindowHandle>;
    /// The app's windows front to back, where the platform knows.
    fn window_stack(&self) -> Option<Vec<AnyWindowHandle>> {
        None
    }

    /// Opens a window for `handle`.
    fn open_window(
        &self,
        handle: AnyWindowHandle,
        options: WindowParams,
    ) -> anyhow::Result<Box<dyn PlatformWindow>>;

    /// Returns the appearance of the application's windows.
    fn window_appearance(&self) -> WindowAppearance;
    /// How the desktop blinks a text caret.
    fn cursor_blink(&self) -> CursorBlink {
        CursorBlink::default()
    }

    /// Opens a link in the app the desktop picks for it.
    fn open_url(&self, url: &str);
    /// Called with links the app is asked to open.
    fn on_open_urls(&self, callback: Box<dyn FnMut(Vec<String>)>);

    /// Asks the user for files or folders to open (the desktop's file
    /// chooser).
    fn prompt_for_paths(
        &self,
        options: PathPromptOptions,
        types: Vec<FileType>,
    ) -> oneshot::Receiver<Result<Option<Vec<PathBuf>>>>;
    /// Asks the user where to save a file.
    fn prompt_for_new_path(
        &self,
        directory: &Path,
        suggested_name: Option<&str>,
    ) -> oneshot::Receiver<Result<Option<PathBuf>>>;
    /// Shows a file in the file manager.
    fn reveal_path(&self, path: &Path);
    /// Opens a file in the app the desktop picks for it.
    fn open_with_system(&self, path: &Path);

    /// Called as the app quits.
    fn on_quit(&self, callback: Box<dyn FnMut()>);

    /// The platform's name in logs ("Wayland", "Headless").
    fn compositor_name(&self) -> &'static str {
        ""
    }
    /// The running app's executable.
    fn app_path(&self) -> Result<PathBuf>;

    /// Sets the pointer's shape.
    fn set_cursor_style(&self, style: CursorStyle);

    /// Sets the primary selection (middle-click paste).
    fn write_to_primary(&self, item: ClipboardItem);
    /// Copies to the clipboard.
    fn write_to_clipboard(&self, item: ClipboardItem);
    /// The primary selection.
    fn read_from_primary(&self) -> Option<ClipboardItem>;
    /// The clipboard's contents.
    fn read_from_clipboard(&self) -> Option<ClipboardItem>;
    /// Reads clipboard data without waiting on the UI thread on Wayland.
    fn read_from_clipboard_async(&self) -> crate::Task<Option<ClipboardItem>> {
        crate::Task::ready(self.read_from_clipboard())
    }

    /// The keyboard layout in use.
    fn keyboard_layout(&self) -> Box<dyn PlatformKeyboardLayout>;
    /// Maps keys to the characters they type in the layout in use.
    fn keyboard_mapper(&self) -> Rc<dyn PlatformKeyboardMapper>;
    /// Called when the keyboard layout changes.
    fn on_keyboard_layout_change(&self, callback: Box<dyn FnMut()>);
}

/// A handle to a platform's display, e.g. a monitor or laptop screen.
pub trait PlatformDisplay: Send + Sync + Debug {
    /// Get the ID for this display
    fn id(&self) -> DisplayId;

    /// Get the bounds for this display
    fn bounds(&self) -> Bounds<Pixels>;

    /// How many times a second the display refreshes, if the platform says
    /// (on Wayland, its output's current mode).
    fn refresh_rate(&self) -> Option<f32> {
        None
    }

    /// Get the default bounds for this display to place a window
    fn default_bounds(&self) -> Bounds<Pixels> {
        let bounds = self.bounds();
        let center = bounds.center();
        let clipped_window_size = DEFAULT_WINDOW_SIZE.min(&bounds.size);

        let offset = clipped_window_size / 2.0;
        let origin = point(center.x - offset.width, center.y - offset.height);
        Bounds::new(origin, clipped_window_size)
    }
}

/// An opaque identifier for a hardware display
#[derive(PartialEq, Eq, Hash, Copy, Clone)]
pub struct DisplayId(pub(crate) u32);

impl DisplayId {
    /// A display's id, as its platform numbers them.
    pub fn new(id: u32) -> Self {
        Self(id)
    }
}

impl From<DisplayId> for u32 {
    fn from(id: DisplayId) -> Self {
        id.0
    }
}

impl Debug for DisplayId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "DisplayId({})", self.0)
    }
}

/// Which part of the window to resize
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResizeEdge {
    /// The top edge
    Top,
    /// The top right corner
    TopRight,
    /// The right edge
    Right,
    /// The bottom right corner
    BottomRight,
    /// The bottom edge
    Bottom,
    /// The bottom left corner
    BottomLeft,
    /// The left edge
    Left,
    /// The top left corner
    TopLeft,
}

/// A type to describe the appearance of a window
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash, Default)]
pub enum WindowDecorations {
    #[default]
    /// Server side decorations
    Server,
    /// Client side decorations
    Client,
}

/// A type to describe how this window is currently configured
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash, Default)]
pub enum Decorations {
    /// The window is configured to use server side decorations
    #[default]
    Server,
    /// The window is configured to use client side decorations
    Client {
        /// The edge tiling state
        tiling: Tiling,
    },
}

/// What window controls this platform supports
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash)]
pub struct WindowControls {
    /// Whether this platform supports fullscreen
    pub fullscreen: bool,
    /// Whether this platform supports maximize
    pub maximize: bool,
    /// Whether this platform supports minimize
    pub minimize: bool,
    /// Whether this platform supports a window menu
    pub window_menu: bool,
}

impl Default for WindowControls {
    fn default() -> Self {
        // Assume that we can do anything, unless told otherwise
        Self {
            fullscreen: true,
            maximize: true,
            minimize: true,
            window_menu: true,
        }
    }
}

/// A type to describe which sides of the window are currently tiled in some way
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash, Default)]
pub struct Tiling {
    /// Whether the top edge is tiled
    pub top: bool,
    /// Whether the left edge is tiled
    pub left: bool,
    /// Whether the right edge is tiled
    pub right: bool,
    /// Whether the bottom edge is tiled
    pub bottom: bool,
}

impl Tiling {
    /// Initializes a [`Tiling`] type with all sides tiled
    pub fn tiled() -> Self {
        Self {
            top: true,
            left: true,
            right: true,
            bottom: true,
        }
    }

    /// Whether any edge is tiled
    pub fn is_tiled(&self) -> bool {
        self.top || self.left || self.right || self.bottom
    }
}

/// Callbacks for the accessibility adapter.
pub struct A11yCallbacks {
    /// Called when the adapter is activated (a screen reader connects).
    pub activation: Box<dyn Fn() -> Option<accesskit::TreeUpdate> + Send + 'static>,
    /// Called when an action is requested by the screen reader.
    pub action: Box<dyn Fn(accesskit::ActionRequest) + Send + 'static>,
    /// Called when the adapter is deactivated (screen reader disconnects).
    pub deactivation: Box<dyn Fn() + Send + 'static>,
}

/// A frame's accessibility update, for the platform's adapter. An update
/// of only what changed is built against the tree the adapter last had; a
/// screen reader starting meanwhile gives the adapter a fresh tree of just
/// the root, which such an update doesn't fit (AccessKit panics on nodes
/// it can't place). So the adapter takes the update with
/// [`A11yUpdate::into_tree_update`] where it applies it, under its own
/// lock, which then gives the fresh root again if a screen reader started
/// since: the window draws in full after a start anyway.
pub struct A11yUpdate {
    tree: accesskit::TreeUpdate,
    /// For an update of changes: the activation it was built for.
    changes_for: Option<(u64, std::sync::Arc<crate::window::a11y::A11yActiveFlag>)>,
}

impl A11yUpdate {
    pub(crate) fn new(
        tree: accesskit::TreeUpdate,
        changes_for: Option<(u64, std::sync::Arc<crate::window::a11y::A11yActiveFlag>)>,
    ) -> Self {
        Self { tree, changes_for }
    }

    /// How many nodes the update carries.
    pub fn len(&self) -> usize {
        self.tree.nodes.len()
    }

    /// Whether the update carries no nodes (only focus or the tree).
    pub fn is_empty(&self) -> bool {
        self.tree.nodes.is_empty()
    }

    /// The update to apply now: this one, or, if a screen reader started
    /// since it was built, the root alone again.
    pub fn into_tree_update(self) -> accesskit::TreeUpdate {
        match self.changes_for {
            Some((built_for, flag)) if flag.activations() != built_for => {
                crate::window::a11y::root_tree()
            }
            _ => self.tree,
        }
    }
}

/// What a frame request ([`PlatformWindow::on_request_frame`]) asks for.
#[derive(Debug, Copy, Clone, Eq, PartialEq, Default)]
pub struct RequestFrameOptions {
    /// Whether the frame must be presented even if nothing changed.
    pub require_presentation: bool,
}

/// How far outside a client-decorated window's edge, into its shadow, presses
/// still reach it (to resize it). Further out, the shadow passes them to
/// whatever is behind.
pub const CLIENT_RESIZE_REACH: f32 = 8.0;

/// A rounded rectangle, in the window's logical pixels, that the
/// compositor blurs the desktop behind.
#[derive(Clone, Debug, PartialEq)]
pub struct BlurShape {
    /// Where it is.
    pub bounds: Bounds<Pixels>,
    /// Its corners' radii.
    pub corner_radii: crate::Corners<Pixels>,
}

/// What a keyboard on its way keeps of the screen at this moment, or `None` at rest: shared, for
/// what moves with it to read as each frame is made.
pub type KeyboardSlide = Rc<std::cell::Cell<Option<Pixels>>>;

/// One window: its size and state, the input it receives, text input
/// through a [`PlatformInputHandler`], and its frames, drawn from the
/// [`Scene`] the core paints ([`PlatformWindow::draw`]) with the sprites
/// rasterized into its [`PlatformAtlas`].
pub trait PlatformWindow: HasWindowHandle + HasDisplayHandle {
    /// Whether a moving surface can use a blurred backdrop. Respect reduced
    /// transparency here so an opaque surface can be used instead.
    fn allows_backdrop(&self) -> bool {
        false
    }

    /// Where the window is, in logical pixels (its origin is 0 where
    /// the compositor doesn't say).
    fn bounds(&self) -> Bounds<Pixels>;
    /// Whether it's maximized.
    fn is_maximized(&self) -> bool;
    /// Its bounds with its state (maximized, fullscreen), to restore.
    fn window_bounds(&self) -> WindowBounds;
    /// The size of what's drawn, in logical pixels.
    fn content_size(&self) -> Size<Pixels>;
    /// Asks for a new size.
    fn resize(&mut self, size: Size<Pixels>);
    /// Device pixels per logical pixel.
    fn scale_factor(&self) -> f32;
    /// Light or dark.
    fn appearance(&self) -> WindowAppearance;
    /// The monitor it's on.
    fn display(&self) -> Option<Rc<dyn PlatformDisplay>>;
    /// Where the pointer is, in the window.
    fn mouse_position(&self) -> Point<Pixels>;
    /// The modifier keys held.
    fn modifiers(&self) -> Modifiers;
    /// Whether Caps Lock is on.
    fn capslock(&self) -> Capslock;
    /// Sets what receives text input (the focused text field's handler).
    fn set_input_handler(&mut self, input_handler: PlatformInputHandler);
    /// Takes the text input handler back.
    fn take_input_handler(&mut self) -> Option<PlatformInputHandler>;
    /// Brings the window forward.
    fn activate(&self);
    /// Brings the window forward with an activation token another program
    /// handed over (a notification's, say), which the desktop honours
    /// where it would refuse a request of the window's own. Platforms
    /// without such tokens activate as usual.
    fn activate_with_token(&self, _token: String) {
        self.activate();
    }
    /// Takes the window off the screen at once, for good: it's about to be
    /// dropped, which can wait for the GPU.
    fn hide(&self) {}
    /// Whether it has keyboard focus.
    fn is_active(&self) -> bool;
    /// Whether the pointer is over it.
    fn is_hovered(&self) -> bool;
    /// Sets its title.
    fn set_title(&mut self, title: &str);
    /// Opaque, transparent or blurred behind.
    fn set_background_appearance(&self, background_appearance: WindowBackgroundAppearance);
    /// The corner radius of what's drawn, in logical pixels, so a
    /// blurred background follows its rounded corners. Platforms that blur
    /// a rectangle, or none, ignore it.
    fn set_background_corner_radius(&self, _radius: Pixels) {}
    /// Where the window wants the desktop blurred behind it, sent
    /// after each frame that changes it: its background's corners
    /// (`background`, those of the first visible quad covering the window,
    /// for [`WindowBackgroundAppearance::Blurred`]), and every element
    /// painted with a backdrop blur (`panels`), so glass over a see-through
    /// window shows the desktop blurred. Platforms without a compositor
    /// blur ignore it.
    fn set_blur_shapes(
        &self,
        _background: Option<crate::Corners<Pixels>>,
        _panels: Vec<BlurShape>,
    ) {
    }
    /// Minimizes it.
    fn minimize(&self);
    /// Maximizes it, or restores it.
    fn zoom(&self);
    /// Enters or leaves fullscreen.
    fn toggle_fullscreen(&self);
    /// Whether it's fullscreen.
    fn is_fullscreen(&self) -> bool;
    /// Called when the window should draw a frame.
    fn on_request_frame(&self, callback: Box<dyn FnMut(RequestFrameOptions)>);
    /// Called with each input event; the result says whether it was
    /// handled.
    fn on_input(&self, callback: Box<dyn FnMut(PlatformInput) -> DispatchEventResult>);
    /// Called when it gains or loses keyboard focus.
    fn on_active_status_change(&self, callback: Box<dyn FnMut(bool)>);
    /// Called when the pointer enters or leaves it.
    fn on_hover_status_change(&self, callback: Box<dyn FnMut(bool)>);
    /// Called as the pointer it holds is held, moves, and is let go by the
    /// desktop.
    fn on_pointer_lock(&self, _callback: Box<dyn FnMut(PointerLockEvent)>) {}
    /// Asks for the pointer to be held where it is; whether it can be.
    fn lock_pointer(&self) -> bool {
        false
    }
    /// Lets the pointer go, at `to` in the window or where it was held.
    fn unlock_pointer(&self, _to: Option<Point<Pixels>>) {}
    /// Keeps the screen from blanking while the window shows, or stops;
    /// whether it can.
    fn keep_screen_on(&self, _on: bool) -> bool {
        false
    }
    /// Has the finger on the screen feel `what`, `strength` (0 to 1) of how strong that is. It's
    /// only asked for where a finger was used last. A platform with nothing to feel leaves it.
    fn haptic(&self, _what: crate::Haptic, _strength: f32) {}
    /// Called with its new content size and scale factor.
    fn on_resize(&self, callback: Box<dyn FnMut(Size<Pixels>, f32)>);
    /// Called when it moves.
    fn on_moved(&self, callback: Box<dyn FnMut()>);
    /// Called when the user closes it; `false` keeps it open.
    fn on_should_close(&self, callback: Box<dyn FnMut() -> bool>);
    /// Called to ask which window control (if any) is under the pointer.
    fn on_hit_test_window_control(&self, callback: Box<dyn FnMut() -> Option<WindowControlArea>>);
    /// Called once it's closed.
    fn on_close(&self, callback: Box<dyn FnOnce()>);
    /// Called when it turns light or dark.
    fn on_appearance_changed(&self, callback: Box<dyn FnMut()>);
    /// What the window's display can show, and whether it's drawn in HDR.
    fn display_colour(&self) -> DisplayColour {
        DisplayColour::SDR
    }
    /// Called when [`PlatformWindow::display_colour`] changes.
    fn on_display_colour_changed(&self, _callback: Box<dyn FnMut()>) {}
    /// Draws a frame of the scene.
    fn draw(&self, scene: &Scene);
    /// Whether drawing failed permanently and the app must shut down.
    fn graphics_failed(&self) -> bool {
        false
    }
    /// Called at the end of each frame [`PlatformWindow::on_request_frame`]
    /// asked for, whether it drew or not. `wants_another`: the window wants
    /// the next frame too (an animation, or it was dirtied after it drew);
    /// otherwise it wants none until its [`PlatformWindow::redraw_waker`] is
    /// called, and the platform can stop asking for frames.
    fn completed_frame(&self, _wants_another: bool) {}
    /// Called when the window needs drawing: marked dirty, or given a
    /// callback for its next frame. A platform that stops asking for frames
    /// while a window is idle starts again here; one whose frames are paced
    /// by the compositor, which may withhold them from a window it considers
    /// hidden, can also draw then, so the window stays current.
    fn redraw_waker(&self) -> Option<Rc<dyn Fn()>> {
        None
    }
    /// Whether a drop of the app's own native file drag would be taken where
    /// the pointer is. Declined, the compositor counts the drop as failed and
    /// animates its icon back to where the drag began.
    fn set_drop_accepted(&self, _accepted: bool) {}
    /// Shows or hides the compositor's icon for the app's own native file
    /// drag, for the app to draw the drag itself over its window.
    fn set_drag_icon_visible(&self, _visible: bool) {}
    /// The atlas its glyphs, icons and pictures are rasterized into,
    /// which the scene's sprites point into.
    fn sprite_atlas(&self) -> Arc<dyn PlatformAtlas>;

    // Linux specific methods
    /// Its bounds inside client-side decorations' shadow.
    fn inner_window_bounds(&self) -> WindowBounds {
        self.window_bounds()
    }
    /// Asks for client- or server-side decorations.
    fn request_decorations(&self, _decorations: WindowDecorations) {}
    /// Shows the compositor's window menu at `position`.
    fn show_window_menu(&self, _position: Point<Pixels>) {}
    /// Starts moving it with the pointer (a title bar drag).
    fn start_window_move(&self) {}
    /// Starts a native copy-only file drag using the active pointer grab.
    fn start_file_drag(
        &self,
        _paths: &[PathBuf],
        _image: Option<std::sync::Arc<crate::RenderImage>>,
        _finished: Box<dyn FnOnce(bool)>,
    ) -> bool {
        false
    }
    /// Whether a native file drag it started is under way.
    fn native_file_drag_active(&self) -> bool {
        false
    }
    /// Hands the pointer's drag to the compositor, for a window to go with
    /// it; see [`crate::Window::start_window_drag`].
    fn start_window_drag(&self, _heard: Box<dyn Fn(WindowDrag)>) -> bool {
        false
    }
    /// Starts resizing it from `edge` with the pointer.
    fn start_window_resize(&self, _edge: ResizeEdge) {}
    /// The decorations it has, and which edges are tiled.
    fn window_decorations(&self) -> Decorations {
        Decorations::Server
    }
    /// Sets its app id, which the desktop matches to the app.
    fn set_app_id(&mut self, _app_id: &str) {}
    /// Shows it, once it's set up.
    fn map_window(&mut self) -> anyhow::Result<()> {
        Ok(())
    }
    /// Which window controls the desktop offers.
    fn window_controls(&self) -> WindowControls {
        WindowControls::default()
    }
    /// Sets how far its shadow reaches outside what's drawn, with
    /// client-side decorations.
    fn set_client_inset(&self, _inset: Pixels) {}
    /// The room between the window's foot and the screen's that the system keeps, such as
    /// for a phone's home indicator or its keyboard.
    fn kept_below(&self) -> Pixels {
        Pixels::ZERO
    }
    /// What it keeps under the window at this moment, while a keyboard slides that the window
    /// is laid out for once ([`Self::slide_keyboard`]).
    fn keyboard_slide(&self) -> KeyboardSlide {
        KeyboardSlide::default()
    }
    /// Whether, from the next time its keyboard slides, the window is laid out for the most
    /// room there is on the way, and again once the keyboard's there, rather than at each step.
    fn slide_keyboard(&self, _once: bool) {}
    /// Whether its keyboard stays as it is with nothing to type in, as a menu is open.
    fn hold_keyboard(&self, _held: bool) {}
    /// Whether its keys are on the screen, under a finger: pressing one doesn't show
    /// where the focus is.
    fn types_on_screen(&self) -> bool {
        false
    }
    /// What GPU draws it, for logs and bug reports.
    fn gpu_specs(&self) -> Option<GpuSpecs>;

    /// Moves the input method's candidate window to `bounds`.
    fn update_ime_position(&self, _bounds: Bounds<Pixels>);

    /// Initialize the accessibility adapter with callbacks.
    fn a11y_init(&self, _callbacks: A11yCallbacks) {}

    /// Provide a frame's update to the accessibility adapter, taken with
    /// [`A11yUpdate::into_tree_update`] where the adapter applies it.
    fn a11y_tree_update(&self, _update: A11yUpdate) {}

    /// The core's test window, which only the core's test platform makes;
    /// every other platform keeps this default. (`TestWindow` stays private
    /// to the core, hence the allow.)
    #[cfg(any(test, feature = "test-support"))]
    #[allow(private_interfaces)]
    fn as_test(&mut self) -> Option<&mut TestWindow> {
        None
    }
}

/// This type is public so that our test macro can generate and use it, but it should not
/// be considered part of our public API.
#[doc(hidden)]
pub trait PlatformDispatcher: Send + Sync {
    fn is_main_thread(&self) -> bool;
    fn dispatch(&self, runnable: Runnable, label: Option<TaskLabel>);
    fn dispatch_on_main_thread(&self, runnable: Runnable);
    fn dispatch_after(&self, duration: Duration, runnable: Runnable);
    fn now(&self) -> Instant {
        Instant::now()
    }

    #[cfg(any(test, feature = "test-support"))]
    fn as_test(&self) -> Option<&TestDispatcher> {
        None
    }
}

/// Fonts, shaping and glyph rasterizing: what the core's
/// [`TextSystem`](crate::TextSystem) is built on.
pub trait PlatformTextSystem: Send + Sync {
    /// Adds fonts from their files' bytes.
    fn add_fonts(&self, fonts: Vec<Cow<'static, [u8]>>) -> Result<()>;
    /// The families of every font available.
    fn all_font_names(&self) -> Vec<String>;
    /// The font that best matches `descriptor`.
    fn font_id(&self, descriptor: &Font) -> Result<FontId>;
    /// A font's metrics, in font units.
    fn font_metrics(&self, font_id: FontId) -> FontMetrics;
    /// A glyph's bounds, in font units.
    fn typographic_bounds(&self, font_id: FontId, glyph_id: GlyphId) -> Result<Bounds<f32>>;
    /// How far a glyph advances, in font units.
    fn advance(&self, font_id: FontId, glyph_id: GlyphId) -> Result<Size<f32>>;
    /// The glyph a font has for a character.
    fn glyph_for_char(&self, font_id: FontId, ch: char) -> Option<GlyphId>;
    /// The device pixels a glyph covers, rasterized.
    fn glyph_raster_bounds(&self, params: &RenderGlyphParams) -> Result<Bounds<DevicePixels>>;
    /// Rasterizes a glyph: its size, and its pixels (alpha, or BGRA for
    /// a colour emoji).
    fn rasterize_glyph(
        &self,
        params: &RenderGlyphParams,
        raster_bounds: Bounds<DevicePixels>,
    ) -> Result<(Size<DevicePixels>, Vec<u8>)>;
    /// Shapes a line of text in runs of fonts.
    fn layout_line(&self, text: &str, font_size: Pixels, runs: &[FontRun]) -> LineLayout;
}

/// A text system with no fonts, whose glyphs have fixed metrics: for tests
/// and platforms without text.
pub struct NoopTextSystem;

impl NoopTextSystem {
    /// The text system.
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Self
    }
}

impl PlatformTextSystem for NoopTextSystem {
    fn add_fonts(&self, _fonts: Vec<Cow<'static, [u8]>>) -> Result<()> {
        Ok(())
    }

    fn all_font_names(&self) -> Vec<String> {
        Vec::new()
    }

    fn font_id(&self, _descriptor: &Font) -> Result<FontId> {
        Ok(FontId(1))
    }

    fn font_metrics(&self, _font_id: FontId) -> FontMetrics {
        FontMetrics {
            units_per_em: 1000,
            ascent: 1025.0,
            descent: -275.0,
            line_gap: 0.0,
            underline_position: -95.0,
            underline_thickness: 60.0,
            cap_height: 698.0,
            x_height: 516.0,
            bounding_box: Bounds {
                origin: Point {
                    x: -260.0,
                    y: -245.0,
                },
                size: Size {
                    width: 1501.0,
                    height: 1364.0,
                },
            },
        }
    }

    fn typographic_bounds(&self, _font_id: FontId, _glyph_id: GlyphId) -> Result<Bounds<f32>> {
        Ok(Bounds {
            origin: Point { x: 54.0, y: 0.0 },
            size: size(392.0, 528.0),
        })
    }

    fn advance(&self, _font_id: FontId, glyph_id: GlyphId) -> Result<Size<f32>> {
        Ok(size(600.0 * glyph_id.0 as f32, 0.0))
    }

    fn glyph_for_char(&self, _font_id: FontId, ch: char) -> Option<GlyphId> {
        Some(GlyphId(ch.len_utf16() as u32))
    }

    fn glyph_raster_bounds(&self, _params: &RenderGlyphParams) -> Result<Bounds<DevicePixels>> {
        Ok(Default::default())
    }

    fn rasterize_glyph(
        &self,
        _params: &RenderGlyphParams,
        raster_bounds: Bounds<DevicePixels>,
    ) -> Result<(Size<DevicePixels>, Vec<u8>)> {
        Ok((raster_bounds.size, Vec::new()))
    }

    fn layout_line(&self, text: &str, font_size: Pixels, _runs: &[FontRun]) -> LineLayout {
        let mut position = px(0.);
        let metrics = self.font_metrics(FontId(0));
        let em_width = font_size
            * self
                .advance(FontId(0), self.glyph_for_char(FontId(0), 'm').unwrap())
                .unwrap()
                .width
            / metrics.units_per_em as f32;
        let mut glyphs = Vec::new();
        for (ix, c) in text.char_indices() {
            if let Some(glyph) = self.glyph_for_char(FontId(0), c) {
                glyphs.push(ShapedGlyph {
                    id: glyph,
                    position: point(position, px(0.)),
                    index: ix,
                    is_emoji: glyph.0 == 2,
                });
                if glyph.0 == 2 {
                    position += em_width * 2.0;
                } else {
                    position += em_width;
                }
            } else {
                position += em_width
            }
        }
        let mut runs = Vec::default();
        if !glyphs.is_empty() {
            runs.push(ShapedRun {
                font_id: FontId(0),
                glyphs,
            });
        } else {
            position = px(0.);
        }

        LineLayout {
            font_size,
            width: position,
            ascent: font_size * (metrics.ascent / metrics.units_per_em as f32),
            descent: font_size * (metrics.descent / metrics.units_per_em as f32),
            runs,
            len: text.len(),
        }
    }
}

/// What an atlas tile holds.
#[derive(PartialEq, Eq, Hash, Clone)]
pub enum AtlasKey {
    /// A glyph.
    Glyph(RenderGlyphParams),
    /// A glyph's shape blurred, for a text shadow: the blur's standard
    /// deviation in device pixels, in tenths.
    BlurredGlyph(RenderGlyphParams, u32),
    /// An icon.
    Svg(RenderSvgParams),
    /// A picture's frame.
    Image(RenderImageParams),
}

impl AtlasKey {
    /// Which kind of texture its tile goes in.
    pub fn texture_kind(&self) -> AtlasTextureKind {
        match self {
            AtlasKey::Glyph(params) => {
                if params.is_emoji {
                    AtlasTextureKind::Polychrome
                } else {
                    AtlasTextureKind::Monochrome
                }
            }
            AtlasKey::BlurredGlyph(..) => AtlasTextureKind::Monochrome,
            AtlasKey::Svg(_) => AtlasTextureKind::Monochrome,
            AtlasKey::Image(params) if params.hdr => AtlasTextureKind::PolychromeHdr,
            AtlasKey::Image(_) => AtlasTextureKind::Polychrome,
        }
    }
}

impl From<RenderGlyphParams> for AtlasKey {
    fn from(params: RenderGlyphParams) -> Self {
        Self::Glyph(params)
    }
}

impl From<RenderSvgParams> for AtlasKey {
    fn from(params: RenderSvgParams) -> Self {
        Self::Svg(params)
    }
}

impl From<RenderImageParams> for AtlasKey {
    fn from(params: RenderImageParams) -> Self {
        Self::Image(params)
    }
}

/// A window's texture atlas, which the core rasterizes glyphs, icons and
/// pictures into once and the renderer samples sprites from.
pub trait PlatformAtlas: Send + Sync {
    /// The tile for `key`, rasterized with `build` (its size and pixels)
    /// the first time; `None` when `build` has nothing to draw.
    fn get_or_insert_with<'a>(
        &self,
        key: &AtlasKey,
        build: &mut dyn FnMut() -> Result<Option<(Size<DevicePixels>, Cow<'a, [u8]>)>>,
    ) -> Result<Option<AtlasTile>>;
    /// Puts `key` in ahead of the frame that shows it, from any thread, so
    /// that the frame finds its tile there. Does nothing if it's in already.
    fn prepare(&self, key: &AtlasKey, size: Size<DevicePixels>, bytes: &[u8]) {
        let _ = self.get_or_insert_with(key, &mut || Ok(Some((size, Cow::Borrowed(bytes)))));
    }
    /// Frees `key`'s tile.
    fn remove(&self, key: &AtlasKey);
}

/// A rectangle of an atlas texture, holding one key's pixels.
#[derive(Clone, Debug, PartialEq, Eq)]
#[repr(C)]
pub struct AtlasTile {
    /// The texture it's in.
    pub texture_id: AtlasTextureId,
    /// Its allocation in that texture.
    pub tile_id: TileId,
    /// Pads the struct as the shaders lay it out.
    pub padding: u32,
    /// Where it is in the texture, in texels.
    pub bounds: Bounds<DevicePixels>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(C)]
/// One texture of an atlas.
pub struct AtlasTextureId {
    /// Which texture of its kind (a u32, as the shaders take it).
    pub index: u32,
    /// Its kind.
    pub kind: AtlasTextureKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(C)]
/// The kinds of atlas texture.
pub enum AtlasTextureKind {
    /// Alpha masks: glyphs and icons.
    Monochrome = 0,
    /// 8-bit BGRA: pictures and emoji.
    Polychrome = 1,
    /// HDR pictures' frames: RGBA in 16-bit float, linear BT.2020.
    PolychromeHdr = 2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(C)]
/// A tile's allocation within its texture.
pub struct TileId(pub u32);

/// The focused text input, as the platform sees it: what typed text, an
/// input method's preedit and its candidate window's position go through.
/// Each call reaches the element's [`InputHandler`] with its window.
pub struct PlatformInputHandler {
    cx: AsyncWindowContext,
    handler: Box<dyn InputHandler>,
}

impl PlatformInputHandler {
    /// Wraps an element's handler, to reach it through `cx`.
    pub fn new(cx: AsyncWindowContext, handler: Box<dyn InputHandler>) -> Self {
        Self { cx, handler }
    }

    /// The input method's preedit, in UTF-16 offsets.
    pub fn marked_text_range(&mut self) -> Option<Range<usize>> {
        self.cx
            .update(|window, cx| self.handler.marked_text_range(window, cx))
            .ok()
            .flatten()
    }

    /// The text in a UTF-16 range.
    pub fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
    ) -> Option<String> {
        self.cx
            .update(|window, cx| {
                self.handler
                    .text_for_range(range_utf16, adjusted, window, cx)
            })
            .ok()
            .flatten()
    }

    /// Types `text`, over `replacement_range` or the selection.
    pub fn replace_text_in_range(&mut self, replacement_range: Option<Range<usize>>, text: &str) {
        self.cx
            .update(|window, cx| {
                self.handler
                    .replace_text_in_range(replacement_range, text, window, cx);
            })
            .ok();
    }

    /// Sets the input method's preedit.
    pub fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range: Option<Range<usize>>,
    ) {
        self.cx
            .update(|window, cx| {
                self.handler.replace_and_mark_text_in_range(
                    range_utf16,
                    new_text,
                    new_selected_range,
                    window,
                    cx,
                )
            })
            .ok();
    }

    /// What's selected, in UTF-16 offsets.
    pub fn selected_text_range(&mut self) -> Option<UTF16Selection> {
        self.cx
            .update(|window, cx| self.handler.selected_text_range(true, window, cx))
            .ok()
            .flatten()
    }

    /// Selects a UTF-16 range, or puts the caret there if it's empty.
    pub fn select_range(&mut self, range_utf16: Range<usize>) {
        self.cx
            .update(|window, cx| self.handler.select_range(range_utf16, window, cx))
            .ok();
    }

    /// A finger carries the caret: where its middle is to be, in the window, or
    /// nothing once it's let go.
    pub fn carry_caret(&mut self, to: Option<Point<Pixels>>) {
        self.cx
            .update(|window, cx| self.handler.carry_caret(to, window, cx))
            .ok();
    }

    /// Has the element let go of the keyboard, put away by a tap beside it.
    pub fn leave(&mut self) {
        self.cx.update(|window, _| window.blur()).ok();
    }

    /// What's typed in it.
    pub fn text_kind(&mut self) -> TextKind {
        self.cx
            .update(|window, cx| self.handler.text_kind(window, cx))
            .unwrap_or_default()
    }

    /// Where the menu it has over the page is.
    pub fn menu_bounds(&mut self) -> Option<Bounds<Pixels>> {
        self.cx.update(|_, cx| self.handler.menu_bounds(cx)).ok().flatten()
    }

    /// Where the element is in the window.
    pub fn element_bounds(&self) -> Option<Bounds<Pixels>> {
        self.handler.element_bounds()
    }

    /// Commits the preedit as it is.
    pub fn unmark_text(&mut self) {
        self.cx
            .update(|window, cx| self.handler.unmark_text(window, cx))
            .ok();
    }

    /// Where a UTF-16 range of the text is, for the candidate window.
    pub fn bounds_for_range(&mut self, range_utf16: Range<usize>) -> Option<Bounds<Pixels>> {
        self.cx
            .update(|window, cx| self.handler.bounds_for_range(range_utf16, window, cx))
            .ok()
            .flatten()
    }

    pub(crate) fn dispatch_input(&mut self, input: &str, window: &mut Window, cx: &mut App) {
        self.handler.replace_text_in_range(None, input, window, cx);
    }

    /// The character at a point in the window, in UTF-16 offsets.
    pub fn character_index_for_point(&mut self, point: Point<Pixels>) -> Option<usize> {
        self.cx
            .update(|window, cx| self.handler.character_index_for_point(point, window, cx))
            .ok()
            .flatten()
    }
}

/// What's typed in a field, for a keyboard on the screen to suit it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextKind {
    /// Words.
    #[default]
    Plain,
    /// A password: nothing is corrected, suggested or remembered.
    Secret,
    /// What to search for.
    Search,
}

/// A struct representing a selection in a text buffer, in UTF16 characters.
/// This is different from a range because the head may be before the tail.
#[derive(Debug)]
pub struct UTF16Selection {
    /// The range of text in the document this selection corresponds to
    /// in UTF16 characters.
    pub range: Range<usize>,
    /// Whether the head of this selection is at the start (true), or end (false)
    /// of the range
    pub reversed: bool,
}

/// Zed's interface for handling text input from the platform's IME system
/// This is currently a 1:1 exposure of the NSTextInputClient API:
///
/// <https://developer.apple.com/documentation/appkit/nstextinputclient>
pub trait InputHandler: 'static {
    /// Get the range of the user's currently selected text, if any
    /// Corresponds to [selectedRange()](https://developer.apple.com/documentation/appkit/nstextinputclient/1438242-selectedrange)
    ///
    /// Return value is in terms of UTF-16 characters, from 0 to the length of the document
    fn selected_text_range(
        &mut self,
        ignore_disabled_input: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<UTF16Selection>;

    /// Selects a range of the text, in UTF-16 characters, or puts the caret
    /// there if it's empty: a keyboard on the screen can move it.
    fn select_range(&mut self, _range_utf16: Range<usize>, _window: &mut Window, _cx: &mut App) {}

    /// A finger carries the caret, as one held on an iPhone's space bar does:
    /// where its middle is to be, in the window, or nothing once it's let go.
    fn carry_caret(&mut self, _to: Option<Point<Pixels>>, _window: &mut Window, _cx: &mut App) {}

    /// What's typed in it.
    fn text_kind(&mut self, _window: &mut Window, _cx: &mut App) -> TextKind {
        TextKind::default()
    }

    /// Where the menu it has over the page is, such as Cut and Copy, while that's open. A
    /// tap there isn't one beside it.
    fn menu_bounds(&self, _cx: &App) -> Option<Bounds<Pixels>> {
        None
    }

    /// Where the element is in the window, if it's known.
    fn element_bounds(&self) -> Option<Bounds<Pixels>> {
        None
    }

    /// Get the range of the currently marked text, if any
    /// Corresponds to [markedRange()](https://developer.apple.com/documentation/appkit/nstextinputclient/1438250-markedrange)
    ///
    /// Return value is in terms of UTF-16 characters, from 0 to the length of the document
    fn marked_text_range(&mut self, window: &mut Window, cx: &mut App) -> Option<Range<usize>>;

    /// Get the text for the given document range in UTF-16 characters
    /// Corresponds to [attributedSubstring(forProposedRange: actualRange:)](https://developer.apple.com/documentation/appkit/nstextinputclient/1438238-attributedsubstring)
    ///
    /// range_utf16 is in terms of UTF-16 characters
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        adjusted_range: &mut Option<Range<usize>>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<String>;

    /// Replace the text in the given document range with the given text
    /// Corresponds to [insertText(_:replacementRange:)](https://developer.apple.com/documentation/appkit/nstextinputclient/1438258-inserttext)
    ///
    /// replacement_range is in terms of UTF-16 characters
    fn replace_text_in_range(
        &mut self,
        replacement_range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut App,
    );

    /// Replace the text in the given document range with the given text,
    /// and mark the given text as part of an IME 'composing' state
    /// Corresponds to [setMarkedText(_:selectedRange:replacementRange:)](https://developer.apple.com/documentation/appkit/nstextinputclient/1438246-setmarkedtext)
    ///
    /// range_utf16 is in terms of UTF-16 characters
    /// new_selected_range is in terms of UTF-16 characters
    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut App,
    );

    /// Remove the IME 'composing' state from the document
    /// Corresponds to [unmarkText()](https://developer.apple.com/documentation/appkit/nstextinputclient/1438239-unmarktext)
    fn unmark_text(&mut self, window: &mut Window, cx: &mut App);

    /// Get the bounds of the given document range in screen coordinates
    /// Corresponds to [firstRect(forCharacterRange:actualRange:)](https://developer.apple.com/documentation/appkit/nstextinputclient/1438240-firstrect)
    ///
    /// This is used for positioning the IME candidate window
    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Bounds<Pixels>>;

    /// Get the character offset for the given point in terms of UTF16 characters
    ///
    /// Corresponds to [characterIndexForPoint:](https://developer.apple.com/documentation/appkit/nstextinputclient/characterindex(for:))
    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<usize>;
}

/// The variables that can be configured when creating a new window
#[derive(Debug)]
pub struct WindowOptions {
    /// Specifies the state and bounds of the window in screen coordinates.
    /// - `None`: Inherit the bounds.
    /// - `Some(WindowBounds)`: Open a window with corresponding state and its restore size.
    pub window_bounds: Option<WindowBounds>,

    /// The titlebar configuration of the window
    pub titlebar: Option<TitlebarOptions>,

    /// Whether the window should be focused when created
    pub focus: bool,

    /// Whether the window should be shown when created
    pub show: bool,

    /// The kind of window to create
    pub kind: WindowKind,

    /// Whether the window should be movable by the user
    pub is_movable: bool,

    /// Whether the window should be resizable by the user
    pub is_resizable: bool,

    /// Whether the window should be minimized by the user
    pub is_minimizable: bool,

    /// The display to create the window on, if this is None,
    /// the window will be created on the main display
    pub display_id: Option<DisplayId>,

    /// The appearance of the window background.
    pub window_background: WindowBackgroundAppearance,

    /// Application identifier of the window. Can by used by desktop environments to group applications together.
    pub app_id: Option<String>,

    /// Window minimum size
    pub window_min_size: Option<Size<Pixels>>,

    /// Whether to use client or server side decorations. Wayland only
    /// Note that this may be ignored.
    pub window_decorations: Option<WindowDecorations>,

    /// For a popup, the rectangle in its parent it opens from: below it,
    /// right edges aligned, flipped above only when the screen has no room.
    /// Without one, a popup opens down and right of its bounds' origin.
    /// Wayland only.
    pub popup_anchor: Option<Bounds<Pixels>>,

    /// Another app's window this one is a dialog of, as that app exported it
    /// over `xdg_foreign`: what follows `wayland:` in the parent window a
    /// portal is given. It stays above that window. A handle that's no longer
    /// good leaves it a window of its own. Wayland only.
    pub foreign_parent: Option<String>,

    /// Opened during a window drag ([`crate::Window::start_window_drag`]), it
    /// goes along with the pointer, which has hold of it here: measured from
    /// the window's own corner, its shadow left out. Wayland only.
    pub carried: Option<Point<Pixels>>,
}

/// A window to open, as the core passes it to [`Platform::open_window`]
/// (from an app's [`WindowOptions`]).
#[derive(Debug)]
pub struct WindowParams {
    /// Where it opens, and its size
    pub bounds: Bounds<Pixels>,

    /// The titlebar configuration of the window
    pub titlebar: Option<TitlebarOptions>,

    /// The kind of window to create
    pub kind: WindowKind,

    /// Whether the window should be movable by the user
    pub is_movable: bool,

    /// Whether the window should be resizable by the user
    pub is_resizable: bool,

    /// Whether the window should be minimized by the user
    pub is_minimizable: bool,

    /// Whether it takes keyboard focus when shown
    pub focus: bool,

    /// Whether it's shown when created
    pub show: bool,

    /// The monitor to open it on
    pub display_id: Option<DisplayId>,

    /// Its minimum size
    pub window_min_size: Option<Size<Pixels>>,

    /// Set before the window is announced, so the shell can match it to its app.
    pub app_id: Option<String>,

    /// The rectangle a popup opens from; see [`WindowOptions::popup_anchor`].
    pub popup_anchor: Option<Bounds<Pixels>>,

    /// The other app's window it's a dialog of; see
    /// [`WindowOptions::foreign_parent`].
    pub foreign_parent: Option<String>,

    /// Where a window drag has hold of it; see [`WindowOptions::carried`].
    pub carried: Option<Point<Pixels>>,
}

/// What becomes of a window drag ([`crate::Window::start_window_drag`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowDrag {
    /// It has gone out of the window it began in.
    Out,
    /// It's back in that window, which hears the pointer again.
    In,
    /// It was let go outside that window.
    Dropped,
    /// It was given up, as Escape does.
    Cancelled,
}

/// Represents the status of how a window should be opened.
#[derive(Debug, Copy, Clone, PartialEq)]
pub enum WindowBounds {
    /// Indicates that the window should open in a windowed state with the given bounds.
    Windowed(Bounds<Pixels>),
    /// Indicates that the window should open in a maximized state.
    /// The bounds provided here represent the restore size of the window.
    Maximized(Bounds<Pixels>),
    /// Indicates that the window should open in fullscreen mode.
    /// The bounds provided here represent the restore size of the window.
    Fullscreen(Bounds<Pixels>),
}

impl Default for WindowBounds {
    fn default() -> Self {
        WindowBounds::Windowed(Bounds::default())
    }
}

impl WindowBounds {
    /// Retrieve the inner bounds
    pub fn get_bounds(&self) -> Bounds<Pixels> {
        match self {
            WindowBounds::Windowed(bounds) => *bounds,
            WindowBounds::Maximized(bounds) => *bounds,
            WindowBounds::Fullscreen(bounds) => *bounds,
        }
    }

    /// Creates a new window bounds that centers the window on the screen.
    pub fn centered(size: Size<Pixels>, cx: &App) -> Self {
        WindowBounds::Windowed(Bounds::centered(None, size, cx))
    }
}

impl Default for WindowOptions {
    fn default() -> Self {
        Self {
            window_bounds: None,
            titlebar: Some(TitlebarOptions {
                title: Default::default(),
            }),
            focus: true,
            show: true,
            kind: WindowKind::Normal,
            is_movable: true,
            is_resizable: true,
            is_minimizable: true,
            display_id: None,
            window_background: WindowBackgroundAppearance::default(),
            app_id: None,
            window_min_size: None,
            window_decorations: None,
            popup_anchor: None,
            foreign_parent: None,
            carried: None,
        }
    }
}

/// The options that can be configured for a window's titlebar
#[derive(Debug, Default)]
pub struct TitlebarOptions {
    /// The initial title of the window
    pub title: Option<SharedString>,
}

/// The kind of window to create
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum WindowKind {
    /// A normal application window
    Normal,

    /// A window that appears above all other windows, usually used for alerts or popups
    /// use sparingly!
    // Wayland: pointer-anchored xdg_popup; bounds origin is relative to the parent surface.
    // Must be opened during a valid pointer/key press so an explicit popup grab can use its serial.
    PopUp,

    /// A floating window that appears on top of its parent window
    Floating,
}

/// How a text caret blinks, as the desktop sets it (on GNOME,
/// `cursor-blink`, `cursor-blink-time` and `cursor-blink-timeout`).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct CursorBlink {
    /// Whether it blinks at all.
    pub enabled: bool,
    /// One whole blink, shown then hidden.
    pub period: std::time::Duration,
    /// How long after the last keypress or move it stops blinking, shown;
    /// `None` to blink for as long as it has the keyboard.
    pub timeout: Option<std::time::Duration>,
}

impl Default for CursorBlink {
    /// GNOME's and GTK's defaults.
    fn default() -> Self {
        CursorBlink {
            enabled: true,
            period: std::time::Duration::from_millis(1200),
            timeout: Some(std::time::Duration::from_secs(10)),
        }
    }
}

/// The appearance of the window, as defined by the operating system.
///
/// On macOS, this corresponds to named [`NSAppearance`](https://developer.apple.com/documentation/appkit/nsappearance)
/// values.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub enum WindowAppearance {
    /// A light appearance.
    ///
    /// On macOS, this corresponds to the `aqua` appearance.
    #[default]
    Light,

    /// A light appearance with vibrant colors.
    ///
    /// On macOS, this corresponds to the `NSAppearanceNameVibrantLight` appearance.
    VibrantLight,

    /// A dark appearance.
    ///
    /// On macOS, this corresponds to the `darkAqua` appearance.
    Dark,

    /// A dark appearance with vibrant colors.
    ///
    /// On macOS, this corresponds to the `NSAppearanceNameVibrantDark` appearance.
    VibrantDark,
}

/// The appearance of the background of the window itself, when there is
/// no content or the content is transparent.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub enum WindowBackgroundAppearance {
    /// Opaque.
    ///
    /// This lets the window manager know that content behind this
    /// window does not need to be drawn.
    ///
    /// Actual color depends on the system and themes should define a fully
    /// opaque background color instead.
    #[default]
    Opaque,
    /// Plain alpha transparency.
    Transparent,
    /// Transparency, but the contents behind the window are blurred.
    ///
    /// Not always supported.
    Blurred,
}

/// The options that can be configured for a file dialog prompt
#[derive(Clone, Debug)]
pub struct PathPromptOptions {
    /// Should the prompt allow files to be selected?
    pub files: bool,
    /// Should the prompt allow directories to be selected?
    pub directories: bool,
    /// Should the prompt allow multiple files to be selected?
    pub multiple: bool,
    /// The prompt to show to a user when selecting a path
    pub prompt: Option<SharedString>,
}

/// A kind of file a file dialog offers to show alone: `.jar` for mods, say.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileType {
    /// What the dialog calls it: "Mods".
    pub name: SharedString,
    /// The extensions it takes, without their dots; none takes every file.
    pub extensions: Vec<SharedString>,
}

impl FileType {
    /// Files called `name` in the dialog, ending in one of `extensions`
    /// (`["zip"]`), in capitals or not.
    pub fn new<E: Into<SharedString>>(
        name: impl Into<SharedString>,
        extensions: impl IntoIterator<Item = E>,
    ) -> Self {
        FileType {
            name: name.into(),
            extensions: extensions.into_iter().map(Into::into).collect(),
        }
    }

    /// Every file, for a last choice after the others: "All files".
    pub fn any(name: impl Into<SharedString>) -> Self {
        FileType {
            name: name.into(),
            extensions: Vec::new(),
        }
    }

    /// The glob patterns it matches. Dialogs match them by case, so a
    /// letter is given both ways: `*.[jJ][aA][rR]`.
    pub fn patterns(&self) -> Vec<String> {
        if self.extensions.is_empty() {
            return vec!["*".into()];
        }
        let either = |c: char| match c.is_ascii_alphabetic() {
            true => format!("[{}{}]", c.to_ascii_lowercase(), c.to_ascii_uppercase()),
            false => c.to_string(),
        };
        self.extensions
            .iter()
            .map(|extension| {
                let extension = extension.trim_start_matches('.');
                format!("*.{}", extension.chars().map(either).collect::<String>())
            })
            .collect()
    }
}

/// What the window hears of the pointer it asked to hold
/// ([`crate::Window::lock_pointer`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PointerLockEvent {
    /// It's held, and hidden.
    Locked,
    /// It moved, while it's held.
    Moved {
        /// How far, as the pointer would have gone: faster for a quicker
        /// movement, as the desktop's pointer speed is set.
        by: Point<Pixels>,
        /// How far the mouse itself says it went, for raw input.
        raw: Point<Pixels>,
    },
    /// The desktop let it go: the window lost the keyboard, say. It isn't
    /// held again until the window asks.
    Unlocked,
}

/// The style of the cursor (pointer)
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CursorStyle {
    /// The default cursor
    #[default]
    Arrow,

    /// A text input cursor
    /// corresponds to the CSS cursor value `text`
    IBeam,

    /// A crosshair cursor
    /// corresponds to the CSS cursor value `crosshair`
    Crosshair,

    /// A closed hand cursor
    /// corresponds to the CSS cursor value `grabbing`
    ClosedHand,

    /// An open hand cursor
    /// corresponds to the CSS cursor value `grab`
    OpenHand,

    /// A pointing hand cursor
    /// corresponds to the CSS cursor value `pointer`
    PointingHand,

    /// A resize left cursor
    /// corresponds to the CSS cursor value `w-resize`
    ResizeLeft,

    /// A resize right cursor
    /// corresponds to the CSS cursor value `e-resize`
    ResizeRight,

    /// A resize cursor to the left and right
    /// corresponds to the CSS cursor value `ew-resize`
    ResizeLeftRight,

    /// A resize up cursor
    /// corresponds to the CSS cursor value `n-resize`
    ResizeUp,

    /// A resize down cursor
    /// corresponds to the CSS cursor value `s-resize`
    ResizeDown,

    /// A resize cursor directing up and down
    /// corresponds to the CSS cursor value `ns-resize`
    ResizeUpDown,

    /// A resize cursor directing up-left and down-right
    /// corresponds to the CSS cursor value `nesw-resize`
    ResizeUpLeftDownRight,

    /// A resize cursor directing up-right and down-left
    /// corresponds to the CSS cursor value `nwse-resize`
    ResizeUpRightDownLeft,

    /// A cursor indicating that the item/column can be resized horizontally.
    /// corresponds to the CSS cursor value `col-resize`
    ResizeColumn,

    /// A cursor indicating that the item/row can be resized vertically.
    /// corresponds to the CSS cursor value `row-resize`
    ResizeRow,

    /// A text input cursor for vertical layout
    /// corresponds to the CSS cursor value `vertical-text`
    IBeamCursorForVerticalLayout,

    /// A cursor indicating that the operation is not allowed
    /// corresponds to the CSS cursor value `not-allowed`
    OperationNotAllowed,

    /// A cursor indicating that the operation will result in a link
    /// corresponds to the CSS cursor value `alias`
    DragLink,

    /// A cursor indicating that the operation will result in a copy
    /// corresponds to the CSS cursor value `copy`
    DragCopy,

    /// A cursor indicating that the operation will result in a context menu
    /// corresponds to the CSS cursor value `context-menu`
    ContextualMenu,

    /// Hide the cursor
    None,
}

/// A clipboard item that should be copied to the clipboard
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClipboardItem {
    entries: Vec<ClipboardEntry>,
}

/// Either a ClipboardString or a ClipboardImage
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ClipboardEntry {
    /// A string entry
    String(ClipboardString),
    /// An image entry
    Image(Image),
}

impl ClipboardItem {
    /// Create a new ClipboardItem::String with no associated metadata
    pub fn new_string(text: String) -> Self {
        Self {
            entries: vec![ClipboardEntry::String(ClipboardString::new(text))],
        }
    }

    /// Create a new ClipboardItem::String with the given text and associated metadata
    pub fn new_string_with_metadata(text: String, metadata: String) -> Self {
        Self {
            entries: vec![ClipboardEntry::String(ClipboardString {
                text,
                metadata: Some(metadata),
            })],
        }
    }

    /// Create a new ClipboardItem::Image with the given image with no associated metadata
    pub fn new_image(image: &Image) -> Self {
        Self {
            entries: vec![ClipboardEntry::Image(image.clone())],
        }
    }

    /// Concatenates together all the ClipboardString entries in the item.
    /// Returns None if there were no ClipboardString entries.
    pub fn text(&self) -> Option<String> {
        let mut answer = String::new();
        let mut any_entries = false;

        for entry in self.entries.iter() {
            if let ClipboardEntry::String(ClipboardString { text, metadata: _ }) = entry {
                answer.push_str(text);
                any_entries = true;
            }
        }

        if any_entries { Some(answer) } else { None }
    }

    /// If this item is one ClipboardEntry::String, returns its metadata.
    pub fn metadata(&self) -> Option<&String> {
        match self.entries().first() {
            Some(ClipboardEntry::String(clipboard_string)) if self.entries.len() == 1 => {
                clipboard_string.metadata.as_ref()
            }
            _ => None,
        }
    }

    /// Get the item's entries
    pub fn entries(&self) -> &[ClipboardEntry] {
        &self.entries
    }
}

impl From<ClipboardString> for ClipboardEntry {
    fn from(value: ClipboardString) -> Self {
        Self::String(value)
    }
}

impl From<String> for ClipboardEntry {
    fn from(value: String) -> Self {
        Self::from(ClipboardString::from(value))
    }
}

impl From<Image> for ClipboardEntry {
    fn from(value: Image) -> Self {
        Self::Image(value)
    }
}

impl From<ClipboardEntry> for ClipboardItem {
    fn from(value: ClipboardEntry) -> Self {
        Self {
            entries: vec![value],
        }
    }
}

impl From<String> for ClipboardItem {
    fn from(value: String) -> Self {
        Self::from(ClipboardEntry::from(value))
    }
}

impl From<Image> for ClipboardItem {
    fn from(value: Image) -> Self {
        Self::from(ClipboardEntry::from(value))
    }
}

/// One of the editor's supported image formats (e.g. PNG, JPEG) - used when dealing with images in the clipboard
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum ImageFormat {
    /// .png
    Png,
    /// .jpeg or .jpg
    Jpeg,
    /// .webp
    Webp,
    /// .gif
    Gif,
    /// .svg
    Svg,
    /// .bmp
    Bmp,
    /// .tif or .tiff
    Tiff,
}

impl ImageFormat {
    /// Each of them, from most to least likely to be pasted.
    pub const ALL: [Self; 7] = [
        Self::Png,
        Self::Jpeg,
        Self::Webp,
        Self::Gif,
        Self::Svg,
        Self::Bmp,
        Self::Tiff,
    ];

    /// Returns the mime type for the ImageFormat
    pub const fn mime_type(self) -> &'static str {
        match self {
            ImageFormat::Png => "image/png",
            ImageFormat::Jpeg => "image/jpeg",
            ImageFormat::Webp => "image/webp",
            ImageFormat::Gif => "image/gif",
            ImageFormat::Svg => "image/svg+xml",
            ImageFormat::Bmp => "image/bmp",
            ImageFormat::Tiff => "image/tiff",
        }
    }
}

/// An image, with a format and certain bytes
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    /// The image format the bytes represent (e.g. PNG)
    pub format: ImageFormat,
    /// The raw image bytes
    pub bytes: Vec<u8>,
    /// The unique ID for the image
    id: u64,
}

impl Hash for Image {
    fn hash<H: Hasher>(&self, state: &mut H) {
        state.write_u64(self.id);
    }
}

impl Image {
    /// An empty image containing no data
    pub fn empty() -> Self {
        Self::from_bytes(ImageFormat::Png, Vec::new())
    }

    /// Create an image from a format and bytes
    pub fn from_bytes(format: ImageFormat, bytes: Vec<u8>) -> Self {
        Self {
            id: hash(&bytes),
            format,
            bytes,
        }
    }

    /// Get this image's ID
    pub fn id(&self) -> u64 {
        self.id
    }

    /// Use the Skaera `remove_asset` API to drop this image, if possible.
    pub fn remove_asset(self: Arc<Self>, cx: &mut App) {
        ImageSource::Image(self).remove_asset(cx);
    }

    /// Convert the clipboard image to an `ImageData` object, at full size
    /// (an SVG at its own size), decoded in a sandboxed worker: an `Image`'s
    /// bytes come from the clipboard, a file or the network.
    pub fn to_image_data(&self, _svg_renderer: SvgRenderer) -> Result<Arc<RenderImage>> {
        let decoded = crate::decode_image(&self.bytes, crate::DecodeTarget::ORIGINAL)
            .map_err(|error| anyhow::anyhow!("{error}"))?;
        Ok(Arc::new(RenderImage::from(decoded)))
    }

    /// Get the format of the clipboard image
    pub fn format(&self) -> ImageFormat {
        self.format
    }

    /// Get the raw bytes of the clipboard image
    pub fn bytes(&self) -> &[u8] {
        self.bytes.as_slice()
    }
}

/// A clipboard item that should be copied to the clipboard
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClipboardString {
    pub(crate) text: String,
    pub(crate) metadata: Option<String>,
}

impl ClipboardString {
    /// Create a new clipboard string with the given text
    pub fn new(text: String) -> Self {
        Self {
            text,
            metadata: None,
        }
    }

    /// Get the text of the clipboard string
    pub fn text(&self) -> &String {
        &self.text
    }
}

impl From<String> for ClipboardString {
    fn from(value: String) -> Self {
        Self {
            text: value,
            metadata: None,
        }
    }
}
