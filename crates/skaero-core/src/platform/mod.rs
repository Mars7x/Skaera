//! The seam between Skaero's core and the platform it runs on: the traits a
//! platform backend implements, and what the core hands it to draw.
//!
//! The core (`skaero-core`) knows nothing of Wayland or of the GPU. It
//! drives an app through these traits:
//!
//! - [`Platform`]: the app's side of the desktop: its event loop and
//!   executors ([`PlatformDispatcher`]), windows, displays, the clipboard,
//!   file choosers and opening links, credentials, the keyboard layout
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
//! Skaero's own backends are crates of their own: `skaero-wayland` (the
//! Wayland platform, with a headless fallback) and `skaero-render` (the
//! Blade/Vulkan renderer the Wayland windows draw with). The `skaero`
//! facade wires them in, so apps never name them. The test platform, which
//! `TestAppContext` runs on, is here in the core, as is
//! [`CosmicTextSystem`], the text system any platform can use.
//!
//! The types apps use (window options, cursors, the clipboard's items and
//! so on) are defined here too and re-exported at the crate root, where
//! apps name them; the traits and the renderer's types are only here.

mod app_menu;
mod display_colour;
mod keyboard;
#[cfg(any(test, feature = "test-support"))]
mod test;

use crate::{
    Action, AnyWindowHandle, App, AsyncWindowContext, BackgroundExecutor, Bounds, Capslock,
    DEFAULT_WINDOW_SIZE, DevicePixels, Font, FontId, FontMetrics, FontRun, ForegroundExecutor,
    GlyphId, GpuSpecs, ImageSource, Keymap, LineLayout, Modifiers, Pixels, PlatformInput, Point,
    RenderImage, ShapedGlyph, ShapedRun, SharedString, Size, SvgRenderer, SystemWindowTab, Task,
    TaskLabel, Window, WindowControlArea, hash, point, px, size,
};
use anyhow::Result;
use async_task::Runnable;
use futures::channel::oneshot;
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use schemars::JsonSchema;
use seahash::SeaHasher;
use serde::{Deserialize, Serialize};
use smallvec::SmallVec;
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
use strum::EnumIter;
use uuid::Uuid;

pub use app_menu::*;
pub use display_colour::DisplayColour;
pub use keyboard::*;
#[cfg(any(test, feature = "test-support"))]
pub(crate) use test::*;

#[cfg(any(test, feature = "test-support"))]
pub use test::{TestDispatcher, TestScreenCaptureSource, TestScreenCaptureStream};

// The renderer's side of the seam, defined with the scene and the text
// system they belong to.
pub use crate::render::scene::{
    Backdrop, DrawOrder, MonochromeSprite, PaintSurface, PathId, PathVertex, PolychromeSprite,
    PrimitiveBatch, Quad, Scene, Shadow, Underline,
};
pub use crate::text::{RenderGlyphParams, cosmic::CosmicTextSystem};
pub use crate::util::ResultExt;
pub use crate::{app::RenderImageParams, render::RenderSvgParams, window::DispatchEventResult};

/// The app's side of the desktop, which the core runs an app on: the event
/// loop and executors, windows and displays, the clipboard, file choosers,
/// links and credentials. Skaero's is `skaero-wayland`'s; tests run on the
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
    /// Quits and starts the app again (`binary_path`, or the running
    /// executable).
    fn restart(&self, binary_path: Option<PathBuf>);
    /// Brings the app forward.
    fn activate(&self, ignoring_other_apps: bool);
    /// Hides the app (macOS legacy; a no-op on Linux).
    fn hide(&self);
    /// Hides other apps (macOS legacy; a no-op on Linux).
    fn hide_other_apps(&self);
    /// Shows other apps again (macOS legacy; a no-op on Linux).
    fn unhide_other_apps(&self);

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

    /// Whether screens can be captured (never, in Skaero).
    fn is_screen_capture_supported(&self) -> bool {
        false
    }
    /// The screens that can be captured.
    fn screen_capture_sources(
        &self,
    ) -> oneshot::Receiver<anyhow::Result<Vec<Rc<dyn ScreenCaptureSource>>>> {
        let (sources_tx, sources_rx) = oneshot::channel();
        sources_tx
            .send(Err(anyhow::anyhow!(
                "Skaero does not support screen capture"
            )))
            .ok();
        sources_rx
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
    /// Registers the app for a URL scheme.
    fn register_url_scheme(&self, url: &str) -> Task<Result<()>>;

    /// Asks the user for files or folders to open (the desktop's file
    /// chooser).
    fn prompt_for_paths(
        &self,
        options: PathPromptOptions,
    ) -> oneshot::Receiver<Result<Option<Vec<PathBuf>>>>;
    /// Asks the user where to save a file.
    fn prompt_for_new_path(
        &self,
        directory: &Path,
        suggested_name: Option<&str>,
    ) -> oneshot::Receiver<Result<Option<PathBuf>>>;
    /// Whether one file chooser can pick files and folders together.
    fn can_select_mixed_files_and_dirs(&self) -> bool;
    /// Shows a file in the file manager.
    fn reveal_path(&self, path: &Path);
    /// Opens a file in the app the desktop picks for it.
    fn open_with_system(&self, path: &Path);

    /// Called as the app quits.
    fn on_quit(&self, callback: Box<dyn FnMut()>);
    /// Called when the app is started again while it runs.
    fn on_reopen(&self, callback: Box<dyn FnMut()>);

    /// Sets the app's menus.
    fn set_menus(&self, menus: Vec<Menu>, keymap: &Keymap);
    /// The app's menus as set.
    fn get_menus(&self) -> Option<Vec<OwnedMenu>> {
        None
    }

    /// Sets a dock menu (macOS legacy).
    fn set_dock_menu(&self, menu: Vec<MenuItem>, keymap: &Keymap);
    /// Runs a dock menu item (macOS legacy).
    fn perform_dock_menu_action(&self, _action: usize) {}
    /// Adds a file to the desktop's recent files.
    fn add_recent_document(&self, _path: &Path) {}
    /// Updates a jump list (Windows legacy).
    fn update_jump_list(
        &self,
        _menus: Vec<MenuItem>,
        _entries: Vec<SmallVec<[PathBuf; 2]>>,
    ) -> Vec<SmallVec<[PathBuf; 2]>> {
        Vec::new()
    }
    /// Called with an app menu item's action.
    fn on_app_menu_action(&self, callback: Box<dyn FnMut(&dyn Action)>);
    /// Called before an app menu opens.
    fn on_will_open_app_menu(&self, callback: Box<dyn FnMut()>);
    /// Called to ask whether an app menu item is enabled.
    fn on_validate_app_menu_command(&self, callback: Box<dyn FnMut(&dyn Action) -> bool>);

    /// The platform's name in logs ("Wayland", "Headless").
    fn compositor_name(&self) -> &'static str {
        ""
    }
    /// The running app's executable.
    fn app_path(&self) -> Result<PathBuf>;
    /// An executable shipped beside the app's own.
    fn path_for_auxiliary_executable(&self, name: &str) -> Result<PathBuf>;

    /// Sets the pointer's shape.
    fn set_cursor_style(&self, style: CursorStyle);
    /// Whether scrollbars hide when not in use.
    fn should_auto_hide_scrollbars(&self) -> bool;

    /// Sets the primary selection (middle-click paste).
    fn write_to_primary(&self, item: ClipboardItem);
    /// Copies to the clipboard.
    fn write_to_clipboard(&self, item: ClipboardItem);
    /// The primary selection.
    fn read_from_primary(&self) -> Option<ClipboardItem>;
    /// The clipboard's contents.
    fn read_from_clipboard(&self) -> Option<ClipboardItem>;

    /// Stores a password in the desktop's keyring.
    fn write_credentials(&self, url: &str, username: &str, password: &[u8]) -> Task<Result<()>>;
    /// Reads a password from the desktop's keyring.
    fn read_credentials(&self, url: &str) -> Task<Result<Option<(String, Vec<u8>)>>>;
    /// Removes a password from the desktop's keyring.
    fn delete_credentials(&self, url: &str) -> Task<Result<()>>;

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

    /// Returns a stable identifier for this display that can be persisted and used
    /// across system restarts.
    fn uuid(&self) -> Result<Uuid>;

    /// Get the bounds for this display
    fn bounds(&self) -> Bounds<Pixels>;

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

/// Metadata for a given [ScreenCaptureSource]
#[derive(Clone)]
pub struct SourceMetadata {
    /// Opaque identifier of this screen.
    pub id: u64,
    /// Human-readable label for this source.
    pub label: Option<SharedString>,
    /// Whether this source is the main display.
    pub is_main: Option<bool>,
    /// Video resolution of this source.
    pub resolution: Size<DevicePixels>,
}

/// A source of on-screen video content that can be captured.
pub trait ScreenCaptureSource {
    /// Returns metadata for this source.
    fn metadata(&self) -> Result<SourceMetadata>;

    /// Start capture video from this source, invoking the given callback
    /// with each frame.
    fn stream(
        &self,
        foreground_executor: &ForegroundExecutor,
        frame_callback: Box<dyn Fn(ScreenCaptureFrame) + Send>,
    ) -> oneshot::Receiver<Result<Box<dyn ScreenCaptureStream>>>;
}

/// A video stream captured from a screen.
pub trait ScreenCaptureStream {
    /// Returns metadata for this source.
    fn metadata(&self) -> Result<SourceMetadata>;
}

/// A frame of video captured from a screen. Empty: Skaero doesn't capture
/// screens.
pub struct ScreenCaptureFrame(pub ());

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

/// What a frame request ([`PlatformWindow::on_request_frame`]) asks for.
#[derive(Debug, Copy, Clone, Eq, PartialEq, Default)]
pub struct RequestFrameOptions {
    /// Whether the frame must be presented even if nothing changed.
    pub require_presentation: bool,
    /// Force refresh of all rendering states when true
    pub force_render: bool,
}

/// How far outside a client-decorated window's edge, into its
/// shadow, presses still reach it (to resize it). Further out, the shadow
/// passes them to whatever is behind, as GTK's windows do.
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

/// One window: its size and state, the input it receives, text input
/// through a [`PlatformInputHandler`], and its frames, drawn from the
/// [`Scene`] the core paints ([`PlatformWindow::draw`]) with the sprites
/// rasterized into its [`PlatformAtlas`].
pub trait PlatformWindow: HasWindowHandle + HasDisplayHandle {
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
    /// Shows a native alert, where the platform has one (`None` for
    /// the core to draw its own).
    fn prompt(
        &self,
        level: PromptLevel,
        msg: &str,
        detail: Option<&str>,
        answers: &[PromptButton],
    ) -> Option<oneshot::Receiver<usize>>;
    /// Brings the window forward.
    fn activate(&self);
    /// Brings the window forward with an activation token another program
    /// handed over (a notification's, say), which the desktop honours
    /// where it would refuse a request of the window's own. Platforms
    /// without such tokens activate as usual.
    fn activate_with_token(&self, _token: String) {
        self.activate();
    }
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
    /// Called after a frame is drawn.
    fn completed_frame(&self) {}
    /// Called when the window needs drawing: for a platform whose frames
    /// are paced by the compositor, which may withhold them from a window it
    /// considers hidden, so the window can still draw and stay current.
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

    // macOS specific methods
    /// Its title (macOS legacy).
    fn get_title(&self) -> String {
        String::new()
    }
    /// Native tabs (macOS legacy).
    fn tabbed_windows(&self) -> Option<Vec<SystemWindowTab>> {
        None
    }
    /// Whether native tabs show (macOS legacy).
    fn tab_bar_visible(&self) -> bool {
        false
    }
    /// Marks it edited (macOS legacy).
    fn set_edited(&mut self, _edited: bool) {}
    /// Opens the emoji picker (macOS legacy).
    fn show_character_palette(&self) {}
    /// Acts on a title bar double click (macOS legacy).
    fn titlebar_double_click(&self) {}
    /// Native tabs (macOS legacy).
    fn on_move_tab_to_new_window(&self, _callback: Box<dyn FnMut()>) {}
    /// Native tabs (macOS legacy).
    fn on_merge_all_windows(&self, _callback: Box<dyn FnMut()>) {}
    /// Native tabs (macOS legacy).
    fn on_select_previous_tab(&self, _callback: Box<dyn FnMut()>) {}
    /// Native tabs (macOS legacy).
    fn on_select_next_tab(&self, _callback: Box<dyn FnMut()>) {}
    /// Native tabs (macOS legacy).
    fn on_toggle_tab_bar(&self, _callback: Box<dyn FnMut()>) {}
    /// Native tabs (macOS legacy).
    fn merge_all_windows(&self) {}
    /// Native tabs (macOS legacy).
    fn move_tab_to_new_window(&self) {}
    /// Native tabs (macOS legacy).
    fn toggle_window_tab_overview(&self) {}
    /// Native tabs (macOS legacy).
    fn set_tabbing_identifier(&self, _identifier: Option<String>) {}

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
    /// What GPU draws it, for logs and bug reports.
    fn gpu_specs(&self) -> Option<GpuSpecs>;

    /// Moves the input method's candidate window to `bounds`.
    fn update_ime_position(&self, _bounds: Bounds<Pixels>);

    /// Initialize the accessibility adapter with callbacks.
    fn a11y_init(&self, _callbacks: A11yCallbacks) {}

    /// Provide a TreeUpdate to the accessibility adapter.
    fn a11y_tree_update(&self, _tree_update: accesskit::TreeUpdate) {}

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

impl From<etagere::AllocId> for TileId {
    fn from(id: etagere::AllocId) -> Self {
        Self(id.serialize())
    }
}

impl From<TileId> for etagere::AllocId {
    fn from(id: TileId) -> Self {
        Self::deserialize(id.0)
    }
}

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

    pub(crate) fn selected_bounds(
        &mut self,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Bounds<Pixels>> {
        let selection = self.handler.selected_text_range(true, window, cx)?;
        self.handler.bounds_for_range(
            if selection.reversed {
                selection.range.start..selection.range.start
            } else {
                selection.range.end..selection.range.end
            },
            window,
            cx,
        )
    }

    /// The character at a point in the window, in UTF-16 offsets.
    pub fn character_index_for_point(&mut self, point: Point<Pixels>) -> Option<usize> {
        self.cx
            .update(|window, cx| self.handler.character_index_for_point(point, window, cx))
            .ok()
            .flatten()
    }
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

    /// Allows a given input context to opt into getting raw key repeats instead of
    /// sending these to the platform.
    /// TODO: Ideally we should be able to set ApplePressAndHoldEnabled in NSUserDefaults
    /// (which is how iTerm does it) but it doesn't seem to work for me.
    #[allow(dead_code)]
    fn apple_press_and_hold_enabled(&mut self) -> bool {
        true
    }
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

    /// Tab group name, allows opening the window as a native tab on macOS 10.12+. Windows with the same tabbing identifier will be grouped together.
    pub tabbing_identifier: Option<String>,

    /// For a popup, the rectangle in its parent it opens from: below it,
    /// right edges aligned, flipped above only when the screen has no room.
    /// Without one, a popup opens down and right of its bounds' origin.
    /// Wayland only.
    pub popup_anchor: Option<Bounds<Pixels>>,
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
                appears_transparent: Default::default(),
                traffic_light_position: Default::default(),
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
            tabbing_identifier: None,
            popup_anchor: None,
        }
    }
}

/// The options that can be configured for a window's titlebar
#[derive(Debug, Default)]
pub struct TitlebarOptions {
    /// The initial title of the window
    pub title: Option<SharedString>,

    /// Should the default system titlebar be hidden to allow for a custom-drawn titlebar? (macOS and Windows only)
    /// Refer to [`WindowOptions::window_decorations`] on Linux
    pub appears_transparent: bool,

    /// The position of the macOS traffic light buttons
    pub traffic_light_position: Option<Point<Pixels>>,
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

/// What kind of prompt styling to show
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum PromptLevel {
    /// A prompt that is shown when the user should be notified of something
    Info,

    /// A prompt that is shown when the user needs to be warned of a potential problem
    Warning,

    /// A prompt that is shown when a critical problem has occurred
    Critical,
}

/// Prompt Button
#[derive(Clone, Debug, PartialEq)]
pub enum PromptButton {
    /// Ok button
    Ok(SharedString),
    /// Cancel button
    Cancel(SharedString),
    /// Other button
    Other(SharedString),
}

impl PromptButton {
    /// Create a button with label
    pub fn new(label: impl Into<SharedString>) -> Self {
        PromptButton::Other(label.into())
    }

    /// Create an Ok button
    pub fn ok(label: impl Into<SharedString>) -> Self {
        PromptButton::Ok(label.into())
    }

    /// Create a Cancel button
    pub fn cancel(label: impl Into<SharedString>) -> Self {
        PromptButton::Cancel(label.into())
    }

    #[allow(dead_code)]
    pub(crate) fn is_cancel(&self) -> bool {
        matches!(self, PromptButton::Cancel(_))
    }

    /// Returns the label of the button
    pub fn label(&self) -> &SharedString {
        match self {
            PromptButton::Ok(label) => label,
            PromptButton::Cancel(label) => label,
            PromptButton::Other(label) => label,
        }
    }
}

impl From<&str> for PromptButton {
    fn from(value: &str) -> Self {
        match value.to_lowercase().as_str() {
            "ok" => PromptButton::Ok("Ok".into()),
            "cancel" => PromptButton::Cancel("Cancel".into()),
            _ => PromptButton::Other(SharedString::from(value.to_owned())),
        }
    }
}

/// The style of the cursor (pointer)
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema, Default)]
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

    /// Create a new ClipboardItem::String with the given text and associated metadata
    pub fn new_string_with_json_metadata<T: Serialize>(text: String, metadata: T) -> Self {
        Self {
            entries: vec![ClipboardEntry::String(
                ClipboardString::new(text).with_json_metadata(metadata),
            )],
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
    #[allow(dead_code)]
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

    /// Get owned versions of the item's entries
    pub fn into_entries(self) -> impl Iterator<Item = ClipboardEntry> {
        self.entries.into_iter()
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
#[derive(Clone, Copy, Debug, Eq, PartialEq, EnumIter, Hash)]
pub enum ImageFormat {
    // Sorted from most to least likely to be pasted into an editor,
    // which matters when we iterate through them trying to see if
    // clipboard content matches them.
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

    /// Returns the ImageFormat for the given mime type
    pub fn from_mime_type(mime_type: &str) -> Option<Self> {
        match mime_type {
            "image/png" => Some(Self::Png),
            "image/jpeg" | "image/jpg" => Some(Self::Jpeg),
            "image/webp" => Some(Self::Webp),
            "image/gif" => Some(Self::Gif),
            "image/svg+xml" => Some(Self::Svg),
            "image/bmp" => Some(Self::Bmp),
            "image/tiff" | "image/tif" => Some(Self::Tiff),
            _ => None,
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

    /// Use the Skaero `use_asset` API to make this image renderable
    pub fn use_render_image(
        self: Arc<Self>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Arc<RenderImage>> {
        ImageSource::Image(self)
            .use_data(None, window, cx)
            .and_then(|result| result.ok())
    }

    /// Use the Skaero `get_asset` API to make this image renderable
    pub fn get_render_image(
        self: Arc<Self>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Arc<RenderImage>> {
        ImageSource::Image(self)
            .get_data(None, window, cx)
            .and_then(|result| result.ok())
    }

    /// Use the Skaero `remove_asset` API to drop this image, if possible.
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

    /// Return a new clipboard item with the metadata replaced by the given metadata,
    /// after serializing it as JSON.
    pub fn with_json_metadata<T: Serialize>(mut self, metadata: T) -> Self {
        self.metadata = Some(serde_json::to_string(&metadata).unwrap());
        self
    }

    /// Get the text of the clipboard string
    pub fn text(&self) -> &String {
        &self.text
    }

    /// Get the owned text of the clipboard string
    pub fn into_text(self) -> String {
        self.text
    }

    /// Get the metadata of the clipboard string, formatted as JSON
    pub fn metadata_json<T>(&self) -> Option<T>
    where
        T: for<'a> Deserialize<'a>,
    {
        self.metadata
            .as_ref()
            .and_then(|m| serde_json::from_str(m).ok())
    }

    #[allow(dead_code)]
    pub(crate) fn text_hash(text: &str) -> u64 {
        let mut hasher = SeaHasher::new();
        text.hash(&mut hasher);
        hasher.finish()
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
