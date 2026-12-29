use crate::collections::HashMap;
use crate::{
    AnyWindowHandle, AtlasKey, AtlasTextureId, AtlasTile, Bounds, Decorations,
    DispatchEventResult, GpuSpecs, Pixels, PlatformAtlas, PlatformDisplay, PlatformInput, PlatformInputHandler, PlatformWindow,
    Point, RequestFrameOptions, Size, TestPlatform, TileId, Tiling,
    WindowAppearance, WindowBackgroundAppearance, WindowBounds, WindowControlArea,
    WindowDecorations, WindowParams,
};
use parking_lot::Mutex;
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use std::{
    rc::{Rc, Weak},
    sync::{self, Arc},
};

pub(crate) struct TestWindowState {
    pub(crate) bounds: Bounds<Pixels>,
    /// What the system keeps under it, such as for a keyboard.
    pub(crate) kept_below: Pixels,
    pub(crate) keyboard_slide: crate::platform::KeyboardSlide,
    /// As the window last asked for them.
    pub(crate) slides_keyboard: bool,
    pub(crate) holds_keyboard: bool,
    /// How many of the screen's pixels a point is.
    pub(crate) scale: f32,
    pub(crate) types_on_screen: bool,
    pub(crate) handle: AnyWindowHandle,
    display: Rc<dyn PlatformDisplay>,
    pub(crate) title: Option<String>,
    platform: Weak<TestPlatform>,
    sprite_atlas: Arc<dyn PlatformAtlas>,
    pub(crate) should_close_handler: Option<Box<dyn FnMut() -> bool>>,
    hit_test_window_control_callback: Option<Box<dyn FnMut() -> Option<WindowControlArea>>>,
    input_callback: Option<Box<dyn FnMut(PlatformInput) -> DispatchEventResult>>,
    active_status_change_callback: Option<Box<dyn FnMut(bool)>>,
    hover_status_change_callback: Option<Box<dyn FnMut(bool)>>,
    pointer_lock_callback: Option<Box<dyn FnMut(crate::PointerLockEvent)>>,
    /// It asked for the pointer to be held, and where it last let it go.
    pub(crate) pointer_lock: bool,
    pub(crate) pointer_let_go: Option<Point<Pixels>>,
    pub(crate) keeps_screen_on: bool,
    /// What a finger was to feel.
    pub(crate) haptics: Vec<crate::Haptic>,
    pub(crate) hidden: bool,
    /// A compositor that can carry windows, and who hears of the drag.
    pub(crate) carries_windows: bool,
    pub(crate) window_drag: Option<Rc<dyn Fn(crate::WindowDrag)>>,
    resize_callback: Option<Box<dyn FnMut(Size<Pixels>, f32)>>,
    moved_callback: Option<Box<dyn FnMut()>>,
    display_colour: crate::DisplayColour,
    display_colour_callback: Option<Box<dyn FnMut()>>,
    input_handler: Option<PlatformInputHandler>,
    is_fullscreen: bool,
    /// It draws its own title bar, as it asked to.
    own_decorations: bool,
    /// The accessibility tree, as a screen reader would have it:
    /// accessibility is switched on for test windows.
    pub(crate) a11y_nodes: std::collections::HashMap<accesskit::NodeId, accesskit::Node>,
    /// The node the tree says has the keyboard focus.
    pub(crate) a11y_focus: Option<accesskit::NodeId>,
}

#[derive(Clone)]
pub(crate) struct TestWindow(pub(crate) Rc<Mutex<TestWindowState>>);

impl HasWindowHandle for TestWindow {
    fn window_handle(
        &self,
    ) -> Result<raw_window_handle::WindowHandle<'_>, raw_window_handle::HandleError> {
        unimplemented!("Test Windows are not backed by a real platform window")
    }
}

impl HasDisplayHandle for TestWindow {
    fn display_handle(
        &self,
    ) -> Result<raw_window_handle::DisplayHandle<'_>, raw_window_handle::HandleError> {
        unimplemented!("Test Windows are not backed by a real platform window")
    }
}

impl TestWindow {
    pub fn new(
        handle: AnyWindowHandle,
        params: WindowParams,
        platform: Weak<TestPlatform>,
        display: Rc<dyn PlatformDisplay>,
    ) -> Self {
        Self(Rc::new(Mutex::new(TestWindowState {
            bounds: params.bounds,
            kept_below: Pixels::ZERO,
            keyboard_slide: Rc::default(),
            slides_keyboard: false,
            holds_keyboard: false,
            scale: 2.,
            types_on_screen: false,
            display,
            platform,
            handle,
            sprite_atlas: Arc::new(TestAtlas::new()),
            title: Default::default(),
            should_close_handler: None,
            hit_test_window_control_callback: None,
            input_callback: None,
            active_status_change_callback: None,
            hover_status_change_callback: None,
            pointer_lock_callback: None,
            pointer_lock: false,
            pointer_let_go: None,
            keeps_screen_on: false,
            haptics: Vec::new(),
            hidden: false,
            carries_windows: false,
            window_drag: None,
            resize_callback: None,
            moved_callback: None,
            display_colour: crate::DisplayColour::SDR,
            display_colour_callback: None,
            input_handler: None,
            is_fullscreen: false,
            own_decorations: false,
            a11y_nodes: Default::default(),
            a11y_focus: None,
        })))
    }

    pub fn simulate_resize(&mut self, size: Size<Pixels>) {
        let scale_factor = self.scale_factor();
        let mut lock = self.0.lock();
        let Some(mut callback) = lock.resize_callback.take() else {
            return;
        };
        lock.bounds.size = size;
        drop(lock);
        callback(size, scale_factor);
        self.0.lock().resize_callback = Some(callback);
    }

    /// The pointer entering (`true`) or leaving the window.
    pub(crate) fn simulate_hover(&self, hovered: bool) {
        let Some(mut callback) = self.0.lock().hover_status_change_callback.take() else {
            return;
        };
        callback(hovered);
        self.0.lock().hover_status_change_callback = Some(callback);
    }

    /// The compositor holding the pointer, moving it, or letting it go.
    pub(crate) fn simulate_pointer_lock(&self, event: crate::PointerLockEvent) {
        let Some(mut callback) = self.0.lock().pointer_lock_callback.take() else {
            return;
        };
        if event == crate::PointerLockEvent::Unlocked {
            self.0.lock().pointer_lock = false;
        }
        callback(event);
        self.0.lock().pointer_lock_callback = Some(callback);
    }

    /// The window moving to a display that shows `colour`, as the
    /// compositor's colour-management feedback would say.
    pub(crate) fn simulate_display_colour(&self, colour: crate::DisplayColour) {
        let mut lock = self.0.lock();
        lock.display_colour = colour;
        let Some(mut callback) = lock.display_colour_callback.take() else {
            return;
        };
        drop(lock);
        callback();
        self.0.lock().display_colour_callback = Some(callback);
    }

    pub(crate) fn simulate_active_status_change(&self, active: bool) {
        let mut lock = self.0.lock();
        let Some(mut callback) = lock.active_status_change_callback.take() else {
            return;
        };
        drop(lock);
        callback(active);
        self.0.lock().active_status_change_callback = Some(callback);
    }

    pub fn simulate_input(&mut self, event: PlatformInput) -> bool {
        let mut lock = self.0.lock();
        let Some(mut callback) = lock.input_callback.take() else {
            return false;
        };
        drop(lock);
        let result = callback(event);
        self.0.lock().input_callback = Some(callback);
        !result.propagate
    }
}

impl PlatformWindow for TestWindow {
    fn allows_backdrop(&self) -> bool {
        true
    }

    fn start_window_drag(&self, heard: Box<dyn Fn(crate::WindowDrag)>) -> bool {
        let mut state = self.0.lock();
        let starts = state.carries_windows && state.window_drag.is_none();
        if starts {
            state.window_drag = Some(heard.into());
        }
        starts
    }

    fn hide(&self) {
        self.0.lock().hidden = true;
    }

    fn bounds(&self) -> Bounds<Pixels> {
        self.0.lock().bounds
    }

    // As though a screen reader were listening, so tests can read
    // the tree.
    fn a11y_init(&self, callbacks: crate::A11yCallbacks) {
        if let Some(tree) = (callbacks.activation)() {
            self.a11y_tree_update(crate::A11yUpdate::new(tree, None));
        }
    }

    fn a11y_tree_update(&self, update: crate::A11yUpdate) {
        let tree_update = update.into_tree_update();
        // As an AccessKit adapter applies it: the nodes new or changed
        // replace their old selves, and what the root no longer reaches is
        // gone. What AccessKit would panic on panics here too.
        let mut state = self.0.lock();
        let updated: Vec<accesskit::NodeId> = tree_update.nodes.iter().map(|(id, _)| *id).collect();
        state.a11y_nodes.extend(tree_update.nodes);
        let root = crate::window::a11y::ROOT_NODE_ID;
        let mut reached = std::collections::HashSet::new();
        let mut to_visit = vec![root];
        while let Some(id) = to_visit.pop() {
            let node = state
                .a11y_nodes
                .get(&id)
                .unwrap_or_else(|| panic!("a11y update refers to {id:?}, not in the tree"));
            assert!(reached.insert(id), "a11y node {id:?} has two parents");
            to_visit.extend(node.children().iter().copied());
        }
        for id in updated {
            assert!(reached.contains(&id), "a11y update has {id:?}, not in the tree");
        }
        state.a11y_nodes.retain(|id, _| reached.contains(id));
        assert!(reached.contains(&tree_update.focus), "a11y focus not in the tree");
        state.a11y_focus = Some(tree_update.focus);
    }

    fn window_bounds(&self) -> WindowBounds {
        WindowBounds::Windowed(self.bounds())
    }

    fn is_maximized(&self) -> bool {
        false
    }

    fn types_on_screen(&self) -> bool {
        self.0.lock().types_on_screen
    }

    fn kept_below(&self) -> Pixels {
        self.0.lock().kept_below
    }

    fn keyboard_slide(&self) -> crate::platform::KeyboardSlide {
        self.0.lock().keyboard_slide.clone()
    }

    fn slide_keyboard(&self, once: bool) {
        self.0.lock().slides_keyboard = once;
    }

    fn hold_keyboard(&self, held: bool) {
        self.0.lock().holds_keyboard = held;
    }

    fn content_size(&self) -> Size<Pixels> {
        self.bounds().size
    }

    fn resize(&mut self, size: Size<Pixels>) {
        let mut lock = self.0.lock();
        lock.bounds.size = size;
    }

    fn scale_factor(&self) -> f32 {
        self.0.lock().scale
    }

    fn appearance(&self) -> WindowAppearance {
        WindowAppearance::Light
    }

    fn display(&self) -> Option<std::rc::Rc<dyn crate::PlatformDisplay>> {
        Some(self.0.lock().display.clone())
    }

    fn mouse_position(&self) -> Point<Pixels> {
        Point::default()
    }

    fn modifiers(&self) -> crate::Modifiers {
        crate::Modifiers::default()
    }

    fn capslock(&self) -> crate::Capslock {
        crate::Capslock::default()
    }

    fn set_input_handler(&mut self, input_handler: PlatformInputHandler) {
        self.0.lock().input_handler = Some(input_handler);
    }

    fn take_input_handler(&mut self) -> Option<PlatformInputHandler> {
        self.0.lock().input_handler.take()
    }

    fn activate(&self) {
        self.0
            .lock()
            .platform
            .upgrade()
            .unwrap()
            .set_active_window(Some(self.clone()))
    }

    fn is_active(&self) -> bool {
        false
    }

    fn is_hovered(&self) -> bool {
        false
    }

    fn set_title(&mut self, title: &str) {
        self.0.lock().title = Some(title.to_owned());
    }

    fn set_app_id(&mut self, _app_id: &str) {}

    fn set_background_appearance(&self, _background: WindowBackgroundAppearance) {}

    fn minimize(&self) {
        unimplemented!()
    }

    fn zoom(&self) {
        unimplemented!()
    }

    fn toggle_fullscreen(&self) {
        let mut lock = self.0.lock();
        lock.is_fullscreen = !lock.is_fullscreen;
    }

    fn request_decorations(&self, decorations: WindowDecorations) {
        self.0.lock().own_decorations = matches!(decorations, WindowDecorations::Client);
    }

    fn window_decorations(&self) -> Decorations {
        match self.0.lock().own_decorations {
            true => Decorations::Client {
                tiling: Tiling::default(),
            },
            false => Decorations::Server,
        }
    }

    fn is_fullscreen(&self) -> bool {
        self.0.lock().is_fullscreen
    }

    fn on_request_frame(&self, _callback: Box<dyn FnMut(RequestFrameOptions)>) {}

    fn on_input(&self, callback: Box<dyn FnMut(crate::PlatformInput) -> DispatchEventResult>) {
        self.0.lock().input_callback = Some(callback)
    }

    fn on_active_status_change(&self, callback: Box<dyn FnMut(bool)>) {
        self.0.lock().active_status_change_callback = Some(callback)
    }

    fn on_hover_status_change(&self, callback: Box<dyn FnMut(bool)>) {
        self.0.lock().hover_status_change_callback = Some(callback)
    }

    fn on_pointer_lock(&self, callback: Box<dyn FnMut(crate::PointerLockEvent)>) {
        self.0.lock().pointer_lock_callback = Some(callback)
    }

    fn lock_pointer(&self) -> bool {
        self.0.lock().pointer_lock = true;
        true
    }

    fn unlock_pointer(&self, to: Option<Point<Pixels>>) {
        let mut lock = self.0.lock();
        lock.pointer_lock = false;
        lock.pointer_let_go = to;
    }

    fn haptic(&self, what: crate::Haptic, _strength: f32) {
        self.0.lock().haptics.push(what);
    }

    fn keep_screen_on(&self, on: bool) -> bool {
        self.0.lock().keeps_screen_on = on;
        true
    }

    fn on_resize(&self, callback: Box<dyn FnMut(Size<Pixels>, f32)>) {
        self.0.lock().resize_callback = Some(callback)
    }

    fn on_moved(&self, callback: Box<dyn FnMut()>) {
        self.0.lock().moved_callback = Some(callback)
    }

    fn on_should_close(&self, callback: Box<dyn FnMut() -> bool>) {
        self.0.lock().should_close_handler = Some(callback);
    }

    fn on_close(&self, _callback: Box<dyn FnOnce()>) {}

    fn on_hit_test_window_control(&self, callback: Box<dyn FnMut() -> Option<WindowControlArea>>) {
        self.0.lock().hit_test_window_control_callback = Some(callback);
    }

    fn on_appearance_changed(&self, _callback: Box<dyn FnMut()>) {}

    fn display_colour(&self) -> crate::DisplayColour {
        self.0.lock().display_colour
    }

    fn on_display_colour_changed(&self, callback: Box<dyn FnMut()>) {
        self.0.lock().display_colour_callback = Some(callback);
    }

    fn draw(&self, _scene: &crate::Scene) {}

    fn sprite_atlas(&self) -> sync::Arc<dyn crate::PlatformAtlas> {
        self.0.lock().sprite_atlas.clone()
    }

    fn as_test(&mut self) -> Option<&mut TestWindow> {
        Some(self)
    }

    fn show_window_menu(&self, _position: Point<Pixels>) {
        unimplemented!()
    }

    /// Nothing to move in a test; the window still marks the press spent
    /// (`Window::press_moved_window`), as tests of header drags check.
    fn start_window_move(&self) {}

    fn update_ime_position(&self, _bounds: Bounds<Pixels>) {}

    fn gpu_specs(&self) -> Option<GpuSpecs> {
        None
    }
}

pub(crate) struct TestAtlasState {
    next_id: u32,
    tiles: HashMap<AtlasKey, AtlasTile>,
}

pub(crate) struct TestAtlas(Mutex<TestAtlasState>);

impl TestAtlas {
    pub fn new() -> Self {
        TestAtlas(Mutex::new(TestAtlasState {
            next_id: 0,
            tiles: HashMap::default(),
        }))
    }
}

impl PlatformAtlas for TestAtlas {
    fn get_or_insert_with<'a>(
        &self,
        key: &crate::AtlasKey,
        build: &mut dyn FnMut() -> anyhow::Result<
            Option<(Size<crate::DevicePixels>, std::borrow::Cow<'a, [u8]>)>,
        >,
    ) -> anyhow::Result<Option<crate::AtlasTile>> {
        let state = self.0.lock();
        if let Some(tile) = state.tiles.get(key) {
            return Ok(Some(tile.clone()));
        }
        drop(state);

        let Some((size, _)) = build()? else {
            return Ok(None);
        };

        let mut state = self.0.lock();
        state.next_id += 1;
        let texture_id = state.next_id;
        state.next_id += 1;
        let tile_id = state.next_id;

        state.tiles.insert(
            key.clone(),
            crate::AtlasTile {
                texture_id: AtlasTextureId {
                    index: texture_id,
                    kind: crate::AtlasTextureKind::Monochrome,
                },
                tile_id: TileId(tile_id),
                padding: 0,
                bounds: crate::Bounds {
                    origin: Point::default(),
                    size,
                },
            },
        );

        Ok(Some(state.tiles[key].clone()))
    }

    fn remove(&self, key: &AtlasKey) {
        let mut state = self.0.lock();
        state.tiles.remove(key);
    }
}
