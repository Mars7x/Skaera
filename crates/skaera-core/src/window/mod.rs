use crate::collections::{FxHashMap, FxHashSet};
use crate::util::post_inc;
use crate::util::refineable::Refineable;
use crate::util::{ResultExt, measure};
use crate::{
    Action, AnyDrag, AnyElement, AnyImageCache, AnyTooltip, AnyView, App, AppContext, Arena, Asset,
    AsyncWindowContext, AtlasKey, AvailableSpace, Backdrop, Background, BorderStyle, Bounds,
    BoxShadow, Capslock, Context, Corners, CursorStyle, Decorations, DevicePixels,
    DispatchActionListener, DispatchNodeId, DispatchTree, DisplayId, Edges, Effect, Entity,
    EntityId, EventEmitter, FileDropEvent, FocusDirection, FontId, Global, GlobalElementId,
    GlyphId, GpuSpecs, Hsla, InputHandler, IsZero, KeyBinding, KeyContext, KeyDownEvent, KeyEvent,
    Keystroke, KeystrokeEvent, LayoutId, LineLayoutIndex, Modifiers, ModifiersChangedEvent,
    MonochromeSprite, MouseButton, MouseEvent, MouseMoveEvent, MouseUpEvent, Path, Pixels,
    PlatformAtlas, PlatformDisplay, PlatformInput, PlatformInputHandler, PlatformWindow, Point,
    PolychromeSprite, Quad, Render, RenderGlyphParams, RenderImage,
    RenderImageParams, RenderSvgParams, Replay, ResizeEdge,
    ScaledPixels, Scene, Shadow, SharedString, Size, StrikethroughStyle,
    Style, SubscriberSet, Subscription, TabStopMap, TaffyLayoutEngine, Task, TextShadow, TextStyle,
    TextStyleRefinement, TransformationMatrix, Underline, UnderlineStyle, WindowAppearance,
    WindowBackgroundAppearance, WindowBounds, WindowControls, WindowDecorations, WindowOptions,
    WindowParams, WindowTextSystem, point, prelude::*, px, size, transparent_black,
};
use anyhow::{Context as _, Result, anyhow};
use futures::FutureExt;
use parking_lot::RwLock;
use raw_window_handle::{HandleError, HasDisplayHandle, HasWindowHandle};
use slotmap::SlotMap;
use smallvec::SmallVec;
use std::{
    any::{Any, TypeId},
    borrow::Cow,
    cell::{Cell, RefCell},
    cmp,
    fmt::{Debug, Display},
    hash::{Hash, Hasher},
    marker::PhantomData,
    mem,
    ops::{DerefMut, Range},
    rc::Rc,
    sync::{
        Arc, Weak,
        atomic::{AtomicUsize, Ordering::SeqCst},
    },
    time::Duration,
};

pub(crate) mod a11y;
mod haptics;
pub use haptics::Haptic;
mod moving;
pub(crate) mod shown;
pub(crate) mod slide;
#[cfg(test)]
mod frame_tests;
pub(crate) mod keyboard;
mod pointer_lock;
#[cfg(test)]
mod keyboard_tests;

use self::a11y::{A11y, A11yActiveFlag, A11yPrepaintIndex};
use crate::util::atomic_incr_if_not_zero;
pub use a11y::A11yText;
pub use moving::{Float, Inked, Shapes};
pub(crate) use moving::Picture;

pub(crate) const DEFAULT_WINDOW_SIZE: Size<Pixels> = size(px(1536.), px(864.));

/// Represents the two different phases when dispatching events.
#[derive(Default, Copy, Clone, Debug, Eq, PartialEq)]
pub enum DispatchPhase {
    /// After the capture phase comes the bubble phase, in which mouse event listeners are
    /// invoked front to back and keyboard event listeners are invoked from the focused element
    /// to the root of the element tree. This is the phase you'll most commonly want to use when
    /// registering event listeners.
    #[default]
    Bubble,
    /// During the initial capture phase, mouse event listeners are invoked back to front, and keyboard
    /// listeners are invoked from the root of the tree downward toward the focused element. This phase
    /// is used for special purposes such as clearing the "pressed" state for click events. If
    /// you stop event propagation during this phase, you need to know what you're doing. Handlers
    /// outside of the immediate region may rely on detecting non-local events during this phase.
    Capture,
}

impl DispatchPhase {
    /// Returns true if this represents the "bubble" phase.
    #[inline]
    pub fn bubble(self) -> bool {
        self == DispatchPhase::Bubble
    }

    /// Returns true if this represents the "capture" phase.
    #[inline]
    pub fn capture(self) -> bool {
        self == DispatchPhase::Capture
    }
}

struct WindowInvalidatorInner {
    pub dirty: bool,
    pub waker: Option<Rc<dyn Fn()>>,
    pub draw_phase: DrawPhase,
    pub dirty_views: FxHashSet<EntityId>,
}

#[derive(Clone)]
pub(crate) struct WindowInvalidator {
    inner: Rc<RefCell<WindowInvalidatorInner>>,
}

impl WindowInvalidator {
    pub fn new() -> Self {
        WindowInvalidator {
            inner: Rc::new(RefCell::new(WindowInvalidatorInner {
                dirty: true,
                waker: None,
                draw_phase: DrawPhase::None,
                dirty_views: FxHashSet::default(),
            })),
        }
    }

    pub fn invalidate_view(&self, entity: EntityId, cx: &mut App) -> bool {
        let mut inner = self.inner.borrow_mut();
        inner.dirty_views.insert(entity);
        if inner.draw_phase == DrawPhase::None {
            let woke = !inner.dirty;
            inner.dirty = true;
            let waker = inner.waker.clone().filter(|_| woke);
            drop(inner);
            cx.push_effect(Effect::Notify { emitter: entity });
            if let Some(waker) = waker {
                waker();
            }
            true
        } else {
            false
        }
    }

    pub fn set_waker(&self, waker: Option<Rc<dyn Fn()>>) {
        self.inner.borrow_mut().waker = waker;
    }

    /// Lets the platform know the window wants a frame.
    pub fn wake(&self) {
        let waker = self.inner.borrow().waker.clone();
        if let Some(waker) = waker {
            waker();
        }
    }

    pub fn is_dirty(&self) -> bool {
        self.inner.borrow().dirty
    }

    pub fn set_dirty(&self, dirty: bool) {
        let woke = dirty && !self.inner.borrow().dirty;
        self.inner.borrow_mut().dirty = dirty;
        if woke {
            self.wake();
        }
    }

    pub fn set_phase(&self, phase: DrawPhase) {
        self.inner.borrow_mut().draw_phase = phase
    }

    pub fn take_views(&self) -> FxHashSet<EntityId> {
        mem::take(&mut self.inner.borrow_mut().dirty_views)
    }

    pub fn replace_views(&self, views: FxHashSet<EntityId>) {
        self.inner.borrow_mut().dirty_views = views;
    }

    pub fn not_drawing(&self) -> bool {
        self.inner.borrow().draw_phase == DrawPhase::None
    }

    #[track_caller]
    pub fn debug_assert_paint(&self) {
        debug_assert!(
            matches!(self.inner.borrow().draw_phase, DrawPhase::Paint),
            "this method can only be called during paint"
        );
    }

    #[track_caller]
    pub fn debug_assert_prepaint(&self) {
        debug_assert!(
            matches!(self.inner.borrow().draw_phase, DrawPhase::Prepaint),
            "this method can only be called during request_layout, or prepaint"
        );
    }

    #[track_caller]
    pub fn debug_assert_paint_or_prepaint(&self) {
        debug_assert!(
            matches!(
                self.inner.borrow().draw_phase,
                DrawPhase::Paint | DrawPhase::Prepaint
            ),
            "this method can only be called during request_layout, prepaint, or paint"
        );
    }
}

type AnyObserver = Box<dyn FnMut(&mut Window, &mut App) -> bool + 'static>;

pub(crate) type AnyWindowFocusListener =
    Box<dyn FnMut(&WindowFocusEvent, &mut Window, &mut App) -> bool + 'static>;

pub(crate) struct WindowFocusEvent {
    pub(crate) previous_focus_path: SmallVec<[FocusId; 8]>,
    pub(crate) current_focus_path: SmallVec<[FocusId; 8]>,
}

impl WindowFocusEvent {
}

/// This is provided when subscribing for `Context::on_focus_out` events.
pub struct FocusOutEvent {
    /// A weak focus handle representing what was blurred.
    pub blurred: WeakFocusHandle,
}

slotmap::new_key_type! {
    /// A globally unique identifier for a focusable element.
    pub struct FocusId;
}

thread_local! {
    pub(crate) static ELEMENT_ARENA: RefCell<Arena> = RefCell::new(Arena::new(1024 * 1024));
}

/// Returned when the element arena has been used and so must be cleared before the next draw.
#[must_use]
pub struct ArenaClearNeeded;

impl ArenaClearNeeded {
    /// Clear the element arena.
    pub fn clear(self) {
        ELEMENT_ARENA.with_borrow_mut(|element_arena| {
            element_arena.clear();
        });
    }
}

/// Every focus handle's count of references, and the ids whose count has
/// fallen to zero since the app last released them.
#[derive(Default)]
pub(crate) struct FocusMap {
    handles: RwLock<SlotMap<FocusId, FocusRef>>,
    /// Pushed to as a handle's last reference drops, so the app releases
    /// only those rather than looking through every handle.
    dropped: parking_lot::Mutex<Vec<FocusId>>,
}

impl FocusMap {
    pub(crate) fn read(
        &self,
    ) -> parking_lot::RwLockReadGuard<'_, SlotMap<FocusId, FocusRef>> {
        self.handles.read()
    }

    pub(crate) fn write(
        &self,
    ) -> parking_lot::RwLockWriteGuard<'_, SlotMap<FocusId, FocusRef>> {
        self.handles.write()
    }

    /// Removes the handles whose last reference has dropped, returning
    /// their ids.
    pub(crate) fn release_dropped(&self) -> Vec<FocusId> {
        let dropped = mem::take(&mut *self.dropped.lock());
        if dropped.is_empty() {
            return dropped;
        }
        let mut handles = self.handles.write();
        let mut released = Vec::with_capacity(dropped.len());
        for id in dropped {
            // Still at zero: a handle at zero can't be revived
            // (`FocusHandle::for_id`), so this only skips one removed already.
            if handles
                .get(id)
                .is_some_and(|focus| focus.ref_count.load(SeqCst) == 0)
            {
                handles.remove(id);
                released.push(id);
            }
        }
        released
    }
}

pub(crate) struct FocusRef {
    pub(crate) ref_count: AtomicUsize,
    pub(crate) tab_index: isize,
    pub(crate) tab_stop: bool,
}

impl FocusId {
    /// Obtains whether the element associated with this handle is currently focused.
    pub fn is_focused(&self, window: &Window) -> bool {
        window.focus == Some(*self)
    }

    /// Obtains whether the element associated with this handle contains the focused
    /// element or is itself focused.
    pub fn contains_focused(&self, window: &Window, cx: &App) -> bool {
        window
            .focused(cx)
            .is_some_and(|focused| self.contains(focused.id, window))
    }

    /// Obtains whether the element associated with this handle is contained within the
    /// focused element or is itself focused.
    pub fn within_focused(&self, window: &Window, cx: &App) -> bool {
        let focused = window.focused(cx);
        focused.is_some_and(|focused| focused.id.contains(*self, window))
    }

    /// Obtains whether this handle contains the given handle in the most recently rendered frame.
    pub(crate) fn contains(&self, other: Self, window: &Window) -> bool {
        window
            .rendered_frame
            .dispatch_tree
            .focus_contains(*self, other)
    }
}

/// A handle which can be used to track and manipulate the focused element in a window.
pub struct FocusHandle {
    pub(crate) id: FocusId,
    handles: Arc<FocusMap>,
    /// The index of this element in the tab order.
    pub tab_index: isize,
    /// Whether this element can be focused by tab navigation.
    pub tab_stop: bool,
}

impl std::fmt::Debug for FocusHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_fmt(format_args!("FocusHandle({:?})", self.id))
    }
}

impl FocusHandle {
    pub(crate) fn new(handles: &Arc<FocusMap>) -> Self {
        let id = handles.write().insert(FocusRef {
            ref_count: AtomicUsize::new(1),
            tab_index: 0,
            tab_stop: false,
        });

        Self {
            id,
            tab_index: 0,
            tab_stop: false,
            handles: handles.clone(),
        }
    }

    pub(crate) fn for_id(id: FocusId, handles: &Arc<FocusMap>) -> Option<Self> {
        let lock = handles.read();
        let focus = lock.get(id)?;
        if atomic_incr_if_not_zero(&focus.ref_count) == 0 {
            return None;
        }
        Some(Self {
            id,
            tab_index: focus.tab_index,
            tab_stop: focus.tab_stop,
            handles: handles.clone(),
        })
    }

    /// Sets the tab index of the element associated with this handle.
    pub fn tab_index(mut self, index: isize) -> Self {
        self.tab_index = index;
        if let Some(focus) = self.handles.write().get_mut(self.id) {
            focus.tab_index = index;
        }
        self
    }

    /// Sets whether the element associated with this handle is a tab stop.
    ///
    /// When `false`, the element will not be included in the tab order.
    pub fn tab_stop(mut self, tab_stop: bool) -> Self {
        self.tab_stop = tab_stop;
        if let Some(focus) = self.handles.write().get_mut(self.id) {
            focus.tab_stop = tab_stop;
        }
        self
    }

    /// Converts this focus handle into a weak variant, which does not prevent it from being released.
    pub fn downgrade(&self) -> WeakFocusHandle {
        WeakFocusHandle {
            id: self.id,
            handles: Arc::downgrade(&self.handles),
        }
    }

    /// Whether this element would receive keys in the given context, without
    /// moving focus to it. Looks at the most recently drawn frame.
    pub fn has_key_context(&self, window: &Window, key: &str) -> bool {
        let tree = &window.rendered_frame.dispatch_tree;
        let Some(node) = tree.focusable_node_id(self.id) else {
            return false;
        };
        tree.dispatch_path(node).iter().any(|&id| {
            tree.node(id).context.as_ref().is_some_and(|context| context.contains(key))
        })
    }

    /// Moves the focus to the element associated with this handle.
    pub fn focus(&self, window: &mut Window) {
        window.focus(self)
    }

    /// Obtains whether the element associated with this handle is currently focused.
    pub fn is_focused(&self, window: &Window) -> bool {
        self.id.is_focused(window)
    }

    /// Obtains whether the element associated with this handle contains the focused
    /// element or is itself focused.
    pub fn contains_focused(&self, window: &Window, cx: &App) -> bool {
        self.id.contains_focused(window, cx)
    }

    /// Obtains whether the element associated with this handle is contained within the
    /// focused element or is itself focused.
    pub fn within_focused(&self, window: &Window, cx: &mut App) -> bool {
        self.id.within_focused(window, cx)
    }

    /// Obtains whether this handle contains the given handle in the most recently rendered frame.
    pub fn contains(&self, other: &Self, window: &Window) -> bool {
        self.id.contains(other.id, window)
    }

    /// Dispatch an action on the element that rendered this focus handle
    pub fn dispatch_action(&self, action: &dyn Action, window: &mut Window, cx: &mut App) {
        if let Some(node_id) = window
            .rendered_frame
            .dispatch_tree
            .focusable_node_id(self.id)
        {
            window.dispatch_action_on_node(node_id, action, cx)
        }
    }
}

impl Clone for FocusHandle {
    fn clone(&self) -> Self {
        Self::for_id(self.id, &self.handles).unwrap()
    }
}

impl PartialEq for FocusHandle {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Eq for FocusHandle {}

impl Drop for FocusHandle {
    fn drop(&mut self) {
        let last = self
            .handles
            .read()
            .get(self.id)
            .unwrap()
            .ref_count
            .fetch_sub(1, SeqCst)
            == 1;
        if last {
            self.handles.dropped.lock().push(self.id);
        }
    }
}

/// A weak reference to a focus handle.
#[derive(Clone, Debug)]
pub struct WeakFocusHandle {
    pub(crate) id: FocusId,
    pub(crate) handles: Weak<FocusMap>,
}

impl WeakFocusHandle {
    /// Attempts to upgrade the [WeakFocusHandle] to a [FocusHandle].
    pub fn upgrade(&self) -> Option<FocusHandle> {
        let handles = self.handles.upgrade()?;
        FocusHandle::for_id(self.id, &handles)
    }
}

impl PartialEq for WeakFocusHandle {
    fn eq(&self, other: &WeakFocusHandle) -> bool {
        self.id == other.id
    }
}

impl Eq for WeakFocusHandle {}

impl PartialEq<FocusHandle> for WeakFocusHandle {
    fn eq(&self, other: &FocusHandle) -> bool {
        self.id == other.id
    }
}

impl PartialEq<WeakFocusHandle> for FocusHandle {
    fn eq(&self, other: &WeakFocusHandle) -> bool {
        self.id == other.id
    }
}

/// Focusable allows users of your view to easily
/// focus it (using window.focus_view(cx, view))
pub trait Focusable: 'static {
    /// Returns the focus handle associated with this view.
    fn focus_handle(&self, cx: &App) -> FocusHandle;
}

impl<V: Focusable> Focusable for Entity<V> {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.read(cx).focus_handle(cx)
    }
}

/// ManagedView is a view (like a Modal, Popover, Menu, etc.)
/// where the lifecycle of the view is handled by another view.
pub trait ManagedView: Focusable + EventEmitter<DismissEvent> + Render {}

impl<M: Focusable + EventEmitter<DismissEvent> + Render> ManagedView for M {}

/// Emitted by implementers of [`ManagedView`] to indicate the view should be dismissed, such as when a view is presented as a modal.
pub struct DismissEvent;

type FrameCallback = Box<dyn FnOnce(&mut Window, &mut App)>;

pub(crate) type AnyMouseListener =
    Box<dyn FnMut(&dyn Any, DispatchPhase, &mut Window, &mut App) + 'static>;

#[derive(Clone)]
pub(crate) struct CursorStyleRequest {
    pub(crate) hitbox_id: Option<HitboxId>,
    pub(crate) style: CursorStyle,
}

#[derive(Default, Eq, PartialEq)]
pub(crate) struct HitTest {
    pub(crate) ids: SmallVec<[HitboxId; 8]>,
    pub(crate) hover_hitbox_count: usize,
}

/// A type of window control area that corresponds to the platform window.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WindowControlArea {
    /// An area that allows dragging of the platform window.
    Drag,
    /// An area that allows closing of the platform window.
    Close,
    /// An area that allows maximizing of the platform window.
    Max,
    /// An area that allows minimizing of the platform window.
    Min,
}

/// An identifier for a [Hitbox] which also includes [HitboxBehavior].
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub struct HitboxId(u64);

impl HitboxId {
    /// Checks if the hitbox with this ID is currently hovered. Except when handling
    /// `ScrollWheelEvent`, this is typically what you want when determining whether to handle mouse
    /// events or paint hover styles.
    ///
    /// See [`Hitbox::is_hovered`] for details.
    pub fn is_hovered(self, window: &Window) -> bool {
        let hit_test = &window.mouse_hit_test;
        for id in hit_test.ids.iter().take(hit_test.hover_hitbox_count) {
            if self == *id {
                return true;
            }
        }
        false
    }

    /// Checks if the hitbox with this ID contains the mouse and should handle scroll events.
    /// Typically this should only be used when handling `ScrollWheelEvent`, and otherwise
    /// `is_hovered` should be used. See the documentation of `Hitbox::is_hovered` for details about
    /// this distinction.
    pub fn should_handle_scroll(self, window: &Window) -> bool {
        window.mouse_hit_test.ids.contains(&self)
    }

    fn next(self) -> HitboxId {
        HitboxId(self.0.wrapping_add(1))
    }
}

/// A rectangular region that potentially blocks hitboxes inserted prior.
/// See [Window::insert_hitbox] for more details.
#[derive(Clone, Debug)]
pub struct Hitbox {
    /// A unique identifier for the hitbox.
    pub id: HitboxId,
    /// The bounds of the hitbox.
    pub bounds: Bounds<Pixels>,
    /// The content mask when the hitbox was inserted.
    pub content_mask: ContentMask<Pixels>,
    /// Flags that specify hitbox behavior.
    pub behavior: HitboxBehavior,
    /// How far what it's in is drawn past its end, on a scroll area pulled
    /// there.
    pub(crate) pulled: Point<Pixels>,
}

impl std::ops::Deref for Hitbox {
    type Target = Bounds<Pixels>;

    #[inline]
    fn deref(&self) -> &Self::Target {
        &self.bounds
    }
}

impl Hitbox {
    /// Checks if the hitbox is currently hovered. Except when handling `ScrollWheelEvent`, this is
    /// typically what you want when determining whether to handle mouse events or paint hover
    /// styles.
    ///
    /// This can return `false` even when the hitbox contains the mouse, if a hitbox in front of
    /// this sets `HitboxBehavior::BlockMouse` (`InteractiveElement::occlude`) or
    /// `HitboxBehavior::BlockMouseExceptScroll` (`InteractiveElement::block_mouse_except_scroll`).
    ///
    /// Handling of `ScrollWheelEvent` should typically use `should_handle_scroll` instead.
    /// Concretely, this is due to use-cases like overlays that cause the elements under to be
    /// non-interactive while still allowing scrolling. More abstractly, this is because
    /// `is_hovered` is about element interactions directly under the mouse - mouse moves, clicks,
    /// hover styling, etc. In contrast, scrolling is about finding the current outer scrollable
    /// container.
    pub fn is_hovered(&self, window: &Window) -> bool {
        self.id.is_hovered(window)
    }

    /// Checks if the hitbox is the frontmost one under the mouse: hovered,
    /// with no other hitbox inserted after it (a child drawn over it) at the
    /// mouse's position. A container's backdrop uses this to tell a press
    /// on its own empty space from one on a control inside it, as a header
    /// bar does to decide what a double click there means.
    pub fn is_topmost(&self, window: &Window) -> bool {
        window.mouse_hit_test.ids.first() == Some(&self.id)
    }

    /// Checks if the hitbox contains the mouse and should handle scroll events. Typically this
    /// should only be used when handling `ScrollWheelEvent`, and otherwise `is_hovered` should be
    /// used. See the documentation of `Hitbox::is_hovered` for details about this distinction.
    ///
    /// This can return `false` even when the hitbox contains the mouse, if a hitbox in front of
    /// this sets `HitboxBehavior::BlockMouse` (`InteractiveElement::occlude`).
    pub fn should_handle_scroll(&self, window: &Window) -> bool {
        self.id.should_handle_scroll(window)
    }
}

/// How the hitbox affects mouse behavior.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum HitboxBehavior {
    /// Normal hitbox mouse behavior, doesn't affect mouse handling for other hitboxes.
    #[default]
    Normal,

    /// All hitboxes behind this hitbox will be ignored and so will have `hitbox.is_hovered() ==
    /// false` and `hitbox.should_handle_scroll() == false`. Typically for elements this causes
    /// skipping of all mouse events, hover styles, and tooltips. This flag is set by
    /// [`InteractiveElement::occlude`].
    ///
    /// For mouse handlers that check those hitboxes, this behaves the same as registering a
    /// bubble-phase handler for every mouse event type:
    ///
    /// ```ignore
    /// window.on_mouse_event(move |_: &EveryMouseEventTypeHere, phase, window, cx| {
    ///     if phase == DispatchPhase::Capture && hitbox.is_hovered(window) {
    ///         cx.stop_propagation();
    ///     }
    /// })
    /// ```
    ///
    /// This has effects beyond event handling - any use of hitbox checking, such as hover
    /// styles and tooltops. These other behaviors are the main point of this mechanism. An
    /// alternative might be to not affect mouse event handling - but this would allow
    /// inconsistent UI where clicks and moves interact with elements that are not considered to
    /// be hovered.
    BlockMouse,

    /// All hitboxes behind this hitbox will have `hitbox.is_hovered() == false`, even when
    /// `hitbox.should_handle_scroll() == true`. Typically for elements this causes all mouse
    /// interaction except scroll events to be ignored - see the documentation of
    /// [`Hitbox::is_hovered`] for details. This flag is set by
    /// [`InteractiveElement::block_mouse_except_scroll`].
    ///
    /// For mouse handlers that check those hitboxes, this behaves the same as registering a
    /// bubble-phase handler for every mouse event type **except** `ScrollWheelEvent`:
    ///
    /// ```ignore
    /// window.on_mouse_event(move |_: &EveryMouseEventTypeExceptScroll, phase, window, cx| {
    ///     if phase == DispatchPhase::Bubble && hitbox.should_handle_scroll(window) {
    ///         cx.stop_propagation();
    ///     }
    /// })
    /// ```
    ///
    /// See the documentation of [`Hitbox::is_hovered`] for details of why `ScrollWheelEvent` is
    /// handled differently than other mouse events. If also blocking these scroll events is
    /// desired, then a `cx.stop_propagation()` handler like the one above can be used.
    ///
    /// This has effects beyond event handling - this affects any use of `is_hovered`, such as
    /// hover styles and tooltops. These other behaviors are the main point of this mechanism.
    /// An alternative might be to not affect mouse event handling - but this would allow
    /// inconsistent UI where clicks and moves interact with elements that are not considered to
    /// be hovered.
    BlockMouseExceptScroll,
}

/// An identifier for a tooltip.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct TooltipId(usize);

impl TooltipId {
    /// Checks if the tooltip is currently hovered.
    pub fn is_hovered(&self, window: &Window) -> bool {
        window
            .tooltip_bounds
            .as_ref()
            .is_some_and(|tooltip_bounds| {
                tooltip_bounds.id == *self
                    && tooltip_bounds.bounds.contains(&window.mouse_position())
            })
    }
}

pub(crate) struct TooltipBounds {
    id: TooltipId,
    bounds: Bounds<Pixels>,
}

#[derive(Clone)]
pub(crate) struct TooltipRequest {
    id: TooltipId,
    tooltip: AnyTooltip,
}

pub(crate) struct DeferredDraw {
    current_view: EntityId,
    priority: usize,
    parent_node: DispatchNodeId,
    /// The global id of the element it's drawn in, if that has one.
    element_id: Option<GlobalElementId>,
    text_style_stack: Vec<TextStyleRefinement>,
    element: Option<AnyElement>,
    absolute_offset: Point<Pixels>,
    prepaint_range: Range<PrepaintStateIndex>,
    paint_range: Range<PaintIndex>,
}

pub(crate) struct Frame {
    pub(crate) focus: Option<FocusId>,
    pub(crate) window_active: bool,
    pub(crate) element_states: FxHashMap<(GlobalElementId, TypeId), ElementStateBox>,
    accessed_element_states: Vec<(GlobalElementId, TypeId)>,
    pub(crate) mouse_listeners: Vec<Option<AnyMouseListener>>,
    pub(crate) dispatch_tree: DispatchTree,
    pub(crate) scene: Scene,
    /// What in it moves by itself, in the order it's painted, and whether
    /// that has since the frame was drawn.
    pub(crate) moving: Vec<moving::Moving>,
    pub(crate) moved: bool,
    /// Its scroll areas that may slide by themselves.
    pub(crate) slides: Vec<slide::Slide>,
    /// Where what's noted for the next frame is in it.
    pub(crate) shown: Vec<shown::Noted>,
    /// What in it stays with the window as its pages change.
    pub(crate) staying: Vec<shown::Place>,
    /// What in it can be away from its page.
    pub(crate) loose: Vec<(crate::Loose, shown::Place)>,
    pub(crate) hitboxes: Vec<Hitbox>,
    pub(crate) images: Vec<crate::images::loader::FrameImage>,
    pub(crate) window_control_hitboxes: Vec<(WindowControlArea, Hitbox)>,
    pub(crate) deferred_draws: Vec<DeferredDraw>,
    pub(crate) input_handlers: Vec<Option<PlatformInputHandler>>,
    pub(crate) tooltip_requests: Vec<Option<TooltipRequest>>,
    pub(crate) cursor_styles: Vec<CursorStyleRequest>,
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) debug_bounds: FxHashMap<String, Bounds<Pixels>>,
    pub(crate) tab_stops: TabStopMap,
    /// Where the focused tab stop was painted this frame, if one was.
    pub(crate) focused_tab_stop: Option<FocusedTabStop>,
}

/// A scroll area round what's painting: its viewport, offset, and wheel
/// glide, to ease a stop the keyboard moved to into view.
pub(crate) struct ScrollArea {
    pub bounds: Bounds<Pixels>,
    pub scroll: keyboard::Scrolling,
    /// How far it scrolls.
    pub most: Size<Pixels>,
}

impl ScrollArea {
    /// What tells it from other areas, from frame to frame.
    pub fn id(&self) -> usize {
        Rc::as_ptr(&self.scroll.offset) as usize
    }

    /// What a focus ring in it is cut off by, `room` wider where nothing is
    /// scrolled out of sight. As something goes, its ring goes with it, and
    /// not on over what's beside the area.
    fn ring_edge(&self, room: Pixels) -> Bounds<Pixels> {
        let at = *self.scroll.offset.borrow();
        let left = |hidden: Pixels| (room - hidden.max(px(0.))).max(px(0.));
        Bounds::from_corners(
            point(
                self.bounds.left() - left(-at.x),
                self.bounds.top() - left(-at.y),
            ),
            point(
                self.bounds.right() + left(self.most.width + at.x),
                self.bounds.bottom() + left(self.most.height + at.y),
            ),
        )
    }
}

/// Where the focused tab stop (an element with a `tab_index`) was painted:
/// for a focus ring drawn over everything, round whatever has the focus.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FocusedTabStop {
    /// The focus handle's id.
    pub focus: FocusId,
    /// The element's bounds.
    pub bounds: Bounds<Pixels>,
    /// Its corners' radii.
    pub corners: Corners<Pixels>,
    /// What it was clipped to, from its ancestors.
    pub clip: Bounds<Pixels>,
    /// What cuts its ring off ([`Window::ring_edge`]).
    pub ring_edge: Option<Bounds<Pixels>>,
}

/// What had the focus ([`Window::keep_focus`]).
#[derive(Clone, Debug)]
pub struct KeptFocus {
    /// The element, where the handle is its own.
    element: Option<GlobalElementId>,
    focus: FocusHandle,
}

/// How far a focus ring may reach outside its item, in points.
pub const RING_ROOM: f32 = 6.5;

#[derive(Clone, Default)]
pub(crate) struct PrepaintStateIndex {
    hitboxes_index: usize,
    tooltips_index: usize,
    deferred_draws_index: usize,
    dispatch_tree_index: usize,
    accessed_element_states_index: usize,
    line_layout_index: LineLayoutIndex,
    a11y: A11yPrepaintIndex,
}

#[derive(Clone, Default)]
pub(crate) struct PaintIndex {
    images_index: usize,
    scene_index: usize,
    mouse_listeners_index: usize,
    input_handlers_index: usize,
    cursor_styles_index: usize,
    accessed_element_states_index: usize,
    tab_handle_index: usize,
    line_layout_index: LineLayoutIndex,
    a11y_listeners_index: usize,
}

impl Frame {
    pub(crate) fn new(dispatch_tree: DispatchTree) -> Self {
        Frame {
            focus: None,
            window_active: false,
            element_states: FxHashMap::default(),
            accessed_element_states: Vec::new(),
            mouse_listeners: Vec::new(),
            dispatch_tree,
            scene: Scene::default(),
            moving: Vec::new(),
            slides: Vec::new(),
            staying: Vec::new(),
            loose: Vec::new(),
            shown: Vec::new(),
            moved: false,
            hitboxes: Vec::new(),
            images: Vec::new(),
            window_control_hitboxes: Vec::new(),
            deferred_draws: Vec::new(),
            input_handlers: Vec::new(),
            tooltip_requests: Vec::new(),
            cursor_styles: Vec::new(),

            #[cfg(any(test, feature = "test-support"))]
            debug_bounds: FxHashMap::default(),

            tab_stops: TabStopMap::default(),
            focused_tab_stop: None,
        }
    }

    pub(crate) fn clear(&mut self) {
        #[cfg(any(test, feature = "test-support"))]
        self.debug_bounds.clear();
        self.element_states.clear();
        self.accessed_element_states.clear();
        self.mouse_listeners.clear();
        self.dispatch_tree.clear();
        self.scene.clear();
        self.moving.clear();
        self.moved = false;
        self.slides.clear();
        self.shown.clear();
        self.staying.clear();
        self.loose.clear();
        self.input_handlers.clear();
        self.tooltip_requests.clear();
        self.cursor_styles.clear();
        self.hitboxes.clear();
        self.images.clear();
        self.window_control_hitboxes.clear();
        self.deferred_draws.clear();
        self.tab_stops.clear();
        self.focused_tab_stop = None;
        self.focus = None;
    }

    pub(crate) fn cursor_style(&self, window: &Window) -> Option<CursorStyle> {
        // Clickability is conveyed by highlights, including for links and
        // embedded content. Keep text, resize and drag cursors distinct.
        let native = |style| match style {
            CursorStyle::PointingHand => CursorStyle::Arrow,
            other => other,
        };
        let mut style = None;
        for request in self.cursor_styles.iter().rev() {
            // One for the whole window wins over any hovered.
            let Some(hitbox_id) = request.hitbox_id else {
                return Some(native(request.style));
            };
            style = style.or_else(|| {
                hitbox_id
                    .is_hovered(window)
                    .then_some(native(request.style))
            });
        }
        style
    }

    pub(crate) fn hit_test(&self, position: Point<Pixels>) -> HitTest {
        self.hit_test_by(|hitbox| {
            let bounds = hitbox.bounds.intersect(&hitbox.content_mask.bounds);
            bounds.is_under(&position)
        })
    }

    /// What `position` is over once all that's pulled past its end is back:
    /// what lights goes by this, or it would light what the pull brought under
    /// the pointer, only for that to go dark a moment later.
    pub(crate) fn hit_test_at_rest(&self, position: Point<Pixels>) -> HitTest {
        self.hit_test_by(|hitbox| {
            // Where that is on it now. What clips it may be pulled along, or
            // not, as the edge of the scroll area isn't.
            let there = position + hitbox.pulled;
            let clip = &hitbox.content_mask.bounds;
            hitbox.bounds.is_under(&there) && (clip.is_under(&there) || clip.is_under(&position))
        })
    }

    fn hit_test_by(&self, is_over: impl Fn(&Hitbox) -> bool) -> HitTest {
        let mut set_hover_hitbox_count = false;
        let mut hit_test = HitTest::default();
        for hitbox in self.hitboxes.iter().rev() {
            if is_over(hitbox) {
                hit_test.ids.push(hitbox.id);
                if !set_hover_hitbox_count
                    && hitbox.behavior == HitboxBehavior::BlockMouseExceptScroll
                {
                    hit_test.hover_hitbox_count = hit_test.ids.len();
                    set_hover_hitbox_count = true;
                }
                if hitbox.behavior == HitboxBehavior::BlockMouse {
                    break;
                }
            }
        }
        if !set_hover_hitbox_count {
            hit_test.hover_hitbox_count = hit_test.ids.len();
        }
        hit_test
    }

    pub(crate) fn focus_path(&self) -> SmallVec<[FocusId; 8]> {
        self.focus
            .map(|focus_id| self.dispatch_tree.focus_path(focus_id))
            .unwrap_or_default()
    }

    pub(crate) fn finish(&mut self, prev_frame: &mut Self) {
        for element_state_key in &self.accessed_element_states {
            if let Some((element_state_key, element_state)) =
                prev_frame.element_states.remove_entry(element_state_key)
            {
                self.element_states.insert(element_state_key, element_state);
            }
        }

        self.scene.finish();
    }
}

/// The scrolling of something fingers pull past its end.
type PulledScroll = std::rc::Weak<RefCell<crate::element::wheel_motion::WheelMotion>>;

/// How long the focus stays visible with no key pressed, as in GNOME.
const FOCUS_IDLE: Duration = Duration::from_secs(3);

/// Where glyphs fade out: towards the edges of `bounds`, over as far in from
/// each as `edges` says.
#[derive(Clone, Copy, Debug)]
struct TextFade {
    bounds: Bounds<Pixels>,
    edges: crate::Edges<Pixels>,
}

/// What lies `from` one place `to` another, in pieces, each with how opaque it
/// is: whole in the middle of a zone, and in strips `strip` wide in the first
/// and last of it, as far in as `fades` says, where it goes to nothing at the
/// zone's edges. Nothing past a faded edge is in a piece.
fn faded_strips(
    (from, to): (f32, f32),
    zone: (f32, f32),
    fades: (f32, f32),
    strip: f32,
) -> SmallVec<[(f32, f32, f32); 1]> {
    // Where it's whole between.
    let first = if fades.0 > 0. { (zone.0 + fades.0).round() } else { f32::MIN };
    let last = if fades.1 > 0. { (zone.1 - fades.1).round() } else { f32::MAX };
    if from >= first && to <= last {
        return smallvec::smallvec![(from, to, 1.)];
    }
    let mut parts = SmallVec::new();
    // Back from where it's whole, so that strips never straddle that.
    let mut end = first;
    while fades.0 > 0. && end > from.max(zone.0) {
        let start = end - strip;
        if start < to {
            let opacity = (start + strip / 2. - zone.0) / (first - zone.0);
            parts.push((start, end, opacity.clamp(0., 1.)));
        }
        end = start;
    }
    if to > first && from < last {
        parts.push((from.max(first), to.min(last), 1.));
    }
    let mut start = last;
    while fades.1 > 0. && start < to.min(zone.1) {
        let end = start + strip;
        if end > from {
            let opacity = 1. - (start + strip / 2. - last) / (zone.1 - last);
            parts.push((start, end, opacity.clamp(0., 1.)));
        }
        start = end;
    }
    parts
}

/// Holds the state for a specific window.
pub struct Window {
    pub(crate) handle: AnyWindowHandle,
    pub(crate) invalidator: WindowInvalidator,
    pub(crate) removed: bool,
    pub(crate) platform_window: Box<dyn PlatformWindow>,
    display_id: Option<DisplayId>,
    pub(crate) sprite_atlas: Arc<dyn PlatformAtlas>,
    text_system: Arc<WindowTextSystem>,
    rem_size: Pixels,
    /// The stack of override values for the window's rem size.
    ///
    /// This is used by `with_rem_size` to allow rendering an element tree with
    /// a given rem size.
    rem_size_override_stack: SmallVec<[Pixels; 8]>,
    pub(crate) viewport_size: Size<Pixels>,
    /// A menu was drawn that the keyboard stays for ([`Window::hold_keyboard`]).
    keyboard_held: bool,
    /// A dialog was drawn over the page ([`Window::hold_page`]).
    dialog_over: bool,
    /// The page keeps its height behind one ([`Window::under_keyboard`]).
    page_held: bool,
    /// What the system keeps at the screen's foot with no keyboard up.
    kept_at_rest: Pixels,
    paint_below: Pixels,
    pub(crate) layout_engine: Option<TaffyLayoutEngine>,
    pub(crate) root: Option<AnyView>,
    pub(crate) element_id_stack: crate::ElementIdStack,
    pub(crate) text_style_stack: Vec<TextStyleRefinement>,
    /// The text style each level of `text_style_stack` makes, for as many
    /// levels as have been asked for ([`Window::text_style`]); cut back as
    /// the stack is.
    text_styles: RefCell<Vec<TextStyle>>,
    pub(crate) rendered_entity_stack: Vec<EntityId>,
    pub(crate) element_offset_stack: Vec<Point<Pixels>>,
    pub(crate) element_opacity: f32,
    /// Where glyphs fade out ([`Window::with_text_fade`]).
    text_fade: Option<TextFade>,
    /// Where the pinch under way began.
    pinched_at: Point<Pixels>,
    /// A finger's hold has just turned into a drag ([`crate::TouchHold::Pulled`]).
    pulled: bool,
    /// What what's painted now is scaled by ([`Window::with_element_zoom`]).
    pub(crate) element_zoom: Option<crate::render::scene::Zoom>,
    /// How many recordings what's painted now goes into, rather than the
    /// frame ([`crate::kept`]).
    pub(crate) scenes_aside: usize,
    /// How many pictures what's painted now goes into, rather than the
    /// frame, and whether the next frame moves on what moves by itself.
    pictures_open: usize,
    move_asked: bool,
    /// How many [`Window::with_inert`] scopes are open.
    inert_depth: usize,
    pub(crate) content_mask_stack: Vec<ContentMask<Pixels>>,
    /// Where what stays with the window as its pages change is drawn, in what's
    /// being laid out.
    pub(crate) stays: crate::Stays,
    /// What's away from the page being drawn.
    pub(crate) without: Rc<[crate::Loose]>,
    /// Whether what was put off is what's being laid out: nothing more can be.
    pub(crate) laying_deferred: bool,
    /// How far what's being laid out is pulled past its end.
    pub(crate) pulled_by: Point<Pixels>,
    pub(crate) requested_autoscroll: Option<Bounds<Pixels>>,
    /// The scroll areas round what's painting now, innermost last: where a
    /// stop the keyboard moved to is scrolled into view.
    pub(crate) scroll_areas: Vec<ScrollArea>,
    /// The focus sections round what's painting now, innermost last
    /// ([`crate::InteractiveElement::focus_section`]).
    pub(crate) focus_sections: Vec<(u64, Bounds<Pixels>)>,
    /// The stop each focus section had the focus at last as the keyboard
    /// left it, where Tab enters it again.
    section_focus: FxHashMap<u64, FocusId>,
    /// Whether the keyboard just moved the focus, so the focused stop is
    /// scrolled into view as it's next painted.
    pub(crate) reveal_focus: bool,
    /// Reveal a text field once, leaving the user free to scroll after that.
    reveal_input: bool,
    /// Whether the focus is being moved by the keyboard ([`Window::focus_visible`]).
    focus_visible: bool,
    /// Whether it showed before the key now being pressed, until that moves the focus.
    focus_showed: Option<bool>,
    /// Hides it once no key has come for a while. None until the next draw
    /// where it was only just shown.
    focus_idle: Option<Task<()>>,
    /// Whether the keyboard moved the focus last, not the pointer: still so
    /// once it's hidden.
    pub(crate) focus_by_keys: bool,
    /// Whether it was before the key now being pressed.
    focus_was_by_keys: bool,
    /// The line arrows keep to across ([`Window::focus_toward`]): the stop
    /// they last moved to, whether they moved up or down, and the line.
    focus_line: Option<(FocusId, bool, Pixels)>,
    /// What an arrow brought the focus to, the way back, and what it left.
    focus_back: Option<(FocusId, crate::FocusDirection, FocusId)>,
    /// The last arrow with nowhere to go, until the focus ring asks.
    focus_stopped: Option<crate::FocusDirection>,
    pointer_lock: pointer_lock::PointerLock,
    haptics: haptics::Haptics,
    /// How an arrow brought the focus where it is, until that asks.
    focus_arrival: Option<(FocusId, crate::FocusArrival)>,
    /// Where the focus was drawn last, to go on from when what had it goes.
    last_stop: Option<(FocusId, crate::StopPlace)>,
    /// The element that has the focus by a handle of its own.
    pub(crate) own_focus: Option<(GlobalElementId, FocusHandle)>,
    /// The one that gets it back as it's drawn again.
    pub(crate) returning_focus: Option<(GlobalElementId, FocusHandle)>,
    /// Home or End is scrolling this area to its top or (`true`) its end,
    /// where its first or last stop takes the focus: a list draws only the
    /// rows in sight, so it isn't there before.
    heading_to_end: Option<(usize, bool)>,
    /// What's open over the page and gives the focus back
    /// ([`Window::return_focus_after`]), the first opened first.
    focus_keepers: Vec<keyboard::FocusKeeper>,
    key_press: Option<keyboard::KeyPress>,
    /// What the key being pressed may move the focus within
    /// ([`Window::keep_arrows_within`]).
    arrow_area: Option<FocusHandle>,
    pub(crate) image_cache_stack: Vec<AnyImageCache>,
    pub(crate) rendered_frame: Frame,
    pub(crate) next_frame: Frame,
    next_hitbox_id: HitboxId,
    pub(crate) next_tooltip_id: TooltipId,
    pub(crate) tooltip_bounds: Option<TooltipBounds>,
    next_frame_callbacks: Rc<RefCell<Vec<FrameCallback>>>,
    pub(crate) dirty_views: FxHashSet<EntityId>,
    focus_listeners: SubscriberSet<(), AnyWindowFocusListener>,
    pub(crate) focus_lost_listeners: SubscriberSet<(), AnyObserver>,
    default_prevented: bool,
    /// Something takes the finger that has just landed ([`Window::take_finger`]).
    finger_taken: bool,
    /// A control sliding under a finger has priority over page navigation.
    slide_origin: Option<Point<Pixels>>,
    /// What moves the pointer is a finger ([`Window::pointer_is_finger`]).
    finger: bool,
    /// What was used last is a finger ([`Window::touched`]).
    touched: bool,
    scrolled: bool,
    /// Something scrolled, or was pulled past its end, by the precise scroll
    /// event being dispatched: nothing round it is pulled.
    pub(crate) stretched: bool,
    /// Nothing is pulled past its start by it ([`Window::keep_start_still`]).
    pub(crate) start_still: bool,
    /// What fingers have pulled past an end and not let go of, each with the
    /// view that draws it.
    pulled_scrolls: Vec<(PulledScroll, EntityId)>,
    mouse_position: Point<Pixels>,
    /// Whether the pointer has left the window (since it last moved in it):
    /// then nothing in it is under the pointer, wherever it was last.
    pointer_outside: bool,
    mouse_hit_test: HitTest,
    modifiers: Modifiers,
    capslock: Capslock,
    scale_factor: f32,
    pub(crate) bounds_observers: SubscriberSet<(), AnyObserver>,
    appearance: WindowAppearance,
    pub(crate) appearance_observers: SubscriberSet<(), AnyObserver>,
    display_colour: crate::DisplayColour,
    pub(crate) display_colour_observers: SubscriberSet<(), AnyObserver>,
    active: Rc<Cell<bool>>,
    hovered: Rc<Cell<bool>>,
    /// The press now held moved the window ([`Window::start_window_move`]):
    /// letting it go clicks nothing. Cleared by the next press.
    press_moved_window: Cell<bool>,
    pub(crate) needs_present: Rc<Cell<bool>>,
    pub(crate) refreshing: bool,
    /// Counts the frames drawn, so what holds on to a part of the rendered
    /// frame can tell whether a new one replaced it meanwhile.
    pub(crate) frame_generation: u64,
    /// The rendered frame's mouse or accessibility action listeners are out
    /// being called ([`Window::dispatch_mouse_event`]): a frame drawn
    /// meanwhile can't reuse a cached view's from it.
    listeners_out: bool,
    /// Recordings painted in place of what they're of (`element::kept`).
    recordings: Recordings,
    /// The one of the frame's `slides` whose content is being drawn, and the
    /// scroll area last scrolled (its offset's address).
    sliding: Option<usize>,
    scrolled_last: usize,
    /// The one of them that what's painted goes with.
    slides_with: Option<usize>,
    /// Which drawing the rendered frame is (`slide::begin_drawing`).
    drawn_as: u64,
    pub(crate) activation_observers: SubscriberSet<(), AnyObserver>,
    pub(crate) focus: Option<FocusId>,
    /// The focus path (outermost first) the last time the focused element
    /// was drawn: where keys go while what's focused isn't
    /// ([`Window::focus_node_id_in_rendered_frame`]).
    drawn_focus_path: SmallVec<[FocusId; 8]>,
    focus_enabled: bool,
    pending_input: Option<PendingInput>,
    pending_modifier: ModifierState,
    pub(crate) pending_input_observers: SubscriberSet<(), AnyObserver>,
    pub(crate) client_inset: Option<Pixels>,
    /// What's in it is still opening out ([`Window::open_out`]).
    opening: Option<Opening>,
    /// The blur shapes last sent to the platform window.
    blur_shapes_sent: Option<(Option<Corners<Pixels>>, Vec<crate::BlurShape>)>,
    /// The backdrop panels found in the frame just drawn, kept to compare
    /// with what was sent without allocating each frame.
    blur_panels_scratch: Vec<crate::BlurShape>,
    /// The background is [`WindowBackgroundAppearance::Blurred`], so the
    /// compositor needs its corners.
    background_blurred: Cell<bool>,
    pub(crate) a11y: A11y,
}

/// What [`crate::kept`]'s recordings need of the window.
#[derive(Default)]
struct Recordings {
    /// The next frame is of something moving ([`Window::set_moving`]).
    moving: bool,
    /// Animations driven by callbacks already scheduled before drawing.
    animating: usize,
    /// How many were painted in the frame being drawn, and in the last.
    painted: usize,
    shown: usize,
    /// The frames of motion there have been: whether more came while waiting
    /// for it to stop.
    motions: usize,
    /// Waits for the motion to stop, and draws the window itself. Frames
    /// until then paint recordings too, so one something else asked for (a
    /// scroll bar fading) doesn't make everything afresh between two.
    stopping: Option<Task<()>>,
}

impl Recordings {
    fn stop(&mut self) {
        self.moving = false;
        self.stopping = None;
    }
}

/// How long after the last frame of a motion what was painted from a
/// recording is drawn itself again: past the gaps between a slow finger's
/// events, and too short to notice.
const RECORDINGS_STOP: Duration = Duration::from_millis(60);

#[derive(Clone, Debug, Default)]
struct ModifierState {
    modifiers: Modifiers,
    saw_keystroke: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum DrawPhase {
    None,
    Prepaint,
    Paint,
    Focus,
}

#[derive(Default, Debug)]
struct PendingInput {
    keystrokes: SmallVec<[Keystroke; 1]>,
    focus: Option<FocusId>,
    timer: Option<Task<()>>,
}

pub(crate) struct ElementStateBox {
    pub(crate) inner: Box<dyn Any>,
    #[cfg(debug_assertions)]
    pub(crate) type_name: &'static str,
}

/// The bounds a window opened without any is given: its display's default.
/// A Wayland toplevel can't place itself, so only the size matters; there's
/// no cascading from the active window's position.
fn default_bounds(display_id: Option<DisplayId>, cx: &mut App) -> Bounds<Pixels> {
    let display = display_id
        .map(|id| cx.find_display(id))
        .unwrap_or_else(|| cx.primary_display());

    display
        .map(|display| display.default_bounds())
        .unwrap_or_else(|| Bounds::new(point(px(0.), px(0.)), DEFAULT_WINDOW_SIZE))
}

impl Window {
    pub(crate) fn new(
        handle: AnyWindowHandle,
        options: WindowOptions,
        cx: &mut App,
    ) -> Result<Self> {
        let WindowOptions {
            window_bounds,
            titlebar,
            focus,
            show,
            kind,
            is_movable,
            is_resizable,
            is_minimizable,
            display_id,
            window_background,
            app_id,
            window_min_size,
            window_decorations,
            popup_anchor,
            foreign_parent,
            carried,
        } = options;

        let bounds = window_bounds
            .map(|bounds| bounds.get_bounds())
            .unwrap_or_else(|| default_bounds(display_id, cx));
        let mut platform_window = cx.platform.open_window(
            handle,
            WindowParams {
                bounds,
                titlebar,
                kind,
                is_movable,
                is_resizable,
                is_minimizable,
                focus,
                show,
                display_id,
                window_min_size,
                app_id: app_id.clone(),
                popup_anchor,
                foreign_parent,
                carried,
            },
        )?;

        let display_id = platform_window.display().map(|display| display.id());
        let sprite_atlas = platform_window.sprite_atlas();
        let mouse_position = platform_window.mouse_position();
        let modifiers = platform_window.modifiers();
        let capslock = platform_window.capslock();
        let content_size = platform_window.content_size();
        let scale_factor = platform_window.scale_factor();
        let appearance = platform_window.appearance();
        let display_colour = platform_window.display_colour();
        let text_system = Arc::new(WindowTextSystem::new(
            cx.text_system().clone(),
            scale_factor,
        ));
        let invalidator = WindowInvalidator::new();
        invalidator.set_waker(platform_window.redraw_waker());
        let active = Rc::new(Cell::new(platform_window.is_active()));
        let hovered = Rc::new(Cell::new(platform_window.is_hovered()));
        let needs_present = Rc::new(Cell::new(false));
        let next_frame_callbacks: Rc<RefCell<Vec<FrameCallback>>> = Default::default();

        platform_window
            .request_decorations(window_decorations.unwrap_or(WindowDecorations::Server));
        platform_window.set_background_appearance(window_background);

        if let Some(ref window_open_state) = window_bounds {
            match window_open_state {
                WindowBounds::Fullscreen(_) => platform_window.toggle_fullscreen(),
                WindowBounds::Maximized(_) => platform_window.zoom(),
                WindowBounds::Windowed(_) => {}
            }
        }

        let accessibility_force_disabled = cx.accessibility_force_disabled;
        let a11y_active_flag = Arc::new(A11yActiveFlag::new(false));

        if !accessibility_force_disabled {
            let initial_tree = a11y::root_tree();
            let (activation_sender, activation_receiver) = async_channel::unbounded::<()>();
            let (deactivation_sender, deactivation_receiver) = async_channel::unbounded::<()>();
            let (action_sender, action_receiver) =
                async_channel::unbounded::<accesskit::ActionRequest>();

            platform_window.a11y_init(crate::A11yCallbacks {
                activation: {
                    let active_flag = a11y_active_flag.clone();
                    Box::new(move || {
                        log::info!("Accessibility activated");
                        active_flag.store(true, SeqCst);
                        activation_sender.send_blocking(()).log_err();
                        Some(initial_tree.clone())
                    })
                },
                action: Box::new(move |request| {
                    action_sender.send_blocking(request).log_err();
                }),
                deactivation: {
                    let active_flag = a11y_active_flag.clone();
                    Box::new(move || {
                        log::info!("Accessibility deactivated");
                        active_flag.store(false, SeqCst);
                        deactivation_sender.send_blocking(()).log_err();
                    })
                },
            });

            // A11y can be activated at any time, and so we cannot compute a
            // correct `TreeUpdate` on-demand. When this happens, we return a
            // default empty `TreeUpdate`.
            //
            // So we force a new frame, which will then send a correct `TreeUpdate`.
            let mut async_cx = cx.to_async();
            cx.foreground_executor()
                .spawn(async move {
                    while activation_receiver.recv().await.is_ok() {
                        handle
                            .update(&mut async_cx, |_, window, _| window.refresh())
                            .log_err();
                    }
                })
                .detach();

            let mut async_cx = cx.to_async();
            cx.foreground_executor()
                .spawn(async move {
                    while deactivation_receiver.recv().await.is_ok() {
                        handle
                            .update(&mut async_cx, |_, window, _| window.refresh())
                            .log_err();
                    }
                })
                .detach();

            let mut async_cx = cx.to_async();
            cx.foreground_executor()
                .spawn(async move {
                    while let Ok(request) = action_receiver.recv().await {
                        handle
                            .update(&mut async_cx, |_, window, cx| {
                                window.handle_a11y_action(request, cx);
                            })
                            .log_err();
                    }
                })
                .detach();
        }

        platform_window.on_close(Box::new({
            let mut cx = cx.to_async();
            move || {
                let _ = handle.update(&mut cx, |_, window, _| window.remove_window());
            }
        }));
        platform_window.on_request_frame(Box::new({
            let mut cx = cx.to_async();
            let invalidator = invalidator.clone();
            let needs_present = needs_present.clone();
            let next_frame_callbacks = next_frame_callbacks.clone();
            move |request_frame_options| {
                let next_frame_callbacks = next_frame_callbacks.take();
                if !next_frame_callbacks.is_empty() {
                    handle
                        .update(&mut cx, |_, window, cx| {
                            for callback in next_frame_callbacks {
                                callback(window, cx);
                            }
                        })
                        .log_err();
                }

                // No extra frames after input to hold the refresh rate up: on a
                // variable refresh rate display the duplicate frames hold the panel
                // at its peak rate, then the abrupt stop drops it, which OLED panels
                // show as a brightness flicker.
                let needs_present =
                    request_frame_options.require_presentation || needs_present.get();

                if invalidator.is_dirty() {
                    measure("frame duration", || {
                        handle
                            .update(&mut cx, |_, window, cx| {
                                let arena_clear_needed = window.draw(cx);
                                window.present(cx);
                                // drop the arena elements after present to reduce latency
                                arena_clear_needed.clear();
                            })
                            .log_err();
                    })
                } else if needs_present {
                    handle
                        .update(&mut cx, |_, window, cx| window.present(cx))
                        .log_err();
                }

                handle
                    .update(&mut cx, |_, window, _| {
                        window.complete_frame();
                    })
                    .log_err();
            }
        }));
        platform_window.on_resize(Box::new({
            let mut cx = cx.to_async();
            move |_, _| {
                handle
                    .update(&mut cx, |_, window, cx| window.bounds_changed(cx))
                    .log_err();
            }
        }));
        platform_window.on_moved(Box::new({
            let mut cx = cx.to_async();
            move || {
                handle
                    .update(&mut cx, |_, window, cx| window.bounds_changed(cx))
                    .log_err();
            }
        }));
        platform_window.on_appearance_changed(Box::new({
            let mut cx = cx.to_async();
            move || {
                handle
                    .update(&mut cx, |_, window, cx| window.appearance_changed(cx))
                    .log_err();
            }
        }));
        platform_window.on_display_colour_changed(Box::new({
            let mut cx = cx.to_async();
            move || {
                handle
                    .update(&mut cx, |_, window, cx| window.display_colour_changed(cx))
                    .log_err();
            }
        }));
        platform_window.on_active_status_change(Box::new({
            let mut cx = cx.to_async();
            move |active| {
                handle
                    .update(&mut cx, |_, window, cx| {
                        window.active.set(active);
                        window.modifiers = window.platform_window.modifiers();
                        window.capslock = window.platform_window.capslock();
                        window
                            .activation_observers
                            .clone()
                            .retain(&(), |callback| callback(window, cx));

                        window.bounds_changed(cx);
                        window.refresh();
                    })
                    .log_err();
            }
        }));
        platform_window.on_hover_status_change(Box::new({
            let mut cx = cx.to_async();
            move |active| {
                handle
                    .update(&mut cx, |_, window, _| {
                        window.hovered.set(active);
                        window.refresh();
                    })
                    .log_err();
            }
        }));
        platform_window.on_pointer_lock(Box::new({
            let mut cx = cx.to_async();
            move |event| {
                handle
                    .update(&mut cx, |_, window, cx| window.hear_pointer_lock(event, cx))
                    .log_err();
            }
        }));
        platform_window.on_input({
            let mut cx = cx.to_async();
            Box::new(move |event| {
                handle
                    .update(&mut cx, |_, window, cx| window.dispatch_event(event, cx))
                    .log_err()
                    .unwrap_or(DispatchEventResult::default())
            })
        });
        platform_window.on_hit_test_window_control({
            let mut cx = cx.to_async();
            Box::new(move || {
                handle
                    .update(&mut cx, |_, window, _cx| {
                        for (area, hitbox) in &window.rendered_frame.window_control_hitboxes {
                            if window.mouse_hit_test.ids.contains(&hitbox.id) {
                                return Some(*area);
                            }
                        }
                        None
                    })
                    .log_err()
                    .unwrap_or(None)
            })
        });

        if let Some(app_id) = app_id {
            platform_window.set_app_id(&app_id);
        }

        platform_window.map_window()?;

        Ok(Window {
            handle,
            invalidator,
            removed: false,
            platform_window,
            display_id,
            sprite_atlas,
            text_system,
            rem_size: px(16.),
            rem_size_override_stack: SmallVec::new(),
            viewport_size: content_size,
            keyboard_held: false,
            dialog_over: false,
            page_held: false,
            kept_at_rest: Pixels::ZERO,
            paint_below: Pixels::ZERO,
            layout_engine: Some(TaffyLayoutEngine::new()),
            root: None,
            element_id_stack: Default::default(),
            text_style_stack: Vec::new(),
            text_styles: RefCell::default(),
            rendered_entity_stack: Vec::new(),
            element_offset_stack: Vec::new(),
            content_mask_stack: Vec::new(),
            stays: crate::Stays::default(),
            without: Rc::default(),
            laying_deferred: false,
            pulled_by: Point::default(),
            element_opacity: 1.0,
            text_fade: None,
            pinched_at: Point::default(),
            pulled: false,
            element_zoom: None,
            scenes_aside: 0,
            pictures_open: 0,
            move_asked: false,
            inert_depth: 0,
            requested_autoscroll: None,
            scroll_areas: Vec::new(),
            focus_sections: Vec::new(),
            section_focus: FxHashMap::default(),
            reveal_focus: false,
            reveal_input: false,
            focus_visible: false,
            focus_showed: None,
            focus_idle: None,
            focus_by_keys: false,
            focus_was_by_keys: false,
            focus_line: None,
            focus_back: None,
            focus_stopped: None,
            pointer_lock: Default::default(),
            haptics: Default::default(),
            focus_arrival: None,
            last_stop: None,
            own_focus: None,
            returning_focus: None,
            heading_to_end: None,
            focus_keepers: Vec::new(),
            key_press: None,
            arrow_area: None,
            rendered_frame: Frame::new(DispatchTree::new(cx.keymap.clone(), cx.actions.clone())),
            next_frame: Frame::new(DispatchTree::new(cx.keymap.clone(), cx.actions.clone())),
            next_frame_callbacks,
            next_hitbox_id: HitboxId(0),
            next_tooltip_id: TooltipId::default(),
            tooltip_bounds: None,
            dirty_views: FxHashSet::default(),
            focus_listeners: SubscriberSet::new(),
            focus_lost_listeners: SubscriberSet::new(),
            default_prevented: true,
            finger_taken: false,
            slide_origin: None,
            finger: false,
            touched: false,
            scrolled: false,
            stretched: false,
            start_still: false,
            pulled_scrolls: Vec::new(),
            mouse_position,
            pointer_outside: false,
            mouse_hit_test: HitTest::default(),
            modifiers,
            capslock,
            scale_factor,
            bounds_observers: SubscriberSet::new(),
            appearance,
            appearance_observers: SubscriberSet::new(),
            display_colour,
            display_colour_observers: SubscriberSet::new(),
            active,
            hovered,
            press_moved_window: Cell::new(false),
            needs_present,
            refreshing: false,
            recordings: Recordings::default(),
            sliding: None,
            scrolled_last: 0,
            slides_with: None,
            drawn_as: 0,
            frame_generation: 0,
            listeners_out: false,
            activation_observers: SubscriberSet::new(),
            focus: None,
            drawn_focus_path: SmallVec::new(),
            focus_enabled: true,
            pending_input: None,
            pending_modifier: ModifierState::default(),
            pending_input_observers: SubscriberSet::new(),
            client_inset: None,
            opening: None,
            blur_shapes_sent: None,
            blur_panels_scratch: Vec::new(),
            background_blurred: Cell::new(window_background == WindowBackgroundAppearance::Blurred),
            image_cache_stack: Vec::new(),
            a11y: A11y::new(a11y_active_flag, accessibility_force_disabled),
        })
    }

    pub(crate) fn new_focus_listener(
        &self,
        value: AnyWindowFocusListener,
    ) -> (Subscription, impl FnOnce() + use<>) {
        self.focus_listeners.insert((), value)
    }
}

/// What became of an input event the platform passed to a window
/// ([`PlatformWindow::on_input`](crate::platform::PlatformWindow::on_input)).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DispatchEventResult {
    /// Whether nothing handled it, so the platform may act on it itself.
    pub propagate: bool,
    /// Whether a handler prevented the default (a text input's).
    pub default_prevented: bool,
}

/// Indicates which region of the window is visible. Content falling outside of this mask will not be
/// rendered: a rectangle, with rounded corners where `corner_radii` says (an element that clips its
/// overflow clips to its own rounded corners).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct ContentMask<P: Clone + Debug + Default + PartialEq> {
    /// The bounds
    pub bounds: Bounds<P>,
    /// The radius of each corner; zero for a square one.
    pub corner_radii: Corners<P>,
    /// The rounded shape the radii belong to. It reaches past
    /// `bounds` where the mask cuts across a rounded element (a cover
    /// half under a list's edge), so its corners keep their own radius
    /// however little of it shows.
    pub corner_bounds: Bounds<P>,
}

/// What's in a window opening out from a part of it ([`Window::open_out`]).
struct Opening {
    from: Bounds<Pixels>,
    radius: Pixels,
    began: std::time::Instant,
    cover: Box<dyn Fn(f32) -> AnyElement>,
}

impl Opening {
    /// Its spring, and how long until that's still.
    const SPRING: crate::Spring = crate::Spring::lively(17.);
    const LASTS: f32 = 0.55;

    /// How far it has got, and whether it still moves.
    fn sample(&self) -> (f32, bool) {
        let t = crate::clock::now().saturating_duration_since(self.began).as_secs_f32();
        if t >= Self::LASTS {
            return (1., false);
        }
        (1. - Self::SPRING.after(1., 0., t).0, true)
    }

    /// What shows once it's `at` of the way to the whole of `window`.
    fn mask(&self, at: f32, window: Size<Pixels>) -> ContentMask<Pixels> {
        let between = |from: Pixels, to: Pixels| from + (to - from) * at;
        let bounds = Bounds::from_corners(
            point(between(self.from.left(), px(0.)), between(self.from.top(), px(0.))),
            point(
                between(self.from.right(), window.width),
                between(self.from.bottom(), window.height),
            ),
        );
        ContentMask::rounded(bounds, Corners::all(self.radius))
    }
}

impl ContentMask<ScaledPixels> {
    /// Undoes [`ContentMask::scale`].
    pub(crate) fn scale_back(&self, factor: f32) -> ContentMask<Pixels> {
        ContentMask {
            bounds: self.bounds.map(|at| Pixels(at.0 / factor)),
            corner_radii: self.corner_radii.map(|radius| Pixels(radius.0 / factor)),
            corner_bounds: self.corner_bounds.map(|at| Pixels(at.0 / factor)),
        }
    }

    /// As [`ContentMask::intersect`] is for points.
    pub(crate) fn intersect(&self, other: &Self) -> Self {
        let points = |mask: &Self| ContentMask {
            bounds: mask.bounds.map(|at| Pixels(at.0)),
            corner_radii: mask.corner_radii.map(|radius| Pixels(radius.0)),
            corner_bounds: mask.corner_bounds.map(|at| Pixels(at.0)),
        };
        points(self).intersect(&points(other)).scale(1.)
    }
}

impl ContentMask<Pixels> {
    /// A rectangular mask, with square corners.
    pub fn new(bounds: Bounds<Pixels>) -> Self {
        ContentMask {
            bounds,
            corner_radii: Corners::default(),
            corner_bounds: bounds,
        }
    }

    /// One that cuts nothing off, however far away it's drawn.
    pub(crate) fn everywhere() -> Self {
        let far = Pixels(100_000.);
        ContentMask::new(Bounds {
            origin: Point { x: -far, y: -far },
            size: Size {
                width: far * 2.,
                height: far * 2.,
            },
        })
    }

    /// A mask rounded at `corner_radii`, its corners its own.
    pub fn rounded(bounds: Bounds<Pixels>, corner_radii: Corners<Pixels>) -> Self {
        ContentMask {
            bounds,
            corner_radii: corner_radii.clamp_radii_for_quad_size(bounds.size),
            corner_bounds: bounds,
        }
    }

    /// Scale the content mask's pixel units by the given scaling factor.
    pub fn scale(&self, factor: f32) -> ContentMask<ScaledPixels> {
        ContentMask {
            bounds: self.bounds.scale(factor),
            corner_radii: self.corner_radii.scale(factor),
            corner_bounds: self.corner_bounds.scale(factor),
        }
    }

    /// Intersect the content mask with the given content mask. Each corner
    /// of the intersection keeps the rounding of a mask whose own corner it
    /// is (the larger, if both), and is square otherwise. The rounded shape
    /// reaches as far as the masks' own did on any side with no rounded
    /// corner, so an element cut across by another's edge keeps its
    /// corners' radius rather than shrinking them to what still shows.
    pub fn intersect(&self, other: &Self) -> Self {
        let bounds = self.bounds.intersect(&other.bounds);
        // Told with some give: a picture scaled part way through an animation
        // ends with the box that clips it only to the last digits, and exactly
        // compared, its corners went square in some frames.
        let same = |a: Point<Pixels>, b: Point<Pixels>| {
            const GIVE: f32 = 0.01;
            (a.x.0 - b.x.0).abs() <= GIVE && (a.y.0 - b.y.0).abs() <= GIVE
        };
        // The larger radius among masks with a corner here, and that mask: one
        // whose rounded shape ends here first, over one cut off here, whose
        // curve lies further out.
        let corner = |at: fn(&Bounds<Pixels>) -> Point<Pixels>,
                      radius: fn(&Corners<Pixels>) -> Pixels| {
            let here = at(&bounds);
            [self, other]
                .into_iter()
                .filter(|mask| {
                    same(at(&mask.bounds), here) && radius(&mask.corner_radii) > Pixels::ZERO
                })
                .max_by(|a, b| {
                    let whole = |mask: &Self| same(at(&mask.corner_bounds), here);
                    let radius = |mask: &Self| radius(&mask.corner_radii).0;
                    whole(a).cmp(&whole(b)).then(radius(a).total_cmp(&radius(b)))
                })
        };
        let top_left = corner(|b| b.origin, |r| r.top_left);
        let top_right = corner(|b| b.top_right(), |r| r.top_right);
        let bottom_right = corner(|b| b.bottom_right(), |r| r.bottom_right);
        let bottom_left = corner(|b| b.bottom_left(), |r| r.bottom_left);

        // A side reaches as far as the shape rounding its own corners, past
        // `bounds` where that was cut off already (the nearer of two); one
        // with no rounded corner, as far as the shapes rounding the opposite
        // side's corners did.
        let reach = |own: [Option<&Self>; 2],
                     opposite: [Option<&Self>; 2],
                     edge: fn(&Bounds<Pixels>) -> Pixels,
                     further: fn(Pixels, Pixels) -> Pixels| {
            let shape = |mask: &Self| edge(&mask.corner_bounds);
            match own {
                [None, None] => opposite
                    .into_iter()
                    .flatten()
                    .fold(edge(&bounds), |at, mask| further(at, shape(mask))),
                [Some(mask), None] | [None, Some(mask)] => shape(mask),
                [Some(a), Some(b)] if further(shape(a), shape(b)) == shape(a) => shape(b),
                [Some(a), Some(_)] => shape(a),
            }
        };
        let left = reach([top_left, bottom_left], [top_right, bottom_right], |b| b.left(), cmp::min);
        let right = reach([top_right, bottom_right], [top_left, bottom_left], |b| b.right(), cmp::max);
        let top = reach([top_left, top_right], [bottom_left, bottom_right], |b| b.top(), cmp::min);
        let bottom = reach([bottom_left, bottom_right], [top_left, top_right], |b| b.bottom(), cmp::max);
        let corner_bounds = Bounds::from_corners(point(left, top), point(right, bottom));

        // A corner the other mask cuts off: the rounded shape's own corner
        // lies past `bounds`, where `corner_bounds` reaches, and keeps its
        // radius there. The shader rounds on `corner_bounds` and clips to
        // `bounds`, so what's left of the curve shows, and none of it once
        // the cut is past it; a radius of zero squared it off the moment
        // the element was cut.
        let round = |at: fn(&Bounds<Pixels>) -> Point<Pixels>,
                     radius: fn(&Corners<Pixels>) -> Pixels| {
            let corner = at(&corner_bounds);
            [self, other]
                .into_iter()
                .filter(|mask| same(at(&mask.corner_bounds), corner))
                .map(|mask| radius(&mask.corner_radii))
                .fold(Pixels::ZERO, cmp::max)
        };
        let corner_radii = Corners {
            top_left: round(|b| b.origin, |r| r.top_left),
            top_right: round(|b| b.top_right(), |r| r.top_right),
            bottom_right: round(|b| b.bottom_right(), |r| r.bottom_right),
            bottom_left: round(|b| b.bottom_left(), |r| r.bottom_left),
        }
        .clamp_radii_for_quad_size(corner_bounds.size);
        ContentMask {
            bounds,
            corner_radii,
            corner_bounds,
        }
    }
}

impl Window {
    fn mark_view_dirty(&mut self, view_id: EntityId) {
        // Mark ancestor views as dirty. If already in the `dirty_views` set, then all its ancestors
        // should already be dirty.
        for view_id in self
            .rendered_frame
            .dispatch_tree
            .view_path(view_id)
            .into_iter()
            .rev()
        {
            if !self.dirty_views.insert(view_id) {
                break;
            }
        }
    }

    /// Registers a callback to be invoked when the window appearance changes.
    pub fn observe_window_appearance(
        &self,
        mut callback: impl FnMut(&mut Window, &mut App) + 'static,
    ) -> Subscription {
        let (subscription, activate) = self.appearance_observers.insert(
            (),
            Box::new(move |window, cx| {
                callback(window, cx);
                true
            }),
        );
        activate();
        subscription
    }

    /// Registers a callback to be invoked when the window's
    /// [`display_colour`](Self::display_colour) changes: it moved to
    /// another display, or the desktop turned HDR on or off or changed its
    /// SDR brightness.
    pub fn observe_display_colour(
        &self,
        mut callback: impl FnMut(&mut Window, &mut App) + 'static,
    ) -> Subscription {
        let (subscription, activate) = self.display_colour_observers.insert(
            (),
            Box::new(move |window, cx| {
                callback(window, cx);
                true
            }),
        );
        activate();
        subscription
    }

    /// Replaces the root entity of the window with a new one.
    pub fn replace_root<E>(
        &mut self,
        cx: &mut App,
        build_view: impl FnOnce(&mut Window, &mut Context<E>) -> E,
    ) -> Entity<E>
    where
        E: 'static + Render,
    {
        let view = cx.new(|cx| build_view(self, cx));
        self.root = Some(view.clone().into());
        self.refresh();
        view
    }

    /// Returns the root entity of the window, if it has one.
    pub fn root<E>(&self) -> Option<Option<Entity<E>>>
    where
        E: 'static + Render,
    {
        self.root
            .as_ref()
            .map(|view| view.clone().downcast::<E>().ok())
    }

    /// Obtain a handle to the window that belongs to this context.
    pub fn window_handle(&self) -> AnyWindowHandle {
        self.handle
    }

    /// Mark the window as dirty, scheduling it to be redrawn on the next frame.
    pub fn refresh(&mut self) {
        if self.invalidator.not_drawing() {
            self.refreshing = true;
            self.invalidator.set_dirty(true);
            // Even if it was dirty already: the platform may be idle,
            // asking for no frames, until it's woken.
            self.invalidator.wake();
        }
    }

    /// Close this window.
    pub fn remove_window(&mut self) {
        self.removed = true;
    }

    /// Where the focused tab stop was painted so far this frame, if it
    /// has been: read after it paints, as a focus ring drawn last does.
    pub fn focused_tab_stop(&self) -> Option<FocusedTabStop> {
        self.next_frame
            .focused_tab_stop
            .filter(|stop| Some(stop.focus) == self.focus)
    }

    /// Where what has the keyboard's focus was last drawn, if that's a Tab
    /// stop: for what hears an event, between frames.
    pub fn focused_bounds(&self) -> Option<Bounds<Pixels>> {
        let stop = self.rendered_frame.focused_tab_stop?;
        (Some(stop.focus) == self.focus).then_some(stop.bounds)
    }

    /// Says that the focused control being painted lights all of `bounds`,
    /// its corners `radius`, rather than its own shape, as a row on a card
    /// lights wider than its words: the focus ring goes round that. For the
    /// control's own fill to call as it paints; nothing for a control
    /// without the focus.
    pub fn focused_tab_stop_fills(&mut self, bounds: Bounds<Pixels>, radius: Pixels) {
        let focus = self.focus;
        let Some(stop) = self
            .next_frame
            .focused_tab_stop
            .as_mut()
            .filter(|stop| Some(stop.focus) == focus)
        else {
            return;
        };
        // Another's fill, painted after the focused one.
        if !stop.bounds.contains(&bounds.center()) || !bounds.contains(&stop.bounds.center()) {
            return;
        }
        stop.bounds = bounds;
        stop.corners = Corners::all(radius);
    }

    /// Obtain the currently focused [`FocusHandle`]. If no elements are focused, returns `None`.
    pub fn focused(&self, cx: &App) -> Option<FocusHandle> {
        self.focus
            .and_then(|id| FocusHandle::for_id(id, &cx.focus_handles))
    }

    /// Move focus to the element associated with the given [`FocusHandle`].
    pub fn focus(&mut self, handle: &FocusHandle) {
        if !self.focus_enabled || self.focus == Some(handle.id) {
            return;
        }

        self.focus = Some(handle.id);
        self.reveal_input = self.types_on_screen();
        self.focus_showed = None;
        self.heading_to_end = None;
        self.focus_arrival = None;
        self.clear_pending_keystrokes();
        self.refresh();
    }

    /// Remove focus from all elements within this context's window.
    pub fn blur(&mut self) {
        if !self.focus_enabled {
            return;
        }

        self.focus = None;
        self.refresh();
    }

    /// What has the focus, for [`Window::return_focus`] once it's shown again,
    /// such as a page that another opens over.
    pub fn keep_focus(&self, cx: &App) -> Option<KeptFocus> {
        let focus = self.focused(cx)?;
        let own = self.own_focus.as_ref().filter(|(_, own)| *own == focus);
        Some(KeptFocus {
            element: own.map(|(element, _)| *element),
            focus,
        })
    }

    /// Gives the focus back to what had it. An element that made its own
    /// handle, as any with a `tab_index` does, takes it as it's drawn next.
    pub fn return_focus(&mut self, kept: &KeptFocus) {
        self.returning_focus = kept.element.map(|element| (element, kept.focus.clone()));
        self.focus(&kept.focus);
    }

    /// Move focus to next tab stop.
    pub fn focus_next(&mut self) {
        if !self.focus_enabled {
            return;
        }

        if let Some(handle) = self.rendered_frame.tab_stops.next(self.focus.as_ref()) {
            self.focus(&handle);
            self.reveal_focus = true;
            self.focus_line = None;
        }
    }

    /// Move focus to previous tab stop.
    pub fn focus_prev(&mut self) {
        if !self.focus_enabled {
            return;
        }

        if let Some(handle) = self.rendered_frame.tab_stops.prev(self.focus.as_ref()) {
            self.focus(&handle);
            self.reveal_focus = true;
            self.focus_line = None;
        }
    }

    fn step_section(&mut self, back: bool) {
        if !self.focus_enabled {
            return;
        }
        self.remember_section();
        let stops = &self.rendered_frame.tab_stops;
        let remembered = &self.section_focus;
        let left = self.last_stop.and_then(|(_, place)| place.section);
        if let Some(handle) = stops.next_section(self.focus.as_ref(), left, back, |section| {
            remembered.get(&section).copied()
        }) {
            self.focus(&handle);
            self.reveal_focus = true;
            self.focus_line = None;
        }
    }

    /// Notes the focused stop as its section's, as the keyboard moves the
    /// focus on, for Tab to come back to.
    fn remember_section(&mut self) {
        if let Some(focus) = self.focus
            && let Some(section) = self.rendered_frame.tab_stops.section(&focus)
        {
            self.section_focus.insert(section, focus);
        }
    }

    /// Forgets where the focus was in the focus sections the frame just
    /// drawn no longer has, so the map doesn't grow with every section a
    /// window ever showed.
    fn forget_gone_sections(&mut self) {
        // What's painted from a recording has its sections still.
        if self.section_focus.is_empty() || self.recordings.painted > 0 {
            return;
        }
        let present: FxHashSet<u64> = self.rendered_frame.tab_stops.sections().collect();
        self.section_focus
            .retain(|section, _| present.contains(section));
    }

    /// Whether the focus is being moved by the keyboard: on with any key
    /// but Escape and typing ([`Window::typed`]), off with a press of the pointer, or once no key has come
    /// for three seconds. While it's on, the focused control shows its ring
    /// and its hover state. The focus itself stays where it is.
    pub fn focus_visible(&self) -> bool {
        self.focus_visible
    }

    /// Whether the keyboard had moved the focus before the key now being
    /// pressed, hidden since or not. What a
    /// shortcut opens (a search) keeps this, and gives it back to
    /// [`Window::set_focus_visible`] as it closes: a control nobody had moved
    /// to isn't lit for it.
    pub fn focus_was_visible(&self) -> bool {
        self.focus_was_by_keys
    }

    /// Sets [`Window::focus_visible`], drawing again when it changes: for a
    /// controller's input, which turns it on as keys do. Each call that turns
    /// it on keeps it for three seconds more.
    pub fn set_focus_visible(&mut self, visible: bool) {
        self.focus_by_keys = visible;
        self.focus_showed = None;
        // The next draw starts the wait.
        self.focus_idle = None;
        if visible || self.focus_visible {
            self.focus_visible = visible;
            self.refresh();
        }
    }

    /// The key being pressed was typing: it wrote in the field that has the focus, or moved
    /// its caret. That doesn't show the focus, as any other key does: it stays shown or
    /// hidden, as it was. For what takes text to call as it takes a key.
    pub fn typed(&mut self) {
        self.reveal_input = self.types_on_screen();
        if self.focus_showed.take() == Some(false) && self.focus_visible {
            self.focus_visible = false;
            self.focus_idle = None;
            self.refresh();
        }
    }

    /// Hides the focus once no key has come for [`FOCUS_IDLE`] from now.
    fn hide_idle_focus(&mut self, cx: &App) {
        self.focus_idle = Some(self.spawn(cx, async move |cx| {
            cx.background_executor().timer(FOCUS_IDLE).await;
            cx.update(|window, _| {
                window.focus_visible = false;
                window.refresh();
            })
            .ok();
        }));
    }

    /// Moves focus to the nearest tab stop toward `direction` on screen,
    /// as an arrow key does when nothing focused takes it, or a
    /// controller's d-pad: scrolled into view if it's out of it. Moves up
    /// or down keep to the column they started in, moves across to the
    /// row. With nothing focused, the stop nearest the top left. Whether
    /// focus moved.
    pub fn focus_toward(&mut self, direction: FocusDirection) -> bool {
        self.step_toward(direction, None)
    }

    /// Keeps the arrow being pressed inside `area`, if nothing takes it: it
    /// moves the focus to a stop in there or not at all, never to the page
    /// behind. With the focus on `area` itself, to its stop nearest the top
    /// left. For a dialog's `on_key_down`; what's around it still hears the
    /// key, so an app can give the arrows a meaning of its own there. The
    /// innermost area of several counts.
    pub fn keep_arrows_within(&mut self, area: &FocusHandle) {
        self.arrow_area.get_or_insert_with(|| area.clone());
    }

    /// Accessor for the text system.
    pub fn text_system(&self) -> &Arc<WindowTextSystem> {
        &self.text_system
    }

    /// The current text style. Which is composed of all the style refinements provided to `with_text_style`.
    pub fn text_style(&self) -> TextStyle {
        let mut styles = self.text_styles.borrow_mut();
        // Only the levels pushed since it was last asked are refined.
        while styles.len() < self.text_style_stack.len() {
            let mut style = styles.last().cloned().unwrap_or_default();
            style.refine(&self.text_style_stack[styles.len()]);
            styles.push(style);
        }
        styles.last().cloned().unwrap_or_default()
    }

    /// Check if the platform window is maximized
    /// On some platforms (namely Windows) this is different than the bounds being the size of the display
    pub fn is_maximized(&self) -> bool {
        self.platform_window.is_maximized()
    }

    /// request a certain window decoration (Wayland)
    pub fn request_decorations(&self, decorations: WindowDecorations) {
        self.platform_window.request_decorations(decorations);
    }

    /// Start a window resize operation (Wayland)
    pub fn start_window_resize(&self, edge: ResizeEdge) {
        self.platform_window.start_window_resize(edge);
    }

    /// Return the `WindowBounds` to indicate that how a window should be opened
    /// after it has been closed
    pub fn window_bounds(&self) -> WindowBounds {
        self.platform_window.window_bounds()
    }

    /// Return the `WindowBounds` excluding insets (Wayland and X11)
    pub fn inner_window_bounds(&self) -> WindowBounds {
        self.platform_window.inner_window_bounds()
    }

    /// Dispatch the given action on the currently focused element.
    pub fn dispatch_action(&mut self, action: Box<dyn Action>, cx: &mut App) {
        let focus_id = self.focus;

        let window = self.handle;
        cx.defer(move |cx| {
            window
                .update(cx, |_, window, cx| {
                    let node_id = window.focus_node_id_in_rendered_frame(focus_id);
                    window.dispatch_action_on_node(node_id, action.as_ref(), cx);
                })
                .log_err();
        })
    }

    pub(crate) fn dispatch_keystroke_observers(
        &mut self,
        event: &dyn Any,
        action: Option<Box<dyn Action>>,
        context_stack: Vec<KeyContext>,
        cx: &mut App,
    ) {
        let Some(key_down_event) = event.downcast_ref::<KeyDownEvent>() else {
            return;
        };

        cx.keystroke_observers.clone().retain(&(), move |callback| {
            (callback)(
                &KeystrokeEvent {
                    keystroke: key_down_event.keystroke.clone(),
                    action: action.as_ref().map(|action| action.boxed_clone()),
                    context_stack: context_stack.clone(),
                },
                self,
                cx,
            )
        });
    }

    pub(crate) fn dispatch_keystroke_interceptors(
        &mut self,
        event: &dyn Any,
        context_stack: Vec<KeyContext>,
        cx: &mut App,
    ) {
        let Some(key_down_event) = event.downcast_ref::<KeyDownEvent>() else {
            return;
        };

        cx.keystroke_interceptors
            .clone()
            .retain(&(), move |callback| {
                (callback)(
                    &KeystrokeEvent {
                        keystroke: key_down_event.keystroke.clone(),
                        action: None,
                        context_stack: context_stack.clone(),
                    },
                    self,
                    cx,
                )
            });
    }

    /// Schedules the given function to be run at the end of the current effect cycle, allowing entities
    /// that are currently on the stack to be returned to the app.
    pub fn defer(&self, cx: &mut App, f: impl FnOnce(&mut Window, &mut App) + 'static) {
        let handle = self.handle;
        cx.defer(move |cx| {
            handle.update(cx, |_, window, cx| f(window, cx)).ok();
        });
    }

    /// Subscribe to events emitted by a entity.
    /// The entity to which you're subscribing must implement the [`EventEmitter`] trait.
    /// The callback will be invoked a handle to the emitting entity, the event, and a window context for the current window.
    pub fn observe<T: 'static>(
        &mut self,
        observed: &Entity<T>,
        cx: &mut App,
        mut on_notify: impl FnMut(Entity<T>, &mut Window, &mut App) + 'static,
    ) -> Subscription {
        let entity_id = observed.entity_id();
        let observed = observed.downgrade();
        let window_handle = self.handle;
        cx.new_observer(
            entity_id,
            Box::new(move |cx| {
                window_handle
                    .update(cx, |_, window, cx| {
                        if let Some(handle) = observed.upgrade() {
                            on_notify(handle, window, cx);
                            true
                        } else {
                            false
                        }
                    })
                    .unwrap_or(false)
            }),
        )
    }

    /// Subscribe to events emitted by a entity.
    /// The entity to which you're subscribing must implement the [`EventEmitter`] trait.
    /// The callback will be invoked a handle to the emitting entity, the event, and a window context for the current window.
    pub fn subscribe<Emitter, Evt>(
        &mut self,
        entity: &Entity<Emitter>,
        cx: &mut App,
        mut on_event: impl FnMut(Entity<Emitter>, &Evt, &mut Window, &mut App) + 'static,
    ) -> Subscription
    where
        Emitter: EventEmitter<Evt>,
        Evt: 'static,
    {
        let entity_id = entity.entity_id();
        let handle = entity.downgrade();
        let window_handle = self.handle;
        cx.new_subscription(
            entity_id,
            (
                TypeId::of::<Evt>(),
                Box::new(move |event, cx| {
                    window_handle
                        .update(cx, |_, window, cx| {
                            if let Some(entity) = handle.upgrade() {
                                let event = event.downcast_ref().expect("invalid event type");
                                on_event(entity, event, window, cx);
                                true
                            } else {
                                false
                            }
                        })
                        .unwrap_or(false)
                }),
            ),
        )
    }

    /// Register a callback to be invoked when the given `Entity` is released.
    pub fn observe_release<T>(
        &self,
        entity: &Entity<T>,
        cx: &mut App,
        on_release: impl FnOnce(&mut T, &mut Window, &mut App) + 'static,
    ) -> Subscription
    where
        T: 'static,
    {
        let entity_id = entity.entity_id();
        let window_handle = self.handle;
        let (subscription, activate) = cx.release_listeners.insert(
            entity_id,
            Box::new(move |entity, cx| {
                let entity = entity.downcast_mut().expect("invalid entity type");
                let _ = window_handle.update(cx, |_, window, cx| on_release(entity, window, cx));
            }),
        );
        activate();
        subscription
    }

    /// Creates an [`AsyncWindowContext`], which has a static lifetime and can be held across
    /// await points in async code.
    pub fn to_async(&self, cx: &App) -> AsyncWindowContext {
        AsyncWindowContext::new_context(cx.to_async(), self.handle)
    }

    /// Schedule the given closure to be run directly after the current frame is rendered.
    pub fn on_next_frame(&self, callback: impl FnOnce(&mut Window, &mut App) + 'static) {
        RefCell::borrow_mut(&self.next_frame_callbacks).push(Box::new(callback));
        self.invalidator.wake();
    }

    /// Runs what waits for the next frame, as the display does: a test's
    /// window has none.
    #[cfg(any(test, feature = "test-support"))]
    pub fn run_next_frame(&mut self, cx: &mut App) {
        for callback in self.next_frame_callbacks.take() {
            callback(self, cx);
        }
    }

    /// Shows or hides the compositor's icon for the app's own native file
    /// drag: hidden while the app draws the drag itself over its window, so
    /// a drop or cancel there continues from what is on screen.
    pub fn set_drag_icon_visible(&self, visible: bool) {
        self.platform_window.set_drag_icon_visible(visible);
    }

    /// Says whether a drop of the app's own native file drag would be taken
    /// where the pointer is. Declined, the compositor counts the drop as
    /// failed and animates the drag icon back to where it began.
    pub fn set_drop_accepted(&self, accepted: bool) {
        self.platform_window.set_drop_accepted(accepted);
    }

    /// As [`Window::request_animation_frame`], for something moving across
    /// the window ([`Window::set_moving`]).
    pub fn request_moving_frame(&self) {
        let entity = self.current_view();
        self.on_next_frame(move |window, cx| {
            window.set_moving();
            cx.notify(entity);
        });
    }

    /// Says the next frame is one of something moving across the window (a
    /// page swiped, a list scrolled), so what [`crate::kept`] holds and
    /// hasn't changed is painted from its recording. Not for a colour fading
    /// or a button pressed, which move nothing.
    pub fn set_moving(&mut self) {
        self.recordings.moving = true;
    }

    /// Whether this frame paints recordings where it has them.
    pub(crate) fn draws_recordings(&self, cx: &App) -> bool {
        (self.recordings.moving || self.recordings.stopping.is_some())
            && !self.a11y.is_active()
            && !cx.has_active_drag()
            && self.element_zoom.is_none()
    }

    pub(crate) fn painted_recording(&mut self) {
        self.recordings.painted += 1;
    }

    /// Keeps element states for another frame, their elements not drawn.
    pub(crate) fn keep_states(&mut self, states: &[(GlobalElementId, TypeId)]) {
        self.next_frame.accessed_element_states.extend(states);
    }

    /// Keeps lines of text shaped for the last frame, and says where they
    /// are in this one.
    pub(crate) fn keep_lines(&mut self, lines: Range<LineLayoutIndex>) -> Range<LineLayoutIndex> {
        let start = self.text_system.layout_index();
        self.text_system.reuse_layouts(lines);
        start..self.text_system.layout_index()
    }

    /// Keep enclosing [`crate::kept`] recordings live when an animation
    /// already has its next frame scheduled. This asks for no extra frame.
    pub fn mark_animating(&mut self) {
        self.recordings.animating = self.recordings.animating.wrapping_add(1);
    }

    /// Whether a child requested a frame or marked itself as animating
    /// while it was drawn is detected by comparing these before and after.
    pub(crate) fn frames_asked(&self) -> (usize, usize) {
        (RefCell::borrow(&self.next_frame_callbacks).len(), self.recordings.animating)
    }

    /// The pointer, if it's in the window and what's being drawn isn't
    /// clipped away there.
    pub(crate) fn pointer_in_sight(&self) -> Option<Point<Pixels>> {
        // Recorded hover regions only respond to a real pointer.
        if self.pointer_is_finger() {
            return None;
        }
        // What's painted to slide is clipped to more than can be seen.
        let slide = self.sliding.map(|ix| &self.next_frame.slides[ix].clip.bounds);
        let seen = !self.pointer_outside
            && self.content_mask().bounds.contains(&self.mouse_position)
            && slide.is_none_or(|clip| clip.contains(&self.mouse_position));
        seen.then_some(self.mouse_position)
    }

    /// What answers the pointer of all that's been laid out since `start`,
    /// from `origin`.
    pub(crate) fn hitboxes_since(
        &self,
        start: &PrepaintStateIndex,
        origin: Point<Pixels>,
    ) -> Vec<Bounds<Pixels>> {
        let hitboxes = &self.next_frame.hitboxes[start.hitboxes_index..];
        let seen = hitboxes.iter().map(|hitbox| hitbox.bounds.intersect(&hitbox.content_mask.bounds));
        seen.map(|seen| Bounds::new(seen.origin - origin, seen.size)).collect()
    }

    /// Ends the prepaint of something recorded with nothing clipping it: what
    /// can be pressed there is clipped to `clip` again. Gives the lines it
    /// shaped and the states its elements keep, or nothing if a recording can't stand for it: it has the
    /// focus, or something drawn over the window.
    pub(crate) fn end_recorded_prepaint(
        &mut self,
        start: PrepaintStateIndex,
        clip: &ContentMask<Pixels>,
    ) -> Option<(Range<LineLayoutIndex>, Vec<(GlobalElementId, TypeId)>)> {
        for hitbox in &mut self.next_frame.hitboxes[start.hitboxes_index..] {
            hitbox.content_mask = hitbox.content_mask.intersect(clip);
        }
        let over = self.next_frame.deferred_draws.len() > start.deferred_draws_index;
        let focused = self.next_frame.dispatch_tree.focused_since(start.dispatch_tree_index, self.focus);
        let states = &self.next_frame.accessed_element_states[start.accessed_element_states_index..];
        (!over && !focused)
            .then(|| (start.line_layout_index..self.text_system.layout_index(), states.to_vec()))
    }

    /// Ends the paint of something recorded: its lines and the states its
    /// elements keep, or nothing if text is typed there.
    pub(crate) fn end_recorded_paint(
        &mut self,
        start: PaintIndex,
    ) -> Option<(Range<LineLayoutIndex>, Vec<(GlobalElementId, TypeId)>)> {
        let typed = self.next_frame.input_handlers.len() > start.input_handlers_index;
        let states = self.next_frame.accessed_element_states[start.accessed_element_states_index..].to_vec();
        (!typed).then(|| (start.line_layout_index..self.text_system.layout_index(), states))
    }

    /// Paints what was recorded, `by` further on.
    pub(crate) fn paint_recording(&mut self, picture: &Picture, depth: u32, by: Point<Pixels>) {
        let scale = self.scale_factor;
        // On whole pixels, as it was recorded: letters are.
        let by = by.map(|by| ScaledPixels((by.0 * scale).round()));
        if !picture.moving.is_empty() {
            return self.paint_kept(picture, by, None);
        }
        let clip = self.content_mask().scale(scale);
        let all = 0..picture.scene.len();
        self.next_frame.scene.paint_moved(&picture.scene, all, by, &clip, depth);
    }

    /// Ends a frame's recordings: if it had any, they're drawn themselves
    /// again once no more come.
    fn finish_recordings(&mut self, cx: &mut App) {
        let recordings = &mut self.recordings;
        recordings.motions += mem::take(&mut recordings.moving) as usize;
        recordings.shown = mem::take(&mut recordings.painted);
        if recordings.shown == 0 || recordings.stopping.is_some() {
            return;
        }
        let mut motions = recordings.motions;
        self.recordings.stopping = Some(self.spawn(cx, async move |cx| {
            loop {
                cx.background_executor().timer(RECORDINGS_STOP).await;
                let stopped = cx.update(|window, _| {
                    let stopped = window.recordings.motions == motions;
                    motions = window.recordings.motions;
                    if stopped {
                        window.recordings.stop();
                        window.refresh();
                    }
                    stopped
                });
                if stopped.unwrap_or(true) {
                    break;
                }
            }
        }));
    }

    /// Draws the window itself if it shows recordings, for an event that
    /// what they're of should hear.
    fn draw_recorded(&mut self, event: &PlatformInput, cx: &mut App) {
        if self.recordings.shown == 0 {
            return;
        }
        match event {
            PlatformInput::MouseDown(_) | PlatformInput::MouseUp(_) | PlatformInput::KeyDown(_) => {
                self.recordings.stop();
                self.draw(cx).clear();
                self.refresh();
            }
            // The start of a swipe: what's under it may scroll.
            PlatformInput::ScrollWheel(wheel) if wheel.touch_phase == crate::TouchPhase::Started => {
                self.recordings.stop();
                self.draw(cx).clear();
                self.refresh();
            }
            // A captured finger drag has no hover. Keep recorded content
            // until release, while still dispatching every movement.
            PlatformInput::MouseMove(event)
                if !(self.pointer_is_finger() && event.pressed_button.is_some()) =>
            {
                self.recordings.stop();
                self.refresh();
            }
            _ => {}
        }
    }

    /// Schedule a frame to be drawn on the next animation frame.
    ///
    /// This is useful for elements that need to animate continuously, such as a video player or an animated GIF.
    /// It will cause the window to redraw on the next frame, even if no other changes have occurred.
    ///
    /// If called from within a view, it will notify that view on the next frame. Otherwise, it will refresh the entire window.
    pub fn request_animation_frame(&self) {
        let entity = self.current_view();
        self.on_next_frame(move |_, cx| cx.notify(entity));
    }

    /// Spawn the future returned by the given closure on the application thread pool.
    /// The closure is provided a handle to the current window and an `AsyncWindowContext` for
    /// use within your future.
    #[track_caller]
    pub fn spawn<AsyncFn, R>(&self, cx: &App, f: AsyncFn) -> Task<R>
    where
        R: 'static,
        AsyncFn: AsyncFnOnce(&mut AsyncWindowContext) -> R + 'static,
    {
        let handle = self.handle;
        cx.spawn(async move |app| {
            let mut async_window_cx = AsyncWindowContext::new_context(app.clone(), handle);
            f(&mut async_window_cx).await
        })
    }

    fn bounds_changed(&mut self, cx: &mut App) {
        self.scale_factor = self.platform_window.scale_factor();
        self.text_system.set_scale_factor(self.scale_factor);
        let size = self.platform_window.content_size();
        // The keyboard can arrive well after focus, or grow as its layout changes.
        if size.height < self.viewport_size.height && self.types_on_screen() {
            self.reveal_input = true;
        }
        self.viewport_size = size;
        self.display_id = self.platform_window.display().map(|display| display.id());

        self.refresh();

        self.bounds_observers
            .clone()
            .retain(&(), |callback| callback(self, cx));
    }

    /// Returns the bounds of the current window in the global coordinate space, which could span across multiple displays.
    pub fn bounds(&self) -> Bounds<Pixels> {
        self.platform_window.bounds()
    }

    /// Set the content size of the window.
    pub fn resize(&mut self, size: Size<Pixels>) {
        self.platform_window.resize(size);
    }

    /// Returns whether or not the window is currently fullscreen
    pub fn is_fullscreen(&self) -> bool {
        self.platform_window.is_fullscreen()
    }

    pub(crate) fn appearance_changed(&mut self, cx: &mut App) {
        self.appearance = self.platform_window.appearance();

        self.appearance_observers
            .clone()
            .retain(&(), |callback| callback(self, cx));
    }

    /// Returns the appearance of the current window.
    pub fn appearance(&self) -> WindowAppearance {
        self.appearance
    }

    pub(crate) fn display_colour_changed(&mut self, cx: &mut App) {
        let colour = self.platform_window.display_colour();
        if colour == self.display_colour {
            return;
        }
        self.display_colour = colour;
        // Pictures switch between their HDR and SDR frames.
        self.refresh();
        self.display_colour_observers
            .clone()
            .retain(&(), |callback| callback(self, cx));
    }

    /// What the window's display can show, and whether the window is drawn
    /// in HDR there. In HDR, HDR pictures (`RenderImage::hdr_peak`) are
    /// drawn at their true brightness, up to
    /// [`DisplayColour::headroom`](crate::DisplayColour::headroom) times
    /// reference white; the interface looks as it does in SDR. Follow
    /// changes with [`Window::observe_display_colour`]. `docs/hdr.md`.
    pub fn display_colour(&self) -> crate::DisplayColour {
        self.display_colour
    }

    /// Returns the size of the drawable area within the window.
    pub fn viewport_size(&self) -> Size<Pixels> {
        self.viewport_size
    }

    /// Returns whether this window is focused by the operating system (receiving key events).
    pub fn is_window_active(&self) -> bool {
        self.active.get()
    }

    /// Returns whether this window is considered to be the window
    /// that currently owns the mouse cursor.
    pub fn is_window_hovered(&self) -> bool {
        self.hovered.get()
    }

    /// Toggle zoom on the window.
    pub fn zoom_window(&self) {
        self.platform_window.zoom();
    }

    /// Opens the native title bar context menu, useful when implementing client side decorations (Wayland and X11)
    pub fn show_window_menu(&self, position: Point<Pixels>) {
        self.platform_window.show_window_menu(position)
    }

    /// Tells the compositor to take control of window movement (Wayland and X11)
    ///
    /// Events may not be received during a move operation.
    /// Offer local file URIs through the native desktop drag protocol.
    pub fn start_file_drag(
        &self,
        paths: &[std::path::PathBuf],
        image: Option<Arc<RenderImage>>,
        finished: impl FnOnce(bool) + 'static,
    ) -> bool {
        self.platform_window
            .start_file_drag(paths, image, Box::new(finished))
    }
    /// Hands the drag under way in this window to the compositor, so that a
    /// window opened from now on can go with the pointer
    /// ([`WindowOptions::carried`](crate::WindowOptions::carried)). Back in
    /// this window, the drag goes on as it was: it hears the pointer move, and
    /// let go. `heard` is told as that changes. False where the compositor
    /// can't, or nothing is pressed.
    pub fn start_window_drag(
        &self,
        cx: &App,
        heard: impl Fn(crate::WindowDrag, &mut App) + 'static,
    ) -> bool {
        let app = cx.to_async();
        self.platform_window.start_window_drag(Box::new(move |event| {
            let _ = app.update(|cx| heard(event, cx));
        }))
    }

    /// Opens what's in the window out from `from`, rounded at `radius`, until
    /// it fills it. `cover` draws over it meanwhile, given how far it has got,
    /// from 0 to 1. With animations off it's simply there.
    pub fn open_out(
        &mut self,
        from: Bounds<Pixels>,
        radius: Pixels,
        cover: impl Fn(f32) -> AnyElement + 'static,
        cx: &App,
    ) {
        self.opening = cx.animations_enabled().then(|| Opening {
            from,
            radius,
            began: crate::clock::now(),
            cover: Box::new(cover),
        });
        self.refresh();
    }

    /// Whether the compositor owns the current file drag visual.
    pub fn native_file_drag_active(&self) -> bool {
        self.platform_window.native_file_drag_active()
    }

    /// Ask the compositor to move this window. The press that started the
    /// move clicks nothing when it's let go (if the compositor hands the
    /// release back at all), whatever it was on: a header's button the drag
    /// began on stays unpressed.
    pub fn start_window_move(&self) {
        self.press_moved_window.set(true);
        self.platform_window.start_window_move()
    }

    /// Whether the press now held moved the window, so letting it go is no
    /// click ([`Window::start_window_move`]).
    pub fn press_moved_window(&self) -> bool {
        self.press_moved_window.get()
    }

    /// When using client side decorations, set this to the width of the invisible decorations (Wayland and X11)
    pub fn set_client_inset(&mut self, inset: Pixels) {
        self.client_inset = Some(inset);
        self.platform_window.set_client_inset(inset);
    }

    /// The room between the window's foot and the screen's that the system keeps, such as
    /// for a phone's home indicator or its keyboard. The window ends above it.
    pub fn kept_below(&self) -> Pixels {
        self.platform_window.kept_below()
    }

    /// The root layout size. A page behind a dialog keeps its full height
    /// while the dialog moves with the on-screen keyboard.
    pub fn page_size(&self) -> Size<Pixels> {
        let mut size = self.viewport_size();
        size.height += self.under_keyboard();
        size
    }

    /// Has the page keep its height while a keyboard comes up, and go on under that, rather
    /// than be fitted to what's left: for what lies over the page and has the keyboard to
    /// itself, such as a dialog. Call it each time that's drawn. It keeps clear of the
    /// keyboard itself, being [`Self::under_keyboard`] short of the page's foot.
    pub fn hold_page(&mut self) {
        self.dialog_over = true;
    }

    /// Has the window laid out once as a keyboard slides, for the most room there is on its
    /// way, and again when it's there, for what [holds the page](Self::hold_page) and moves
    /// with the keyboard itself: by what this gives, each time it's asked. Laid out at every
    /// step, a sheet over a full page went up in jerks. Not for what is `scrolled`, which the
    /// room would pull down at once as the keyboard goes.
    pub fn slide_over_keyboard(&self, scrolled: bool) -> crate::KeyboardSlide {
        let up = self.under_keyboard() > Pixels::ZERO;
        self.platform_window.slide_keyboard(!(scrolled && up));
        self.platform_window.keyboard_slide()
    }

    /// Has a phone's keyboard stay as it is, though a field no longer has the focus: for a
    /// menu, which gives it back. Call it each time that's drawn.
    pub fn hold_keyboard(&mut self) {
        self.keyboard_held = true;
    }

    /// How far the page goes on under the window's foot, behind a keyboard
    /// ([`Self::hold_page`]).
    pub fn under_keyboard(&self) -> Pixels {
        match self.page_held {
            true => (self.kept_below() - self.kept_at_rest).max(Pixels::ZERO),
            false => Pixels::ZERO,
        }
    }

    /// Whether the page is held for the frame about to be drawn: under a dialog, and until
    /// the keyboard has gone after it, or it would shrink then for a moment.
    fn settle_page(&mut self) {
        /// The most a phone keeps for its home indicator. More is a keyboard.
        const HOME: Pixels = px(34.);
        let kept = self.kept_below();
        if kept <= HOME {
            self.kept_at_rest = kept;
        }
        let going = self.page_held
            && kept > self.kept_at_rest
            && self.rendered_frame.input_handlers.is_empty();
        self.page_held = std::mem::take(&mut self.dialog_over) || going;
        if !self.page_held {
            self.platform_window.slide_keyboard(false);
        }
    }

    /// Whether its keyboard is on the screen, as a phone's is: it covers part of the window
    /// while it's up, and has no keys for shortcuts.
    pub fn types_on_screen(&self) -> bool {
        self.platform_window.types_on_screen()
    }

    /// Returns the client_inset value by [`Self::set_client_inset`].
    pub fn client_inset(&self) -> Option<Pixels> {
        self.client_inset
    }

    /// Returns whether the title bar window controls need to be rendered by the application (Wayland and X11)
    pub fn window_decorations(&self) -> Decorations {
        self.platform_window.window_decorations()
    }

    /// Returns which window controls are currently visible (Wayland)
    pub fn window_controls(&self) -> WindowControls {
        self.platform_window.window_controls()
    }

    /// Sets the application identifier.
    pub fn set_app_id(&mut self, app_id: &str) {
        self.platform_window.set_app_id(app_id);
    }

    /// Sets the window background appearance.
    pub fn set_background_appearance(&self, background_appearance: WindowBackgroundAppearance) {
        self.background_blurred
            .set(background_appearance == WindowBackgroundAppearance::Blurred);
        self.platform_window
            .set_background_appearance(background_appearance);
    }

    /// Determine the display on which the window is visible.
    pub fn display(&self, cx: &App) -> Option<Rc<dyn PlatformDisplay>> {
        cx.platform
            .displays()
            .into_iter()
            .find(|display| Some(display.id()) == self.display_id)
    }

    /// How many times a second the display the window is on refreshes, if
    /// the platform says: what to pace drawing of one's own at (a video, or
    /// another process's frames). On Wayland, the current mode of the
    /// output the window is mostly on.
    pub fn refresh_rate(&self) -> Option<f32> {
        self.platform_window.display()?.refresh_rate()
    }

    /// The scale factor of the display associated with the window. For example, it could
    /// return 2.0 for a "retina" display, indicating that each logical pixel should actually
    /// be rendered as two pixels on screen.
    pub fn scale_factor(&self) -> f32 {
        self.scale_factor
    }

    /// The size of an em for the base font of the application. Adjusting this value allows the
    /// The corner radius of what the window draws, so a blurred
    /// background ([`WindowBackgroundAppearance::Blurred`]) follows its
    /// rounded corners rather than showing past them.
    pub fn set_background_corner_radius(&self, radius: Pixels) {
        self.platform_window.set_background_corner_radius(radius);
    }

    /// Tells the platform window where the frame just drawn wants
    /// the desktop blurred behind it ([`crate::BlurShape`]), when that
    /// changed.
    fn send_blur_shapes(&mut self) {
        let scene = &self.rendered_frame.scene;
        let blurred = self.background_blurred.get();
        // Nothing blurred, and nothing was before: no need to look through
        // the frame's quads.
        if !blurred
            && scene.backdrops.is_empty()
            && self
                .blur_shapes_sent
                .as_ref()
                .is_none_or(|(background, panels)| background.is_none() && panels.is_empty())
        {
            if self.blur_shapes_sent.is_none() {
                self.platform_window.set_blur_shapes(None, Vec::new());
                self.blur_shapes_sent = Some((None, Vec::new()));
            }
            return;
        }
        let scale = self.scale_factor();
        let logical = |scaled: ScaledPixels| px(scaled.0 / scale);
        let mut panels = mem::take(&mut self.blur_panels_scratch);
        panels.clear();
        panels.extend(
            scene
                .backdrops
                .iter()
                .filter(|backdrop| backdrop.opacity > 0. && backdrop.blur_radius.0 > 0.)
                .filter_map(|backdrop| {
                    let shown = backdrop.bounds.intersect(&backdrop.content_mask.bounds);
                    (!shown.is_empty()).then(|| crate::BlurShape {
                        bounds: shown.map(logical),
                        corner_radii: backdrop.corner_radii.map(|radius| logical(*radius)),
                    })
                }),
        );
        // The window's background, when it's blurred: the first visible
        // quad covering what the window draws inside its client-side shadow.
        let background = if blurred {
            let inset = self.client_inset.unwrap_or_default();
            let viewport = self.viewport_size();
            let drawn = Bounds::new(
                point(inset, inset),
                size(viewport.width - inset * 2., viewport.height - inset * 2.),
            );
            let covers = |bounds: &Bounds<Pixels>| {
                let slack = px(1.);
                bounds.origin.x <= drawn.origin.x + slack
                    && bounds.origin.y <= drawn.origin.y + slack
                    && bounds.bottom_right().x + slack >= drawn.bottom_right().x
                    && bounds.bottom_right().y + slack >= drawn.bottom_right().y
            };
            scene
                .quads
                .iter()
                .filter(|quad| !quad.background.is_transparent())
                .min_by_key(|quad| quad.order)
                .map(|quad| (quad.bounds.map(logical), &quad.corner_radii))
                .filter(|(bounds, _)| covers(bounds))
                .map(|(_, radii)| radii.map(|radius| logical(*radius)))
        } else {
            None
        };
        let unchanged = self
            .blur_shapes_sent
            .as_ref()
            .is_some_and(|(sent_background, sent_panels)| {
                *sent_background == background && *sent_panels == panels
            });
        if !unchanged {
            self.platform_window
                .set_blur_shapes(background, panels.clone());
            self.blur_shapes_sent = Some((background, panels.clone()));
        }
        self.blur_panels_scratch = panels;
    }

    /// UI to scale, just like zooming a web page.
    pub fn rem_size(&self) -> Pixels {
        self.rem_size_override_stack
            .last()
            .copied()
            .unwrap_or(self.rem_size)
    }

    /// Acquire a globally unique identifier for the given ElementId.
    /// Only valid for the duration of the provided closure.
    pub fn with_global_id<R>(
        &mut self,
        element_id: ElementId,
        f: impl FnOnce(&GlobalElementId, &mut Self) -> R,
    ) -> R {
        let global_id = self.element_id_stack.push(&element_id);
        let result = f(&global_id, self);
        self.element_id_stack.pop();
        result
    }

    /// The line height associated with the current text style.
    pub fn line_height(&self) -> Pixels {
        self.text_style().line_height_in_pixels(self.rem_size())
    }

    /// Call to prevent the default action of an event. Currently only used to prevent
    /// parent elements from becoming focused on mouse down.
    pub fn prevent_default(&mut self) {
        self.default_prevented = true;
    }

    /// Reserve a horizontal slide for a control in this window, or release it.
    pub fn set_slide_origin(&mut self, origin: Option<Point<Pixels>>) {
        self.slide_origin = origin;
    }

    /// Whether a control is handling the slide that began at this position.
    pub fn handles_slide(&self, position: Point<Pixels>) -> bool {
        self.slide_origin == Some(position)
    }

    /// Takes the finger that has just landed: it drags what's under it from
    /// here on, where it would have scrolled, without being held first
    /// ([`crate::TouchHold::Held`]). Lifted where it landed, it still clicks.
    /// Only while a [`crate::TouchPhase::Started`] wheel event is dispatched.
    /// For what's small and there to be pulled, such as the end of selected text.
    pub fn take_finger(&mut self) {
        self.finger_taken = true;
    }

    /// Whether the pointer is a finger on a touchscreen, from when it lands until it has
    /// clicked or left: for what a mouse should light and a tap shouldn't.
    pub fn pointer_is_finger(&self) -> bool {
        self.finger
    }

    /// Whether a finger was used last rather than a mouse: for having there all the time
    /// what a mouse brings out by being over it. It's drawn again as that changes.
    pub fn touched(&self) -> bool {
        self.touched || self.types_on_screen()
    }

    /// The pointer moved or was pressed, by a mouse unless a finger has it.
    fn mouse_used(&mut self) {
        if !self.finger && std::mem::take(&mut self.touched) {
            self.refresh();
        }
    }

    /// Obtain whether default has been prevented for the event currently being dispatched.
    pub fn default_prevented(&self) -> bool {
        self.default_prevented
    }

    /// Whether something had room to scroll by the wheel event being
    /// dispatched: whatever holds it hears the event after, and leaves it
    /// alone then. A dialog drawn as a sheet is pulled down only by a swipe
    /// nothing in it scrolled for.
    pub fn scrolled(&self) -> bool {
        self.scrolled
    }

    /// Says something had room to scroll by the event being dispatched
    /// ([`Window::scrolled`]).
    pub(crate) fn note_scrolled(&mut self) {
        self.scrolled = true;
    }

    /// Keeps anything from being pulled down past its start by the scroll
    /// event being dispatched, as scrolled content is by fingers: for what
    /// follows them down itself then, as a sheet does. Called as the event is
    /// captured.
    pub fn keep_start_still(&mut self) {
        self.start_still = true;
    }

    /// Remembers what's been pulled past its end, for as the fingers lift.
    pub(crate) fn note_pulled(
        &mut self,
        motion: &Rc<RefCell<crate::element::wheel_motion::WheelMotion>>,
        view: EntityId,
    ) {
        let motion = Rc::downgrade(motion);
        if !self.pulled_scrolls.iter().any(|(known, _)| known.ptr_eq(&motion)) {
            self.pulled_scrolls.push((motion, view));
        }
    }

    /// The fingers lifted: all they pulled springs back, wherever the pointer
    /// is by now and whoever takes the event.
    fn let_go_of_pulled(&mut self, cx: &mut App) {
        for (motion, view) in mem::take(&mut self.pulled_scrolls) {
            if let Some(motion) = motion.upgrade() {
                motion.borrow_mut().let_go(crate::clock::now());
                cx.notify(view);
            }
        }
    }

    /// The fingers scrolling turned out to be doing something else, such as
    /// swiping a page away: what they pulled past its end until then springs
    /// back, and doesn't wait for them to lift. For whatever takes a swipe
    /// from what's under it.
    pub fn take_from_scrolling(&mut self, cx: &mut App) {
        for (motion, _) in &self.pulled_scrolls {
            if let Some(motion) = motion.upgrade() {
                // They were never going on that way.
                motion.borrow_mut().press();
            }
        }
        self.let_go_of_pulled(cx);
    }

    /// Determine whether the given action is available along the dispatch path to the currently focused element.
    pub fn is_action_available(&self, action: &dyn Action, _cx: &mut App) -> bool {
        let node_id = self.focus_node_id_in_rendered_frame(self.focus);
        self.rendered_frame
            .dispatch_tree
            .is_action_available(action, node_id)
    }

    /// The position of the mouse relative to the window.
    pub fn mouse_position(&self) -> Point<Pixels> {
        self.mouse_position
    }

    /// Whether a screen reader (or another assistive technology) is
    /// listening this frame, so the accessibility tree is being built: for
    /// an element of an app's own that only registers what a screen reader
    /// can do ([`Window::on_a11y_action`]) while one can.
    pub fn accessibility_active(&self) -> bool {
        self.a11y.is_active()
    }

    /// Records `bounds` under `selector` for tests
    /// ([`crate::VisualTestContext::debug_bounds`]), as a div's
    /// `debug_selector` does: for what an element paints itself (a canvas's
    /// rubber band). Nothing outside tests.
    pub fn insert_debug_bounds(&mut self, selector: &str, bounds: Bounds<Pixels>) {
        #[cfg(any(test, feature = "test-support"))]
        self.next_frame
            .debug_bounds
            .insert(selector.to_string(), bounds);
        #[cfg(not(any(test, feature = "test-support")))]
        let _ = (selector, bounds);
    }

    /// The current state of the keyboard's modifiers
    pub fn modifiers(&self) -> Modifiers {
        self.modifiers
    }

    /// The current state of the keyboard's capslock
    pub fn capslock(&self) -> Capslock {
        self.capslock
    }

    fn complete_frame(&self) {
        // Another frame is wanted for an animation (a callback for the next
        // frame), or for something that dirtied the window after it drew.
        let wants_another =
            self.invalidator.is_dirty() || !RefCell::borrow(&self.next_frame_callbacks).is_empty();
        self.platform_window.completed_frame(wants_another);
    }

    /// Produces a new frame and assigns it to `rendered_frame`. To actually show
    /// the contents of the new [`Scene`], use [`Self::present`].
    pub fn draw(&mut self, cx: &mut App) -> ArenaClearNeeded {
        self.invalidate_entities();
        cx.entities.clear_accessed();
        debug_assert!(self.rendered_entity_stack.is_empty());
        self.invalidator.set_dirty(false);
        self.requested_autoscroll = None;
        if self.focus_visible && self.focus_idle.is_none() {
            self.hide_idle_focus(cx);
        }
        if self.listeners_out {
            // Drawn from a listener: the rendered frame's listeners
            // aren't there to reuse, so no view is drawn from its cache.
            self.refreshing = true;
        }
        if self.rendered_frame.moved || !self.rendered_frame.moving.is_empty() {
            // A cached view would copy what moves by itself from where it
            // was, and leave it there.
            self.refreshing = true;
        }

        // Restore the previously-used input handler.
        if let Some(input_handler) = self.platform_window.take_input_handler() {
            self.rendered_frame.input_handlers.push(Some(input_handler));
        }
        let drawing = slide::begin_drawing();
        self.draw_roots(cx);
        crate::mark_startup("laid out");
        slide::end_drawing();
        self.platform_window.hold_keyboard(std::mem::take(&mut self.keyboard_held));
        self.drawn_as = drawing;
        // The image loader cancels what this frame didn't ask for and
        // evicts over its budget.
        crate::images::loader::ImageLoader::end_frame(self, cx);
        self.dirty_views.clear();
        self.next_frame.window_active = self.active.get();

        // Register requested input handler with the platform window.
        if let Some(input_handler) = self.next_frame.input_handlers.pop() {
            self.platform_window
                .set_input_handler(input_handler.unwrap());
        }

        self.layout_engine.as_mut().unwrap().clear();
        self.text_system().finish_frame();
        self.next_frame.finish(&mut self.rendered_frame);

        self.invalidator.set_phase(DrawPhase::Focus);
        let previous_focus_path = self.rendered_frame.focus_path();
        let previous_window_active = self.rendered_frame.window_active;
        mem::swap(&mut self.rendered_frame, &mut self.next_frame);
        self.frame_generation = self.frame_generation.wrapping_add(1);
        self.next_frame.clear();
        self.send_blur_shapes();
        self.forget_gone_sections();
        let current_focus_path = self.rendered_frame.focus_path();
        let current_window_active = self.rendered_frame.window_active;
        if !current_focus_path.is_empty() {
            self.drawn_focus_path = current_focus_path.clone();
        }

        // Before the app hears that it was lost.
        let settled = self.settle_focus(cx);

        if previous_focus_path != current_focus_path
            || previous_window_active != current_window_active
        {
            if !previous_focus_path.is_empty() && current_focus_path.is_empty() && !settled {
                self.focus_lost_listeners
                    .clone()
                    .retain(&(), |listener| listener(self, cx));
            }

            let event = WindowFocusEvent {
                previous_focus_path: if previous_window_active {
                    previous_focus_path
                } else {
                    Default::default()
                },
                current_focus_path: if current_window_active {
                    current_focus_path
                } else {
                    Default::default()
                },
            };
            self.focus_listeners
                .clone()
                .retain(&(), |listener| listener(&event, self, cx));
        }

        debug_assert!(self.rendered_entity_stack.is_empty());
        self.record_entities_accessed(cx);
        self.reset_cursor_style(cx);
        self.refreshing = false;
        self.finish_recordings(cx);
        self.invalidator.set_phase(DrawPhase::None);
        if settled {
            self.refresh();
        }
        self.needs_present.set(true);

        ArenaClearNeeded
    }

    fn record_entities_accessed(&mut self, cx: &mut App) {
        let mut entities_ref = cx.entities.accessed_entities.borrow_mut();
        let mut entities = mem::take(entities_ref.deref_mut());
        drop(entities_ref);
        let handle = self.handle;
        cx.record_entities_accessed(
            handle,
            // Try moving window invalidator into the Window
            self.invalidator.clone(),
            &entities,
        );
        let mut entities_ref = cx.entities.accessed_entities.borrow_mut();
        mem::swap(&mut entities, entities_ref.deref_mut());
    }

    fn invalidate_entities(&mut self) {
        let mut views = self.invalidator.take_views();
        for entity in views.drain() {
            self.mark_view_dirty(entity);
        }
        self.invalidator.replace_views(views);
    }

    fn present(&self, cx: &App) {
        self.platform_window.draw(&self.rendered_frame.scene);
        if self.platform_window.graphics_failed() {
            // Run the normal quit observers, including pending writes.
            cx.quit();
            return;
        }
        self.needs_present.set(false);
        crate::mark_startup(crate::util::FIRST_FRAME);
    }

    fn draw_roots(&mut self, cx: &mut App) {
        let opened = self.opening.as_ref().map(|opening| opening.sample());
        let mask = opened.map(|(at, _)| {
            let opening = self.opening.as_ref().expect("it was just asked");
            opening.mask(at, self.viewport_size)
        });
        if let Some((_, moving)) = opened {
            // What's kept from the last frame was cut off elsewhere.
            self.refreshing = true;
            self.on_next_frame(|window, _| window.refresh());
            if !moving {
                self.opening = None;
            }
        }
        self.invalidator.set_phase(DrawPhase::Prepaint);
        self.tooltip_bounds.take();

        self.a11y.sync_active_flag();
        if self.a11y.is_active() && !self.a11y.begin_frame() {
            // The last frame had no tree for a cached view to copy its
            // nodes from: draw every view.
            self.refreshing = true;
        }

        self.settle_page();
        let root_size = self.page_size();

        // Layout all root elements.
        let mut root_element = self.root.as_ref().unwrap().clone().into_any();
        root_element.prepaint_as_root(Point::default(), root_size.into(), self, cx);

        let mut sorted_deferred_draws =
            (0..self.next_frame.deferred_draws.len()).collect::<SmallVec<[_; 8]>>();
        sorted_deferred_draws.sort_by_key(|ix| self.next_frame.deferred_draws[*ix].priority);
        self.prepaint_deferred_draws(&sorted_deferred_draws, cx);

        let mut active_drag_element = None;
        let mut tooltip_element = None;
        if let Some(active_drag) = cx.active_drag.take() {
            let mut element = active_drag.view.clone().into_any();
            let offset = self.mouse_position() - active_drag.cursor_offset;
            element.prepaint_as_root(offset, AvailableSpace::min_size(), self, cx);
            active_drag_element = Some(element);
            cx.active_drag = Some(active_drag);
        } else {
            tooltip_element = self.prepaint_tooltip(cx);
        }

        let mut cover = opened.zip(self.opening.as_ref()).map(|((at, _), opening)| {
            (opening.cover)(at)
        });
        if let Some(cover) = cover.as_mut() {
            cover.prepaint_as_root(Point::default(), root_size.into(), self, cx);
        }

        self.mouse_hit_test = match self.pointer_outside {
            true => HitTest::default(),
            false => self.next_frame.hit_test_at_rest(self.mouse_position),
        };

        // Now actually paint the elements.
        self.invalidator.set_phase(DrawPhase::Paint);
        self.with_content_mask(mask, |window| {
            root_element.paint(window, cx);
            window.paint_deferred_draws(&sorted_deferred_draws, cx);
            if let Some(cover) = cover.as_mut() {
                cover.paint(window, cx);
            }
        });

        if let Some(mut drag_element) = active_drag_element {
            drag_element.paint(self, cx);
        } else if let Some(mut tooltip_element) = tooltip_element {
            tooltip_element.paint(self, cx);
        }

        // a11y may have been activated/deactivated halfway through the frame
        let a11y_active_start_of_frame = self.a11y.is_active();
        self.a11y.sync_active_flag();
        let a11y_active_end_of_frame = self.a11y.is_active();

        let should_send_a11y_update = a11y_active_start_of_frame && a11y_active_end_of_frame;

        if a11y_active_start_of_frame {
            // clear the builder state regardless
            if let Some(update) = self.a11y.end_frame(should_send_a11y_update) {
                log::debug!("Sending a11y tree update: {} nodes", update.len());
                self.platform_window.a11y_tree_update(update);
            }
        } else {
            self.a11y.skip_frame();
        }
    }

    fn prepaint_tooltip(&mut self, cx: &mut App) -> Option<AnyElement> {
        // Use indexing instead of iteration to avoid borrowing self for the duration of the loop.
        for tooltip_request_index in (0..self.next_frame.tooltip_requests.len()).rev() {
            let Some(Some(tooltip_request)) = self
                .next_frame
                .tooltip_requests
                .get(tooltip_request_index)
                .cloned()
            else {
                log::error!("Unexpectedly absent TooltipRequest");
                continue;
            };
            let mut element = tooltip_request.tooltip.view.clone().into_any();
            let mouse_position = tooltip_request.tooltip.mouse_position;
            let tooltip_size = element.layout_as_root(AvailableSpace::min_size(), self, cx);

            let mut tooltip_bounds =
                Bounds::new(mouse_position + point(px(1.), px(1.)), tooltip_size);
            let window_bounds = Bounds {
                origin: Point::default(),
                size: self.viewport_size(),
            };

            if tooltip_bounds.right() > window_bounds.right() {
                let new_x = mouse_position.x - tooltip_bounds.size.width - px(1.);
                if new_x >= Pixels::ZERO {
                    tooltip_bounds.origin.x = new_x;
                } else {
                    tooltip_bounds.origin.x = cmp::max(
                        Pixels::ZERO,
                        tooltip_bounds.origin.x - tooltip_bounds.right() - window_bounds.right(),
                    );
                }
            }

            if tooltip_bounds.bottom() > window_bounds.bottom() {
                let new_y = mouse_position.y - tooltip_bounds.size.height - px(1.);
                if new_y >= Pixels::ZERO {
                    tooltip_bounds.origin.y = new_y;
                } else {
                    tooltip_bounds.origin.y = cmp::max(
                        Pixels::ZERO,
                        tooltip_bounds.origin.y - tooltip_bounds.bottom() - window_bounds.bottom(),
                    );
                }
            }

            // It's possible for an element to have an active tooltip while not being painted (e.g.
            // via the `visible_on_hover` method). Since mouse listeners are not active in this
            // case, instead update the tooltip's visibility here.
            let is_visible =
                (tooltip_request.tooltip.check_visible_and_update)(tooltip_bounds, self, cx);
            if !is_visible {
                continue;
            }

            self.with_absolute_element_offset(tooltip_bounds.origin, |window| {
                element.prepaint(window, cx)
            });

            self.tooltip_bounds = Some(TooltipBounds {
                id: tooltip_request.id,
                bounds: tooltip_bounds,
            });
            return Some(element);
        }
        None
    }

    fn prepaint_deferred_draws(&mut self, deferred_draw_indices: &[usize], cx: &mut App) {
        assert_eq!(self.element_id_stack.len(), 0);

        let mut deferred_draws = mem::take(&mut self.next_frame.deferred_draws);
        self.laying_deferred = true;
        for deferred_draw_ix in deferred_draw_indices {
            let deferred_draw = &mut deferred_draws[*deferred_draw_ix];
            self.element_id_stack
                .reset_to(deferred_draw.element_id.as_ref());
            self.text_style_stack
                .clone_from(&deferred_draw.text_style_stack);
            self.text_styles.get_mut().clear();
            self.next_frame
                .dispatch_tree
                .set_active_node(deferred_draw.parent_node);

            let prepaint_start = self.prepaint_index();
            if let Some(element) = deferred_draw.element.as_mut() {
                self.with_rendered_view(deferred_draw.current_view, |window| {
                    window.with_absolute_element_offset(deferred_draw.absolute_offset, |window| {
                        element.prepaint(window, cx)
                    });
                })
            } else {
                self.reuse_prepaint(deferred_draw.prepaint_range.clone());
            }
            let prepaint_end = self.prepaint_index();
            deferred_draw.prepaint_range = prepaint_start..prepaint_end;
        }
        self.laying_deferred = false;
        assert_eq!(
            self.next_frame.deferred_draws.len(),
            0,
            "cannot call defer_draw during deferred drawing"
        );
        self.next_frame.deferred_draws = deferred_draws;
        self.element_id_stack.clear();
        self.text_style_stack.clear();
        self.text_styles.get_mut().clear();
    }

    fn paint_deferred_draws(&mut self, deferred_draw_indices: &[usize], cx: &mut App) {
        assert_eq!(self.element_id_stack.len(), 0);

        let mut deferred_draws = mem::take(&mut self.next_frame.deferred_draws);
        for deferred_draw_ix in deferred_draw_indices {
            let deferred_draw = &mut deferred_draws[*deferred_draw_ix];
            self.element_id_stack
                .reset_to(deferred_draw.element_id.as_ref());
            // As it's laid out: text is placed by its line's height as it's
            // painted too, and sat lower drawn here than in its place.
            self.text_style_stack
                .clone_from(&deferred_draw.text_style_stack);
            self.text_styles.get_mut().clear();
            self.next_frame
                .dispatch_tree
                .set_active_node(deferred_draw.parent_node);

            let paint_start = self.paint_index();
            if let Some(element) = deferred_draw.element.as_mut() {
                self.with_rendered_view(deferred_draw.current_view, |window| {
                    element.paint(window, cx);
                })
            } else {
                self.reuse_paint(deferred_draw.paint_range.clone(), cx);
            }
            let paint_end = self.paint_index();
            deferred_draw.paint_range = paint_start..paint_end;
        }
        self.next_frame.deferred_draws = deferred_draws;
        self.element_id_stack.clear();
        self.text_style_stack.clear();
        self.text_styles.get_mut().clear();
    }

    pub(crate) fn prepaint_index(&self) -> PrepaintStateIndex {
        PrepaintStateIndex {
            hitboxes_index: self.next_frame.hitboxes.len(),
            tooltips_index: self.next_frame.tooltip_requests.len(),
            deferred_draws_index: self.next_frame.deferred_draws.len(),
            dispatch_tree_index: self.next_frame.dispatch_tree.len(),
            accessed_element_states_index: self.next_frame.accessed_element_states.len(),
            line_layout_index: self.text_system.layout_index(),
            a11y: self.a11y.prepaint_index(),
        }
    }

    pub(crate) fn reuse_prepaint(&mut self, range: Range<PrepaintStateIndex>) {
        self.next_frame.hitboxes.extend(
            self.rendered_frame.hitboxes[range.start.hitboxes_index..range.end.hitboxes_index]
                .iter()
                .cloned(),
        );
        self.next_frame.tooltip_requests.extend(
            self.rendered_frame.tooltip_requests
                [range.start.tooltips_index..range.end.tooltips_index]
                .iter_mut()
                .map(|request| request.take()),
        );
        self.next_frame.accessed_element_states.extend(
            self.rendered_frame.accessed_element_states[range.start.accessed_element_states_index
                ..range.end.accessed_element_states_index]
                .iter()
                .cloned(),
        );
        self.text_system
            .reuse_layouts(range.start.line_layout_index..range.end.line_layout_index);
        self.a11y
            .reuse_prepaint(range.start.a11y..range.end.a11y, self.focus);

        let reused_subtree = self.next_frame.dispatch_tree.reuse_subtree(
            range.start.dispatch_tree_index..range.end.dispatch_tree_index,
            &mut self.rendered_frame.dispatch_tree,
            self.focus,
        );

        if reused_subtree.contains_focus() {
            self.next_frame.focus = self.focus;
        }

        self.next_frame.deferred_draws.extend(
            self.rendered_frame.deferred_draws
                [range.start.deferred_draws_index..range.end.deferred_draws_index]
                .iter()
                .map(|deferred_draw| DeferredDraw {
                    current_view: deferred_draw.current_view,
                    parent_node: reused_subtree.refresh_node_id(deferred_draw.parent_node),
                    element_id: deferred_draw.element_id,
                    text_style_stack: deferred_draw.text_style_stack.clone(),
                    priority: deferred_draw.priority,
                    element: None,
                    absolute_offset: deferred_draw.absolute_offset,
                    prepaint_range: deferred_draw.prepaint_range.clone(),
                    paint_range: deferred_draw.paint_range.clone(),
                }),
        );
    }

    pub(crate) fn paint_index(&self) -> PaintIndex {
        PaintIndex {
            images_index: self.next_frame.images.len(),
            scene_index: self.next_frame.scene.len(),
            mouse_listeners_index: self.next_frame.mouse_listeners.len(),
            input_handlers_index: self.next_frame.input_handlers.len(),
            cursor_styles_index: self.next_frame.cursor_styles.len(),
            accessed_element_states_index: self.next_frame.accessed_element_states.len(),
            tab_handle_index: self.next_frame.tab_stops.paint_index(),
            line_layout_index: self.text_system.layout_index(),
            a11y_listeners_index: self.a11y.paint_index(),
        }
    }

    pub(crate) fn reuse_paint(&mut self, range: Range<PaintIndex>, cx: &mut App) {
        let images = &self.rendered_frame.images[range.start.images_index..range.end.images_index];
        crate::images::loader::ImageLoader::replay(images, cx);
        self.next_frame.images.extend_from_slice(images);
        self.next_frame.cursor_styles.extend(
            self.rendered_frame.cursor_styles
                [range.start.cursor_styles_index..range.end.cursor_styles_index]
                .iter()
                .cloned(),
        );
        self.next_frame.input_handlers.extend(
            self.rendered_frame.input_handlers
                [range.start.input_handlers_index..range.end.input_handlers_index]
                .iter_mut()
                .map(|handler| handler.take()),
        );
        self.next_frame.mouse_listeners.extend(
            self.rendered_frame.mouse_listeners
                [range.start.mouse_listeners_index..range.end.mouse_listeners_index]
                .iter_mut()
                .map(|listener| listener.take()),
        );
        self.next_frame.accessed_element_states.extend(
            self.rendered_frame.accessed_element_states[range.start.accessed_element_states_index
                ..range.end.accessed_element_states_index]
                .iter()
                .cloned(),
        );
        self.next_frame.tab_stops.replay(
            &self.rendered_frame.tab_stops.insertion_history
                [range.start.tab_handle_index..range.end.tab_handle_index],
        );
        self.a11y
            .reuse_paint(range.start.a11y_listeners_index..range.end.a11y_listeners_index);

        self.text_system
            .reuse_layouts(range.start.line_layout_index..range.end.line_layout_index);
        self.next_frame.scene.replay(
            range.start.scene_index..range.end.scene_index,
            &self.rendered_frame.scene,
        );
    }

    /// Push a text style onto the stack, and call a function with that style active.
    /// Use [`Window::text_style`] to get the current, combined text style. This method
    /// should only be called as part of element drawing.
    pub fn with_text_style<F, R>(&mut self, style: Option<TextStyleRefinement>, f: F) -> R
    where
        F: FnOnce(&mut Self) -> R,
    {
        self.invalidator.debug_assert_paint_or_prepaint();
        if let Some(style) = style {
            self.text_style_stack.push(style);
            let result = f(self);
            self.text_style_stack.pop();
            self.text_styles
                .get_mut()
                .truncate(self.text_style_stack.len());
            result
        } else {
            f(self)
        }
    }

    /// Updates the cursor style at the platform level. This method should only be called
    /// during the prepaint phase of element drawing.
    pub fn set_cursor_style(&mut self, style: CursorStyle, hitbox: &Hitbox) {
        self.invalidator.debug_assert_paint();
        self.next_frame.cursor_styles.push(CursorStyleRequest {
            hitbox_id: Some(hitbox.id),
            style,
        });
    }

    /// Updates the cursor style for the entire window at the platform level. A cursor
    /// style using this method will have precedence over any cursor style set using
    /// `set_cursor_style`. This method should only be called during the prepaint
    /// phase of element drawing.
    pub fn set_window_cursor_style(&mut self, style: CursorStyle) {
        self.invalidator.debug_assert_paint();
        self.next_frame.cursor_styles.push(CursorStyleRequest {
            hitbox_id: None,
            style,
        })
    }

    /// Sets a tooltip to be rendered for the upcoming frame. This method should only be called
    /// during the paint phase of element drawing.
    pub fn set_tooltip(&mut self, tooltip: AnyTooltip) -> TooltipId {
        self.invalidator.debug_assert_prepaint();
        let id = TooltipId(post_inc(&mut self.next_tooltip_id.0));
        self.next_frame
            .tooltip_requests
            .push(Some(TooltipRequest { id, tooltip }));
        id
    }

    /// Invoke the given function with the given content mask after intersecting it
    /// with the current mask. This method should only be called during element drawing.
    pub fn with_content_mask<R>(
        &mut self,
        mask: Option<ContentMask<Pixels>>,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        self.invalidator.debug_assert_paint_or_prepaint();
        if let Some(mask) = mask {
            let mask = mask.intersect(&self.content_mask());
            self.content_mask_stack.push(mask);
            let result = f(self);
            self.content_mask_stack.pop();
            result
        } else {
            f(self)
        }
    }

    /// `f`, clipped to `mask` alone.
    pub(crate) fn masked_by<R>(
        &mut self,
        mask: ContentMask<Pixels>,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        self.content_mask_stack.push(mask);
        let result = f(self);
        self.content_mask_stack.pop();
        result
    }

    /// Updates the global element offset relative to the current offset. This is used to implement
    /// scrolling. This method should only be called during the prepaint phase of element drawing.
    pub fn with_element_offset<R>(
        &mut self,
        offset: Point<Pixels>,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        self.invalidator.debug_assert_prepaint();

        if offset.is_zero() {
            return f(self);
        };

        let abs_offset = self.element_offset() + offset;
        self.with_absolute_element_offset(abs_offset, f)
    }

    /// Updates the global element offset based on the given offset. This is used to implement
    /// drag handles and other manual painting of elements. This method should only be called during
    /// the prepaint phase of element drawing.
    pub fn with_absolute_element_offset<R>(
        &mut self,
        offset: Point<Pixels>,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        self.invalidator.debug_assert_prepaint();
        self.element_offset_stack.push(offset);
        let result = f(self);
        self.element_offset_stack.pop();
        result
    }

    /// Draws what `f` paints at `opacity`, multiplied into any opacity
    /// already applied. Each primitive is faded on its own, with no layer
    /// composited as a whole, so overlapping children show through each
    /// other while translucent.
    ///
    /// This method should only be called as part of the prepaint or paint
    /// phase of element drawing.
    pub fn with_element_opacity<R>(
        &mut self,
        opacity: Option<f32>,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        self.invalidator.debug_assert_paint_or_prepaint();

        let Some(opacity) = opacity else {
            return f(self);
        };

        let previous_opacity = self.element_opacity;
        self.element_opacity = previous_opacity * opacity;
        let result = f(self);
        self.element_opacity = previous_opacity;
        result
    }

    /// Draws what `f` paints scaled by `factor` about `centre`, within any
    /// scaling already applied: for something growing into place as it
    /// opens (a dialog). Only how it's drawn: its layout and where it takes
    /// the pointer stay as they are at full size. At 1 it's drawn as is.
    ///
    /// This method should only be called as part of the paint phase of
    /// element drawing.
    pub fn with_element_zoom<R>(
        &mut self,
        centre: Point<Pixels>,
        factor: f32,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        if factor == 1. {
            return f(self);
        }
        let zoom = crate::render::scene::Zoom::about(centre.scale(self.scale_factor()), factor);
        self.zoomed(zoom, f)
    }

    fn zoomed<R>(
        &mut self,
        zoom: crate::render::scene::Zoom,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let previous = self.element_zoom;
        self.element_zoom = Some(match previous {
            Some(outer) => zoom.then(outer),
            None => zoom,
        });
        let result = f(self);
        self.element_zoom = previous;
        result
    }

    /// Puts what's painted into the next frame, scaled as it's drawn now.
    fn insert_zoomed(&mut self, primitive: impl Into<crate::render::scene::Primitive>) {
        let mut primitive = primitive.into();
        if let Some(zoom) = self.element_zoom {
            primitive.zoom(zoom);
        }
        self.next_frame.scene.insert_primitive(primitive);
    }

    /// Draws what `f` draws without letting it be used: its hitboxes
    /// aren't hit-tested (so they're never hovered and block nothing), and
    /// its focusable elements are no tab stops. For something still shown
    /// while it leaves, such as a dialog fading out after it closed, whose
    /// controls would otherwise act on what's gone.
    ///
    /// This method should only be called as part of the prepaint or paint
    /// phase of element drawing.
    pub fn with_inert<R>(&mut self, inert: bool, f: impl FnOnce(&mut Self) -> R) -> R {
        self.invalidator.debug_assert_paint_or_prepaint();
        if !inert {
            return f(self);
        }
        self.inert_depth += 1;
        let result = f(self);
        self.inert_depth -= 1;
        result
    }

    /// Whether what's drawn now is inert ([`Window::with_inert`]).
    pub fn is_inert(&self) -> bool {
        self.inert_depth > 0
    }

    /// Perform prepaint on child elements in a "retryable" manner, so that any side effects
    /// of prepaints can be discarded before prepainting again. This is used to support autoscroll
    /// where we need to prepaint children to detect the autoscroll bounds, then adjust the
    /// element offset and prepaint again. See [`crate::List`] for an example. This method should only be
    /// called during the prepaint phase of element drawing.
    pub fn transact<T, U>(&mut self, f: impl FnOnce(&mut Self) -> Result<T, U>) -> Result<T, U> {
        self.invalidator.debug_assert_prepaint();
        let index = self.prepaint_index();
        let result = f(self);
        if result.is_err() {
            self.next_frame.hitboxes.truncate(index.hitboxes_index);
            self.next_frame
                .tooltip_requests
                .truncate(index.tooltips_index);
            self.next_frame
                .deferred_draws
                .truncate(index.deferred_draws_index);
            self.next_frame
                .dispatch_tree
                .truncate(index.dispatch_tree_index);
            self.next_frame
                .accessed_element_states
                .truncate(index.accessed_element_states_index);
            self.text_system.truncate_layouts(index.line_layout_index);
            self.a11y.truncate(&index.a11y);
        }
        result
    }

    /// This method can be called from a containing element such as [`crate::List`] to support the autoscroll behavior
    /// described in [`Self::request_autoscroll`].
    pub fn take_autoscroll(&mut self) -> Option<Bounds<Pixels>> {
        self.invalidator.debug_assert_prepaint();
        self.requested_autoscroll.take()
    }

    /// Asynchronously load an asset, if the asset hasn't finished loading this will return None.
    /// Your view will be re-drawn once the asset has finished loading.
    ///
    /// Note that the multiple calls to this method will only result in one `Asset::load` call at a
    /// time.
    pub fn use_asset<A: Asset>(&mut self, source: &A::Source, cx: &mut App) -> Option<A::Output> {
        let (task, is_first) = cx.fetch_asset::<A>(source);
        task.clone().now_or_never().or_else(|| {
            if is_first {
                let entity_id = self.current_view();
                self.spawn(cx, {
                    let task = task.clone();
                    async move |cx| {
                        task.await;

                        cx.on_next_frame(move |_, cx| {
                            cx.notify(entity_id);
                        });
                    }
                })
                .detach();
            }

            None
        })
    }

    /// Asynchronously load an asset, if the asset hasn't finished loading or doesn't exist this will return None.
    /// Your view will not be re-drawn once the asset has finished loading.
    ///
    /// Note that the multiple calls to this method will only result in one `Asset::load` call at a
    /// time.
    pub fn get_asset<A: Asset>(&mut self, source: &A::Source, cx: &mut App) -> Option<A::Output> {
        let (task, _) = cx.fetch_asset::<A>(source);
        task.now_or_never()
    }
    /// Obtain the current element offset. This method should only be called during the
    /// prepaint phase of element drawing.
    pub fn element_offset(&self) -> Point<Pixels> {
        self.invalidator.debug_assert_prepaint();
        self.element_offset_stack
            .last()
            .copied()
            .unwrap_or_default()
    }

    /// Obtain the current element opacity. This method should only be called during the
    /// prepaint phase of element drawing.
    #[inline]
    /// Paints what `f` does with its glyphs fading out across `zone`, whole at
    /// its left and gone at its right.
    pub(crate) fn with_text_fade<R>(
        &mut self,
        zone: Option<Bounds<Pixels>>,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let fade = zone.map(|zone| TextFade {
            bounds: zone,
            edges: crate::Edges {
                right: zone.size.width,
                ..Default::default()
            },
        });
        let outer = std::mem::replace(&mut self.text_fade, fade);
        let result = f(self);
        self.text_fade = outer;
        result
    }

    /// Paints what `f` does with its glyphs fading out towards the edges of
    /// `bounds`, each over as far in as `edges` says: gone at the edge, and
    /// nowhere at one of 0.
    pub fn with_faded_edges<R>(
        &mut self,
        bounds: Bounds<Pixels>,
        edges: crate::Edges<Pixels>,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let sides = [edges.top, edges.right, edges.bottom, edges.left];
        let fades = sides.iter().any(|side| *side > px(0.));
        let fade = fades.then_some(TextFade { bounds, edges });
        let outer = std::mem::replace(&mut self.text_fade, fade);
        let result = f(self);
        self.text_fade = outer;
        result
    }

    /// The parts of a glyph at `bounds` to paint, and how opaque each is: all
    /// of it as it is, but where text fades out ([`Self::with_text_fade`]) a
    /// strip for each pixel across. So it fades evenly over whatever is
    /// behind, and only the last few letters are painted more than once.
    fn glyph_parts(
        &self,
        bounds: Bounds<ScaledPixels>,
    ) -> SmallVec<[(ContentMask<ScaledPixels>, f32); 1]> {
        let scale_factor = self.scale_factor();
        let mask = self.content_mask();
        let fade = self.text_fade.filter(|fade| {
            // By its middle: a letter's tail may reach the next row.
            bounds.center().y > fade.bounds.scale(scale_factor).top() || fade.edges.top > px(0.)
        });
        let Some(TextFade { bounds: zone, edges }) = fade else {
            return smallvec::smallvec![(mask.scale(scale_factor), 1.)];
        };
        let zone = zone.scale(scale_factor);
        let strip = scale_factor.round().max(1.);
        let [top, right, bottom, left] = [edges.top, edges.right, edges.bottom, edges.left]
            .map(|side| f32::from(side) * scale_factor);
        let across = faded_strips(
            (bounds.left().0, bounds.right().0),
            (zone.left().0, zone.right().0),
            (left, right),
            strip,
        );
        let down = faded_strips(
            (bounds.top().0, bounds.bottom().0),
            (zone.top().0, zone.bottom().0),
            (top, bottom),
            strip,
        );
        if let ([(_, _, 1.)], [(_, _, 1.)]) = (&*across, &*down) {
            return smallvec::smallvec![(mask.scale(scale_factor), 1.)];
        }
        let mut parts = SmallVec::new();
        for (top, bottom, down) in down {
            for (left, right, across) in &across {
                let bounds = Bounds::from_corners(
                    point(px(left / scale_factor), px(top / scale_factor)),
                    point(px(right / scale_factor), px(bottom / scale_factor)),
                );
                let part = ContentMask {
                    bounds,
                    corner_radii: Corners::default(),
                    corner_bounds: bounds,
                };
                parts.push((part.intersect(&mask).scale(scale_factor), across * down));
            }
        }
        parts
    }

    pub(crate) fn element_opacity(&self) -> f32 {
        self.invalidator.debug_assert_paint_or_prepaint();
        self.element_opacity
    }

    /// Let a page under floating controls paint through the home-indicator
    /// inset. Layout, hit targets and the keyboard boundary stay where they are.
    pub fn under_home_indicator<R>(&mut self, draw: impl FnOnce(&mut Self) -> R) -> R {
        let before = self.paint_below;
        let kept = self.kept_below();
        if kept > px(0.) && kept == self.kept_at_rest {
            self.paint_below = kept;
        }
        let result = draw(self);
        self.paint_below = before;
        result
    }

    /// The paint extent of a rectangular page, including any home-indicator
    /// inset it draws through. Its layout and hit targets keep their size.
    pub fn page_paint_bounds(&self, mut bounds: Bounds<Pixels>) -> Bounds<Pixels> {
        if self.paint_below > px(0.) && (bounds.bottom() - self.viewport_size.height).abs() < px(0.5) {
            bounds.size.height = self.viewport_size.height + self.paint_below - bounds.top();
        }
        bounds
    }

    /// Obtain the current content mask. This method should only be called during element drawing.
    pub fn content_mask(&self) -> ContentMask<Pixels> {
        self.invalidator.debug_assert_paint_or_prepaint();
        let mut mask = self.content_mask_stack
            .last()
            .cloned()
            .unwrap_or_else(|| ContentMask {
                bounds: Bounds {
                    origin: Point::default(),
                    size: self.viewport_size,
                },
                corner_radii: Corners::default(),
                corner_bounds: Bounds {
                    origin: Point::default(),
                    size: self.viewport_size,
                },
            });
        // Expand before scene culling, so even a glyph wholly below the
        // safe edge is available. Keep inset and rounded clips intact.
        if self.paint_below > px(0.) && mask.corner_radii.bottom_left == px(0.)
            && mask.corner_radii.bottom_right == px(0.)
        {
            let expanded = self.page_paint_bounds(mask.bounds);
            if expanded != mask.bounds {
                mask.bounds = expanded;
                mask.corner_bounds.size.height = mask.corner_bounds.size.height
                    .max(expanded.bottom() - mask.corner_bounds.top());
            }
        }
        mask
    }

    /// Use a piece of state that exists as long this element is being rendered in consecutive frames.
    pub fn use_keyed_state<S: 'static>(
        &mut self,
        key: impl Into<ElementId>,
        cx: &mut App,
        init: impl FnOnce(&mut Self, &mut Context<S>) -> S,
    ) -> Entity<S> {
        let current_view = self.current_view();
        self.with_global_id(key.into(), |global_id, window| {
            window.with_element_state(global_id, |state: Option<Entity<S>>, window| {
                if let Some(state) = state {
                    (state.clone(), state)
                } else {
                    let new_state = cx.new(|cx| init(window, cx));
                    cx.observe(&new_state, move |_, cx| {
                        cx.notify(current_view);
                    })
                    .detach();
                    (new_state.clone(), new_state)
                }
            })
        })
    }

    /// As [`Window::use_keyed_state`], for what there's one of in the window: it's the
    /// same one wherever it's drawn, so something that goes from one place to another in
    /// the page keeps it.
    pub fn use_window_state<S: 'static>(
        &mut self,
        key: impl Into<ElementId>,
        cx: &mut App,
        init: impl FnOnce(&mut Self, &mut Context<S>) -> S,
    ) -> Entity<S> {
        self.out_of_place(|window| window.use_keyed_state(key, cx, init))
    }

    /// `f`, the ids in it their own, not those of what it's in.
    pub(crate) fn out_of_place<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        let stack = mem::take(&mut self.element_id_stack);
        let result = f(self);
        self.element_id_stack = stack;
        result
    }

    /// Immediately push an element ID onto the stack. Useful for simplifying IDs in lists
    pub fn with_id<R>(&mut self, id: impl Into<ElementId>, f: impl FnOnce(&mut Self) -> R) -> R {
        self.with_global_id(id.into(), |_, window| f(window))
    }

    /// Updates or initializes state for an element with the given id that lives across multiple
    /// frames. If an element with this ID existed in the rendered frame, its state will be passed
    /// to the given closure. The state returned by the closure will be stored so it can be referenced
    /// when drawing the next frame. This method should only be called as part of element drawing.
    pub fn with_element_state<S, R>(
        &mut self,
        global_id: &GlobalElementId,
        f: impl FnOnce(Option<S>, &mut Self) -> (R, S),
    ) -> R
    where
        S: 'static,
    {
        self.invalidator.debug_assert_paint_or_prepaint();

        let key = (*global_id, TypeId::of::<S>());
        self.next_frame.accessed_element_states.push(key);

        if let Some(any) = self
            .next_frame
            .element_states
            .remove(&key)
            .or_else(|| self.rendered_frame.element_states.remove(&key))
        {
            let ElementStateBox {
                inner,
                #[cfg(debug_assertions)]
                type_name,
            } = any;
            // Using the extra inner option to avoid needing to reallocate a new box.
            let mut state_box = inner
                .downcast::<Option<S>>()
                .map_err(|_| {
                    #[cfg(debug_assertions)]
                    {
                        anyhow::anyhow!(
                            "invalid element state type for id, requested {:?}, actual: {:?}",
                            std::any::type_name::<S>(),
                            type_name
                        )
                    }

                    #[cfg(not(debug_assertions))]
                    {
                        anyhow::anyhow!(
                            "invalid element state type for id, requested {:?}",
                            std::any::type_name::<S>(),
                        )
                    }
                })
                .unwrap();

            let state = state_box.take().expect(
                "reentrant call to with_element_state for the same state type and element id",
            );
            let (result, state) = f(Some(state), self);
            state_box.replace(state);
            self.next_frame.element_states.insert(
                key,
                ElementStateBox {
                    inner: state_box,
                    #[cfg(debug_assertions)]
                    type_name,
                },
            );
            result
        } else {
            let (result, state) = f(None, self);
            self.next_frame.element_states.insert(
                key,
                ElementStateBox {
                    inner: Box::new(Some(state)),
                    #[cfg(debug_assertions)]
                    type_name: std::any::type_name::<S>(),
                },
            );
            result
        }
    }

    /// A variant of `with_element_state` that allows the element's id to be optional. This is a convenience
    /// method for elements where the element id may or may not be assigned. Prefer using `with_element_state`
    /// when the element is guaranteed to have an id.
    ///
    /// The first option means 'no ID provided'
    /// The second option means 'not yet initialized'
    pub fn with_optional_element_state<S, R>(
        &mut self,
        global_id: Option<&GlobalElementId>,
        f: impl FnOnce(Option<Option<S>>, &mut Self) -> (R, Option<S>),
    ) -> R
    where
        S: 'static,
    {
        self.invalidator.debug_assert_paint_or_prepaint();

        if let Some(global_id) = global_id {
            self.with_element_state(global_id, |state, cx| {
                let (result, state) = f(Some(state), cx);
                let state =
                    state.expect("you must return some state when you pass some element id");
                (result, state)
            })
        } else {
            let (result, state) = f(None, self);
            debug_assert!(
                state.is_none(),
                "you must not return an element state when passing None for the global id"
            );
            result
        }
    }

    /// Executes the given closure within the context of a tab group.
    #[inline]
    pub fn with_tab_group<R>(&mut self, index: Option<isize>, f: impl FnOnce(&mut Self) -> R) -> R {
        if let Some(index) = index {
            self.next_frame.tab_stops.begin_group(index);
            let result = f(self);
            self.next_frame.tab_stops.end_group();
            result
        } else {
            f(self)
        }
    }

    /// Defers the drawing of the given element, scheduling it to be painted on top of the currently-drawn tree
    /// at a later time. The `priority` parameter determines the drawing order relative to other deferred elements,
    /// with higher values being drawn on top.
    ///
    /// This method should only be called as part of the prepaint phase of element drawing.
    pub fn defer_draw(
        &mut self,
        element: AnyElement,
        absolute_offset: Point<Pixels>,
        priority: usize,
    ) {
        self.invalidator.debug_assert_prepaint();
        let parent_node = self.next_frame.dispatch_tree.active_node_id().unwrap();
        self.next_frame.deferred_draws.push(DeferredDraw {
            current_view: self.current_view(),
            parent_node,
            element_id: self.element_id_stack.top().copied(),
            text_style_stack: self.text_style_stack.clone(),
            priority,
            element: Some(element),
            absolute_offset,
            prepaint_range: PrepaintStateIndex::default()..PrepaintStateIndex::default(),
            paint_range: PaintIndex::default()..PaintIndex::default(),
        });
    }

    /// Creates a new painting layer for the specified bounds. A "layer" is a batch
    /// of geometry that are non-overlapping and have the same draw order. This is typically used
    /// for performance reasons.
    ///
    /// This method should only be called as part of the paint phase of element drawing.
    pub fn paint_layer<R>(&mut self, bounds: Bounds<Pixels>, f: impl FnOnce(&mut Self) -> R) -> R {
        self.invalidator.debug_assert_paint();

        let scale_factor = self.scale_factor();
        let content_mask = self.content_mask();
        let clipped_bounds = bounds.intersect(&content_mask.bounds);
        if !clipped_bounds.is_empty() {
            self.next_frame
                .scene
                .push_layer(clipped_bounds.scale(scale_factor));
        }

        let result = f(self);

        if !clipped_bounds.is_empty() {
            self.next_frame.scene.pop_layer();
        }

        result
    }

    /// Paint one or more drop shadows into the scene for the next frame at the current z-index.
    ///
    /// This method should only be called as part of the paint phase of element drawing.
    pub fn paint_shadows(
        &mut self,
        bounds: Bounds<Pixels>,
        corner_radii: Corners<Pixels>,
        shadows: &[BoxShadow],
    ) {
        self.invalidator.debug_assert_paint();

        let scale_factor = self.scale_factor();
        let content_mask = self.content_mask();
        let opacity = self.element_opacity();
        // On the same whole pixels as the box it's under (`paint_quad`), so
        // no seam opens between the box's edge and where its shadow starts.
        let unzoomed = self.element_zoom.is_none();
        for shadow in shadows {
            let mut shadow = shadow.scaled(bounds, corner_radii, scale_factor, unzoomed, opacity);
            shadow.content_mask = content_mask.scale(scale_factor);
            self.insert_zoomed(shadow);
        }
    }

    /// Paint a blurred copy of everything already painted beneath `bounds`
    /// ("frosted glass", CSS `backdrop-filter: blur()`), clipped to
    /// `corner_radii` and the current content mask. `blur_radius` is the
    /// Gaussian's standard deviation, as in CSS `blur(<radius>)`.
    ///
    /// Paint the element's own (translucent) background after this to tint
    /// the glass, and say how opaque it is with `tint`, 0 for none: the
    /// blur's gradients are kept free of bands under it. Renderers without
    /// backdrop support leave the backdrop unblurred.
    ///
    /// This method should only be called as part of the paint phase of element drawing.
    pub fn paint_backdrop_blur(
        &mut self,
        bounds: Bounds<Pixels>,
        corner_radii: Corners<Pixels>,
        blur_radius: Pixels,
        tint: f32,
    ) {
        self.paint_filtered_backdrop(bounds, corner_radii, blur_radius, tint, 1.);
    }

    pub(crate) fn paint_filtered_backdrop(
        &mut self,
        bounds: Bounds<Pixels>,
        corner_radii: Corners<Pixels>,
        blur_radius: Pixels,
        tint: f32,
        saturation: f32,
    ) {
        self.invalidator.debug_assert_paint();

        if blur_radius <= px(0.) {
            return;
        }
        let scale_factor = self.scale_factor();
        let content_mask = self.content_mask();
        let opacity = self.element_opacity();
        self.insert_zoomed(Backdrop {
            order: 0,
            blur_radius: blur_radius.scale(scale_factor),
            bounds: bounds.scale(scale_factor),
            content_mask: content_mask.scale(scale_factor),
            corner_radii: corner_radii.scale(scale_factor),
            opacity,
            saturation,
            dither: Backdrop::dither_under(tint * opacity),
        });
    }

    /// Whether translucent controls can blur what's underneath them.
    pub fn allows_backdrop(&self) -> bool {
        self.platform_window.allows_backdrop()
    }

    /// Paint one or more quads into the scene for the next frame at the current stacking context.
    /// Quads are colored rectangular regions with an optional background, border, and corner radius.
    /// see [`fill`], [`outline`], and [`quad`] to construct this type.
    ///
    /// This method should only be called as part of the paint phase of element drawing.
    ///
    /// Note that the `quad.corner_radii` are allowed to exceed the bounds, creating sharp corners
    /// where the circular arcs meet. This will not display well when combined with dashed borders.
    /// Use `Corners::clamp_radii_for_quad_size` if the radii should fit within the bounds.
    pub fn paint_quad(&mut self, quad: PaintQuad) {
        self.invalidator.debug_assert_paint();

        let scale_factor = self.scale_factor();
        let content_mask = self.content_mask();
        let opacity = self.element_opacity();
        let mut quad = quad.scaled(scale_factor, self.element_zoom.is_none(), opacity);
        quad.content_mask = content_mask.scale(scale_factor);
        self.insert_zoomed(quad);
    }

    /// Paint the given `Path` into the scene for the next frame at the current z-index.
    ///
    /// This method should only be called as part of the paint phase of element drawing.
    pub fn paint_path(&mut self, mut path: Path<Pixels>, color: impl Into<Background>) {
        self.invalidator.debug_assert_paint();

        let scale_factor = self.scale_factor();
        let content_mask = self.content_mask();
        let opacity = self.element_opacity();
        path.content_mask = content_mask;
        let color: Background = color.into();
        path.color = color.opacity(opacity);
        self.insert_zoomed(path.scale(scale_factor));
    }

    /// Paint an underline into the scene for the next frame at the current z-index.
    ///
    /// This method should only be called as part of the paint phase of element drawing.
    pub fn paint_underline(
        &mut self,
        origin: Point<Pixels>,
        width: Pixels,
        style: &UnderlineStyle,
    ) {
        self.invalidator.debug_assert_paint();

        let scale_factor = self.scale_factor();
        let height = if style.wavy {
            style.thickness * 3.
        } else {
            style.thickness
        };
        let bounds = Bounds {
            origin,
            size: size(width, height),
        };
        let content_mask = self.content_mask();
        let element_opacity = self.element_opacity();

        self.insert_zoomed(Underline {
            order: 0,
            pad: 0,
            bounds: bounds.scale(scale_factor),
            content_mask: content_mask.scale(scale_factor),
            color: style.color.unwrap_or_default().opacity(element_opacity),
            thickness: style.thickness.scale(scale_factor),
            wavy: if style.wavy { 1 } else { 0 },
        });
    }

    /// Paint a strikethrough into the scene for the next frame at the current z-index.
    ///
    /// This method should only be called as part of the paint phase of element drawing.
    pub fn paint_strikethrough(
        &mut self,
        origin: Point<Pixels>,
        width: Pixels,
        style: &StrikethroughStyle,
    ) {
        self.invalidator.debug_assert_paint();

        let scale_factor = self.scale_factor();
        let height = style.thickness;
        let bounds = Bounds {
            origin,
            size: size(width, height),
        };
        let content_mask = self.content_mask();
        let opacity = self.element_opacity();

        self.insert_zoomed(Underline {
            order: 0,
            pad: 0,
            bounds: bounds.scale(scale_factor),
            content_mask: content_mask.scale(scale_factor),
            thickness: style.thickness.scale(scale_factor),
            color: style.color.unwrap_or_default().opacity(opacity),
            wavy: 0,
        });
    }

    /// Paints a glyph's shadow (see [`TextShadow`]): its shape blurred by the
    /// shadow's blur, in its color, at `origin` (the glyph's own origin) moved
    /// by its offset. The blurred shape is made once, on the CPU, and kept in
    /// the sprite atlas like the glyph itself.
    ///
    /// This method should only be called as part of the paint phase of element drawing.
    pub fn paint_glyph_shadow(
        &mut self,
        origin: Point<Pixels>,
        font_id: FontId,
        glyph_id: GlyphId,
        font_size: Pixels,
        shadow: &TextShadow,
    ) -> Result<()> {
        self.invalidator.debug_assert_paint();

        let element_opacity = self.element_opacity();
        let scale_factor = self.scale_factor();
        let mut glyph_origin = (origin + shadow.offset).scale(scale_factor);
        glyph_origin.x = ScaledPixels(nearest_pixel(glyph_origin.x.0));
        let params = RenderGlyphParams {
            font_id,
            glyph_id,
            font_size,
            scale_factor,
            is_emoji: false,
        };
        let raster_bounds = self.text_system().raster_bounds(&params)?;
        if raster_bounds.is_zero() {
            return Ok(());
        }
        let sigma = (shadow.blur.0 * scale_factor).max(0.);
        let tenths = (sigma * 10.).round() as u32;
        let pad = (sigma * 3.).ceil() as i32;
        let tile = self
            .sprite_atlas
            .get_or_insert_with(&AtlasKey::BlurredGlyph(params.clone(), tenths), &mut || {
                let (glyph_size, bytes) = self.text_system().rasterize_glyph(&params)?;
                let (width, height) = (glyph_size.width.0 as usize, glyph_size.height.0 as usize);
                if bytes.len() != width * height {
                    // Not a coverage mask (an emoji's colours): no shadow.
                    return Ok(None);
                }
                let (blurred, w, h) = blur_coverage(&bytes, width, height, sigma, pad as usize);
                Ok(Some((
                    size(DevicePixels(w as i32), DevicePixels(h as i32)),
                    Cow::Owned(blurred),
                )))
            })?;
        let Some(tile) = tile else {
            return Ok(());
        };
        let bounds = Bounds {
            origin: glyph_origin.map(|px| ScaledPixels((px.0 + PIXEL_SLACK).floor()))
                + raster_bounds.origin.map(Into::into)
                - point(ScaledPixels(pad as f32), ScaledPixels(pad as f32)),
            size: tile.bounds.size.map(Into::into),
        };
        let content_mask = self.content_mask().scale(scale_factor);
        self.insert_zoomed(MonochromeSprite {
            order: 0,
            pad: 0,
            bounds,
            content_mask,
            color: shadow.color.opacity(element_opacity),
            tile,
            transformation: TransformationMatrix::unit(),
        });
        Ok(())
    }

    /// Paints a monochrome (non-emoji) glyph into the scene for the next frame at the current z-index.
    ///
    /// The y component of the origin is the baseline of the glyph.
    /// You should generally prefer to use the [`ShapedLine::paint`](crate::ShapedLine::paint) or
    /// [`WrappedLine::paint`](crate::WrappedLine::paint) methods in the [`TextSystem`](crate::TextSystem).
    /// This method is only useful if you need to paint a single glyph that has already been shaped.
    ///
    /// This method should only be called as part of the paint phase of element drawing.
    pub fn paint_glyph(
        &mut self,
        origin: Point<Pixels>,
        font_id: FontId,
        glyph_id: GlyphId,
        font_size: Pixels,
        color: Hsla,
    ) -> Result<()> {
        self.invalidator.debug_assert_paint();

        let element_opacity = self.element_opacity();
        let scale_factor = self.scale_factor();
        let mut glyph_origin = origin.scale(scale_factor);
        // A glyph is drawn on a whole device pixel, its advance
        // rounded when laid out: every glyph equally crisp, where one at a
        // fraction of a pixel drew softer and lighter than its neighbours.
        glyph_origin.x = ScaledPixels(nearest_pixel(glyph_origin.x.0));

        let params = RenderGlyphParams {
            font_id,
            glyph_id,
            font_size,
            scale_factor,
            is_emoji: false,
        };

        let raster_bounds = self.text_system().raster_bounds(&params)?;
        if !raster_bounds.is_zero() {
            let tile = self
                .sprite_atlas
                .get_or_insert_with(&params.clone().into(), &mut || {
                    let (size, bytes) = self.text_system().rasterize_glyph(&params)?;
                    Ok(Some((size, Cow::Owned(bytes))))
                })?
                .expect("Callback above only errors or returns Some");
            let bounds = Bounds {
                origin: glyph_origin.map(|px| ScaledPixels((px.0 + PIXEL_SLACK).floor())) + raster_bounds.origin.map(Into::into),
                size: tile.bounds.size.map(Into::into),
            };
            for (content_mask, part) in self.glyph_parts(bounds) {
                self.insert_zoomed(MonochromeSprite {
                    order: 0,
                    pad: 0,
                    bounds,
                    content_mask,
                    color: color.opacity(element_opacity * part),
                    tile: tile.clone(),
                    transformation: TransformationMatrix::unit(),
                });
            }
        }
        Ok(())
    }

    /// Paints an emoji glyph into the scene for the next frame at the current z-index.
    ///
    /// The y component of the origin is the baseline of the glyph.
    /// You should generally prefer to use the [`ShapedLine::paint`](crate::ShapedLine::paint) or
    /// [`WrappedLine::paint`](crate::WrappedLine::paint) methods in the [`TextSystem`](crate::TextSystem).
    /// This method is only useful if you need to paint a single emoji that has already been shaped.
    ///
    /// This method should only be called as part of the paint phase of element drawing.
    pub fn paint_emoji(
        &mut self,
        origin: Point<Pixels>,
        font_id: FontId,
        glyph_id: GlyphId,
        font_size: Pixels,
    ) -> Result<()> {
        self.invalidator.debug_assert_paint();

        let scale_factor = self.scale_factor();
        let glyph_origin = origin.scale(scale_factor);
        let params = RenderGlyphParams {
            font_id,
            glyph_id,
            font_size,
            scale_factor,
            is_emoji: true,
        };

        let raster_bounds = self.text_system().raster_bounds(&params)?;
        if !raster_bounds.is_zero() {
            let tile = self
                .sprite_atlas
                .get_or_insert_with(&params.clone().into(), &mut || {
                    let (size, bytes) = self.text_system().rasterize_glyph(&params)?;
                    Ok(Some((size, Cow::Owned(bytes))))
                })?
                .expect("Callback above only errors or returns Some");

            let bounds = Bounds {
                origin: glyph_origin.map(|px| ScaledPixels((px.0 + PIXEL_SLACK).floor())) + raster_bounds.origin.map(Into::into),
                size: tile.bounds.size.map(Into::into),
            };
            for (content_mask, part) in self.glyph_parts(bounds) {
                let opacity = self.element_opacity();

                self.insert_zoomed(PolychromeSprite {
                    order: 0,
                    hdr_peak: 0.0,
                    grayscale: false,
                    bounds,
                    corner_radii: Default::default(),
                    content_mask,
                    tile: tile.clone(),
                    opacity: opacity * part,
                    angle: 0.,
                    pad: 0,
                });
            }
        }
        Ok(())
    }

    /// Paint a monochrome SVG into the scene for the next frame at the current stacking context.
    ///
    /// This method should only be called as part of the paint phase of element drawing.
    pub fn paint_svg(
        &mut self,
        bounds: Bounds<Pixels>,
        path: SharedString,
        transformation: TransformationMatrix,
        color: Hsla,
        cx: &App,
    ) -> Result<()> {
        self.invalidator.debug_assert_paint();

        let element_opacity = self.element_opacity();
        let scale_factor = self.scale_factor();

        // Icons are rasterized at exactly their size in device pixels and
        // placed on whole device pixels, so each texel lands on one pixel.
        // Rendered at twice the size and drawn back at half through a linear
        // sampler, or between pixels, their edges were filtered a second
        // time and came out soft.
        let bounds = bounds.scale(scale_factor);
        let params = RenderSvgParams {
            path,
            size: bounds
                .size
                .map(|pixels| DevicePixels::from(pixels.0.round().max(1.) as i32)),
        };

        let Some(tile) =
            self.sprite_atlas
                .get_or_insert_with(&params.clone().into(), &mut || {
                    let Some((size, bytes)) = cx.svg_renderer.render(&params)? else {
                        return Ok(None);
                    };
                    Ok(Some((size, Cow::Owned(bytes))))
                })?
        else {
            return Ok(());
        };
        let content_mask = self.content_mask().scale(scale_factor);
        let tile_size = tile.bounds.size.map(|value| value.0 as f32);
        let svg_bounds = Bounds {
            origin: Point::new(
                ScaledPixels(nearest_pixel(bounds.center().x.0 - tile_size.width / 2.)),
                ScaledPixels(nearest_pixel(bounds.center().y.0 - tile_size.height / 2.)),
            ),
            size: tile_size.map(ScaledPixels),
        };

        self.insert_zoomed(MonochromeSprite {
            order: 0,
            pad: 0,
            bounds: svg_bounds,
            content_mask,
            color: color.opacity(element_opacity),
            tile,
            transformation,
        });

        Ok(())
    }

    /// Paint an image into the scene for the next frame at the current z-index.
    /// This method will panic if the frame_index is not valid
    ///
    /// This method should only be called as part of the paint phase of element drawing.
    pub fn paint_image(
        &mut self,
        bounds: Bounds<Pixels>,
        corner_radii: Corners<Pixels>,
        data: Arc<RenderImage>,
        frame_index: usize,
        grayscale: bool,
    ) -> Result<()> {
        self.paint_turned_image(bounds, 0., corner_radii, data, frame_index, grayscale)
    }

    /// As [`Self::paint_image`], turned about its middle by `angle`, in
    /// radians clockwise: a picture on its way round to another side up.
    /// One in shared memory ([`RenderImage::from_shared_frame`]) isn't.
    ///
    /// This method should only be called as part of the paint phase of element drawing.
    pub fn paint_turned_image(
        &mut self,
        bounds: Bounds<Pixels>,
        angle: f32,
        corner_radii: Corners<Pixels>,
        data: Arc<RenderImage>,
        frame_index: usize,
        grayscale: bool,
    ) -> Result<()> {
        self.invalidator.debug_assert_paint();

        let scale_factor = self.scale_factor();
        let bounds = bounds.scale(scale_factor);
        if let Some(source) = &data.surface {
            assert_eq!(frame_index, 0);
            self.insert_zoomed(crate::PaintSurface {
                order: 0,
                bounds,
                content_mask: self.content_mask().scale(scale_factor),
                source: source.clone(),
                corner_radii: corner_radii.scale(scale_factor),
                opacity: self.element_opacity(),
                grayscale,
                opaque: false,
                presentation: None,
            });
            return Ok(());
        }
        // An HDR picture's HDR frame in a window drawn in HDR; its 8-bit,
        // tone-mapped frame everywhere else, its peak negated so the
        // platform knows an HDR picture is showing
        // (`Scene::shows_hdr_pictures`).
        let picture_peak = data
            .hdr_peak()
            .filter(|_| data.hdr_bytes(frame_index).is_some());
        let hdr_peak = picture_peak.filter(|_| self.display_colour.hdr);
        let params = RenderImageParams {
            image_id: data.id,
            frame_index,
            hdr: hdr_peak.is_some(),
        };

        let tile = self
            .sprite_atlas
            .get_or_insert_with(&params.into(), &mut || {
                let bytes = if hdr_peak.is_some() {
                    data.hdr_bytes(frame_index)
                } else {
                    data.as_bytes(frame_index)
                };
                Ok(Some((
                    data.size(frame_index),
                    Cow::Borrowed(
                        bytes.expect("It's the caller's job to pass a valid frame index"),
                    ),
                )))
            })?
            .expect("Callback above only returns Some");
        let content_mask = self.content_mask().scale(scale_factor);
        let corner_radii = corner_radii.scale(scale_factor);
        let opacity = self.element_opacity();
        let bounds = crate::render::scene::box_round(bounds, angle);

        self.insert_zoomed(PolychromeSprite {
            order: 0,
            hdr_peak: match (hdr_peak, picture_peak) {
                (Some(peak), _) => peak,
                (None, Some(peak)) => -peak.max(1.0),
                (None, None) => 0.0,
            },
            grayscale,
            bounds,
            content_mask,
            corner_radii,
            tile,
            opacity,
            angle,
            pad: 0,
        });
        Ok(())
    }

    /// Paints another process's GPU frame (a dma-buf, [`DmaBufFrame`])
    /// into `bounds`, stretched to fill them, without copying it. Linux
    /// only. This method should only be called as part of the paint phase.
    ///
    /// Its fourth byte is its alpha, premultiplied, as in DRM's `ARGB8888`.
    /// For a format without one, [`Window::paint_opaque_dma_buf`].
    pub fn paint_dma_buf(&mut self, bounds: Bounds<Pixels>, frame: crate::DmaBufFrame) {
        self.paint_dma_buf_surface(bounds, frame, false);
    }

    /// Paints a frame as [`Window::paint_dma_buf`] does, but covering what's
    /// behind it whatever its fourth byte holds: DRM's `XRGB8888`, where a
    /// game can leave anything there.
    pub fn paint_opaque_dma_buf(&mut self, bounds: Bounds<Pixels>, frame: crate::DmaBufFrame) {
        self.paint_dma_buf_surface(bounds, frame, true);
    }

    fn paint_dma_buf_surface(
        &mut self,
        bounds: Bounds<Pixels>,
        frame: crate::DmaBufFrame,
        opaque: bool,
    ) {
        self.paint_frame(bounds, crate::platform::SurfaceSource::DmaBuf(frame), opaque);
    }

    fn paint_frame(
        &mut self,
        bounds: Bounds<Pixels>,
        source: crate::platform::SurfaceSource,
        opaque: bool,
    ) {
        use crate::PaintSurface;

        self.invalidator.debug_assert_paint();

        let scale_factor = self.scale_factor();
        let bounds = bounds.scale(scale_factor);
        let content_mask = self.content_mask().scale(scale_factor);
        self.insert_zoomed(PaintSurface {
            order: 0,
            bounds,
            content_mask,
            source,
            corner_radii: Corners::default(),
            opacity: 1.0,
            grayscale: false,
            opaque,
            presentation: None,
        });
    }

    /// Removes an image from the sprite atlas.
    pub fn drop_image(&mut self, data: Arc<RenderImage>) -> Result<()> {
        if data.surface.is_some() {
            return Ok(());
        }
        for frame_index in 0..data.frame_count() {
            for hdr in [false, true] {
                let params = RenderImageParams {
                    image_id: data.id,
                    frame_index,
                    hdr,
                };
                self.sprite_atlas.remove(&params.into());
            }
        }

        Ok(())
    }

    /// Add a node to the layout tree for the current frame. Takes the `Style` of the element for which
    /// layout is being requested, along with the layout ids of any children. This method is called during
    /// calls to the [`Element::request_layout`] trait method and enables any element to participate in layout.
    ///
    /// This method should only be called as part of the request_layout or prepaint phase of element drawing.
    #[must_use]
    pub fn request_layout(
        &mut self,
        style: Style,
        children: impl IntoIterator<Item = LayoutId>,
        cx: &mut App,
    ) -> LayoutId {
        self.invalidator.debug_assert_prepaint();

        cx.layout_id_buffer.clear();
        cx.layout_id_buffer.extend(children);
        let rem_size = self.rem_size();
        let scale_factor = self.scale_factor();

        self.layout_engine.as_mut().unwrap().request_layout(
            style,
            rem_size,
            scale_factor,
            &cx.layout_id_buffer,
        )
    }

    /// Add a node to the layout tree for the current frame. Instead of taking a `Style` and children,
    /// this variant takes a function that is invoked during layout so you can use arbitrary logic to
    /// determine the element's size. One place this is used internally is when measuring text.
    ///
    /// The given closure is invoked at layout time with the known dimensions and available space and
    /// returns a `Size`.
    ///
    /// This method should only be called as part of the request_layout or prepaint phase of element drawing.
    pub fn request_measured_layout<
        F: FnMut(Size<Option<Pixels>>, Size<AvailableSpace>, &mut Window, &mut App) -> Size<Pixels>
            + 'static,
    >(
        &mut self,
        style: Style,
        measure: F,
    ) -> LayoutId {
        self.request_keyed_layout(style, None, None, measure).0
    }

    /// As [`Window::request_measured_layout`], for a measure that depends on
    /// `key` alone (its text and font, say): a leaf measured with the same
    /// key last frame is reused, with what layout cached for it, and what
    /// its element `kept` of its measurement then is returned, for this
    /// frame's element to take on.
    pub fn request_keyed_layout<
        F: FnMut(Size<Option<Pixels>>, Size<AvailableSpace>, &mut Window, &mut App) -> Size<Pixels>
            + 'static,
    >(
        &mut self,
        style: Style,
        key: Option<Box<dyn crate::LayoutKey>>,
        kept: Option<std::rc::Rc<dyn std::any::Any>>,
        measure: F,
    ) -> (LayoutId, Option<std::rc::Rc<dyn std::any::Any>>) {
        self.invalidator.debug_assert_prepaint();

        let rem_size = self.rem_size();
        let scale_factor = self.scale_factor();
        self.layout_engine
            .as_mut()
            .unwrap()
            .request_measured_layout(style, rem_size, scale_factor, key, kept, measure)
    }

    /// Compute the layout for the given id within the given available space.
    /// This method is called for its side effect, typically by the framework prior to painting.
    /// After calling it, you can request the bounds of the given layout node id or any descendant.
    ///
    /// This method should only be called as part of the prepaint phase of element drawing.
    pub fn compute_layout(
        &mut self,
        layout_id: LayoutId,
        available_space: Size<AvailableSpace>,
        cx: &mut App,
    ) {
        self.invalidator.debug_assert_prepaint();

        let mut layout_engine = self.layout_engine.take().unwrap();
        layout_engine.compute_layout(layout_id, available_space, self, cx);
        self.layout_engine = Some(layout_engine);
    }

    /// Obtain the bounds computed for the given LayoutId relative to the window. This method will usually be invoked by
    /// Skaera itself automatically in order to pass your element its `Bounds` automatically.
    ///
    /// This method should only be called as part of element drawing.
    pub fn layout_bounds(&mut self, layout_id: LayoutId) -> Bounds<Pixels> {
        self.invalidator.debug_assert_prepaint();

        let scale_factor = self.scale_factor();
        let mut bounds = self
            .layout_engine
            .as_mut()
            .unwrap()
            .layout_bounds(layout_id, scale_factor)
            .map(Into::into);
        bounds.origin += self.element_offset();
        bounds
    }

    /// This method should be called during `prepaint`. You can use
    /// the returned [Hitbox] during `paint` or in an event handler
    /// to determine whether the inserted hitbox was the topmost.
    ///
    /// This method should only be called as part of the prepaint phase of element drawing.
    pub fn insert_hitbox(&mut self, bounds: Bounds<Pixels>, behavior: HitboxBehavior) -> Hitbox {
        self.invalidator.debug_assert_prepaint();

        let mut content_mask = self.content_mask();
        // The page may draw under the home indicator, but touches there
        // still belong to the system.
        if self.paint_below > px(0.) {
            content_mask.bounds = content_mask.bounds.intersect(&Bounds {
                origin: Point::default(),
                size: self.viewport_size,
            });
        }
        let id = self.next_hitbox_id;
        self.next_hitbox_id = self.next_hitbox_id.next();
        let hitbox = Hitbox {
            id,
            bounds,
            content_mask,
            behavior,
            pulled: self.pulled_by,
        };
        // An inert hitbox is handed back but never hit-tested.
        if self.inert_depth == 0 {
            self.next_frame.hitboxes.push(hitbox.clone());
        }
        hitbox
    }

    /// Has buttons in `hitbox` wait for a finger to rest before they press in
    /// ([`crate::TouchHold::Rested`]), rather than press as it lands: for what
    /// a finger scrolls or swipes, as it may be about to.
    ///
    /// This method should only be called as part of the paint phase of element drawing.
    pub fn press_after_rest(&mut self, hitbox: HitboxId) {
        self.on_mouse_event(move |event: &crate::TouchHoldEvent, phase, window, cx| {
            if phase == DispatchPhase::Capture
                && event.phase == crate::TouchHold::Touched
                && hitbox.is_hovered(window)
            {
                cx.stop_propagation();
            }
        });
    }

    /// Set a hitbox which will act as a control area of the platform window.
    ///
    /// This method should only be called as part of the paint phase of element drawing.
    pub fn insert_window_control_hitbox(&mut self, area: WindowControlArea, hitbox: Hitbox) {
        self.invalidator.debug_assert_paint();
        self.next_frame.window_control_hitboxes.push((area, hitbox));
    }

    /// Sets the key context for the current element. This context will be used to translate
    /// keybindings into actions.
    ///
    /// This method should only be called as part of the paint phase of element drawing.
    pub fn set_key_context(&mut self, context: KeyContext) {
        self.invalidator.debug_assert_paint();
        self.next_frame.dispatch_tree.set_key_context(context);
    }

    /// Sets the focus handle for the current element. This handle will be used to manage focus state
    /// and keyboard event dispatch for the element.
    ///
    /// This method should only be called as part of the prepaint phase of element drawing.
    pub fn set_focus_handle(&mut self, focus_handle: &FocusHandle, _: &App) {
        self.invalidator.debug_assert_prepaint();
        if focus_handle.is_focused(self) {
            self.next_frame.focus = Some(focus_handle.id);
        }
        self.next_frame.dispatch_tree.set_focus_id(focus_handle.id);
    }

    /// Sets the view id for the current element, which will be used to manage view caching.
    ///
    /// This method should only be called as part of element prepaint. We plan on removing this
    /// method eventually when we solve some issues that require us to construct editor elements
    /// directly instead of always using editors via views.
    pub fn set_view_id(&mut self, view_id: EntityId) {
        self.invalidator.debug_assert_prepaint();
        self.next_frame.dispatch_tree.set_view_id(view_id);
    }

    /// Get the entity ID for the currently rendering view
    pub fn current_view(&self) -> EntityId {
        self.invalidator.debug_assert_paint_or_prepaint();
        self.rendered_entity_stack.last().copied().unwrap()
    }

    pub(crate) fn with_rendered_view<R>(
        &mut self,
        id: EntityId,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        self.rendered_entity_stack.push(id);
        let result = f(self);
        self.rendered_entity_stack.pop();
        result
    }

    /// Executes the provided function with the specified image cache.
    pub fn with_image_cache<F, R>(&mut self, image_cache: Option<AnyImageCache>, f: F) -> R
    where
        F: FnOnce(&mut Self) -> R,
    {
        if let Some(image_cache) = image_cache {
            self.image_cache_stack.push(image_cache);
            let result = f(self);
            self.image_cache_stack.pop();
            result
        } else {
            f(self)
        }
    }

    /// Sets an input handler, such as [`ElementInputHandler`][element_input_handler], which interfaces with the
    /// platform to receive textual input with proper integration with concerns such
    /// as IME interactions. This handler will be active for the upcoming frame until the following frame is
    /// rendered.
    ///
    /// This method should only be called as part of the paint phase of element drawing.
    ///
    /// [element_input_handler]: crate::ElementInputHandler
    pub fn handle_input(
        &mut self,
        focus_handle: &FocusHandle,
        input_handler: impl InputHandler,
        cx: &App,
    ) {
        self.invalidator.debug_assert_paint();

        if focus_handle.is_focused(self) {
            if std::mem::take(&mut self.reveal_input)
                && let Some(bounds) = input_handler.element_bounds()
            {
                crate::element::reveal(bounds, self, cx);
            }
            let cx = self.to_async(cx);
            self.next_frame
                .input_handlers
                .push(Some(PlatformInputHandler::new(cx, Box::new(input_handler))));
        }
    }

    /// Register a mouse event listener on the window for the next frame. The type of event
    /// is determined by the first parameter of the given listener. When the next frame is rendered
    /// the listener will be cleared.
    ///
    /// This method should only be called as part of the paint phase of element drawing.
    pub fn on_mouse_event<Event: MouseEvent>(
        &mut self,
        mut handler: impl FnMut(&Event, DispatchPhase, &mut Window, &mut App) + 'static,
    ) {
        self.invalidator.debug_assert_paint();

        self.next_frame.mouse_listeners.push(Some(Box::new(
            move |event: &dyn Any, phase: DispatchPhase, window: &mut Window, cx: &mut App| {
                if let Some(event) = event.downcast_ref() {
                    handler(event, phase, window, cx)
                }
            },
        )));
    }

    /// Register a key event listener on the window for the next frame. The type of event
    /// is determined by the first parameter of the given listener. When the next frame is rendered
    /// the listener will be cleared.
    ///
    /// This is a fairly low-level method, so prefer using event handlers on elements unless you have
    /// a specific need to register a global listener.
    ///
    /// This method should only be called as part of the paint phase of element drawing.
    pub fn on_key_event<Event: KeyEvent>(
        &mut self,
        listener: impl Fn(&Event, DispatchPhase, &mut Window, &mut App) + 'static,
    ) {
        self.invalidator.debug_assert_paint();

        self.next_frame.dispatch_tree.on_key_event(Rc::new(
            move |event: &dyn Any, phase, window: &mut Window, cx: &mut App| {
                if let Some(event) = event.downcast_ref::<Event>() {
                    listener(event, phase, window, cx)
                }
            },
        ));
    }

    /// Register a modifiers changed event listener on the window for the next frame.
    ///
    /// This is a fairly low-level method, so prefer using event handlers on elements unless you have
    /// a specific need to register a global listener.
    ///
    /// This method should only be called as part of the paint phase of element drawing.
    pub fn on_modifiers_changed(
        &mut self,
        listener: impl Fn(&ModifiersChangedEvent, &mut Window, &mut App) + 'static,
    ) {
        self.invalidator.debug_assert_paint();

        self.next_frame.dispatch_tree.on_modifiers_changed(Rc::new(
            move |event: &ModifiersChangedEvent, window: &mut Window, cx: &mut App| {
                listener(event, window, cx)
            },
        ));
    }

    fn reset_cursor_style(&self, cx: &mut App) {
        // Set the cursor only if we're the active window.
        if self.is_window_hovered() {
            // Jellyfiche file drags keep the normal pointer even over text fields
            // and controls. Foreign Wayland surfaces still own their cursor.
            let style = if self.pointer_locked() {
                CursorStyle::None
            } else if cx.has_active_drag() || self.native_file_drag_active() {
                CursorStyle::Arrow
            } else {
                self.rendered_frame.cursor_style(self).unwrap_or(CursorStyle::Arrow)
            };
            cx.platform.set_cursor_style(style);
        }
    }

    /// Dispatch a given keystroke as though the user had typed it.
    /// You can create a keystroke with Keystroke::parse("").
    pub fn dispatch_keystroke(&mut self, keystroke: Keystroke, cx: &mut App) -> bool {
        let keystroke = keystroke.with_simulated_ime();
        let result = self.dispatch_event(
            PlatformInput::KeyDown(KeyDownEvent {
                keystroke: keystroke.clone(),
                is_held: false,
                keycode: None,
            }),
            cx,
        );
        if !result.propagate {
            return true;
        }

        if let Some(input) = keystroke.key_char
            && let Some(mut input_handler) = self.platform_window.take_input_handler()
        {
            input_handler.dispatch_input(&input, self, cx);
            self.platform_window.set_input_handler(input_handler);
            return true;
        }

        false
    }

    /// Dispatch a mouse or keyboard event on the window.
    pub fn dispatch_event(&mut self, event: PlatformInput, cx: &mut App) -> DispatchEventResult {
        // Keys show where the focus is, a press of the pointer hides it.
        // Not drawn again for this alone: what handles the key or the
        // press draws the window again. Escape leaves it as it was: closing
        // what the pointer opened gives the focus back without lighting it.
        if let PlatformInput::KeyDown(key) = &event
            && key.keystroke.key != "escape"
            && !self.platform_window.types_on_screen()
        {
            self.focus_was_by_keys = self.focus_by_keys;
            self.focus_by_keys = true;
            self.focus_showed = Some(self.focus_visible);
            self.focus_visible = true;
            self.hide_idle_focus(cx);
        }
        if let PlatformInput::MouseDown(_)
        | PlatformInput::ScrollWheel(_)
        | PlatformInput::Pinch(_) = &event
        {
            self.heading_to_end = None;
        }
        // Handlers may set this to false by calling `stop_propagation`.
        cx.propagate_event = true;
        // Handlers may set this to true by calling `prevent_default`.
        self.default_prevented = false;
        (self.scrolled, self.stretched, self.start_still) = (false, false, false);

        let event = match event {
            // Track the mouse position with our own state, since accessing the platform
            // API for the mouse position can only occur on the main thread.
            PlatformInput::MouseMove(mouse_move) => {
                self.mouse_position = mouse_move.position;
                if mouse_move.position != crate::platform::touch::AWAY {
                    self.mouse_used();
                }
                self.modifiers = mouse_move.modifiers;
                PlatformInput::MouseMove(mouse_move)
            }
            PlatformInput::MouseDown(mouse_down) => {
                self.mouse_position = mouse_down.position;
                self.modifiers = mouse_down.modifiers;
                self.mouse_used();
                self.press_moved_window.set(false);
                self.focus_visible = false;
                self.focus_showed = None;
                self.focus_idle = None;
                self.focus_by_keys = false;
                self.focus_was_by_keys = false;
                PlatformInput::MouseDown(mouse_down)
            }
            PlatformInput::MouseUp(mouse_up) => {
                self.mouse_position = mouse_up.position;
                self.modifiers = mouse_up.modifiers;
                PlatformInput::MouseUp(mouse_up)
            }
            PlatformInput::MouseExited(mouse_exited) => {
                self.modifiers = mouse_exited.modifiers;
                self.finger = false;
                PlatformInput::MouseExited(mouse_exited)
            }
            PlatformInput::ModifiersChanged(modifiers_changed) => {
                self.modifiers = modifiers_changed.modifiers;
                self.capslock = modifiers_changed.capslock;
                PlatformInput::ModifiersChanged(modifiers_changed)
            }
            PlatformInput::ScrollWheel(scroll_wheel) => {
                self.mouse_position = scroll_wheel.position;
                self.finger_taken = false;
                if scroll_wheel.touch_phase == crate::TouchPhase::Started {
                    self.slide_origin = None;
                }
                self.modifiers = scroll_wheel.modifiers;
                PlatformInput::ScrollWheel(scroll_wheel)
            }
            PlatformInput::TouchHold(hold) => {
                self.mouse_position = hold.position;
                self.finger = true;
                if !std::mem::replace(&mut self.touched, true) {
                    self.refresh();
                }
                if hold.phase == crate::TouchHold::Touched {
                    self.default_prevented = std::mem::take(&mut self.finger_taken);
                }
                self.pulled = hold.phase == crate::TouchHold::Pulled;
                PlatformInput::TouchHold(hold)
            }
            PlatformInput::Pinch(pinch) => {
                // What it began on has it, wherever the fingers go.
                if pinch.phase == crate::TouchPhase::Started {
                    self.pinched_at = pinch.position;
                }
                self.mouse_position = self.pinched_at;
                self.modifiers = pinch.modifiers;
                PlatformInput::Pinch(pinch)
            }
            // Translate dragging and dropping of external files from the operating system
            // to internal drag and drop events.
            PlatformInput::FileDrop(file_drop) => match file_drop {
                FileDropEvent::Entered { position, paths } => {
                    self.mouse_position = position;
                    if cx.active_drag.is_none() {
                        cx.active_drag = Some(AnyDrag {
                            value: Arc::new(paths.clone()),
                            view: cx.new(|_| paths).into(),
                            cursor_offset: position,
                            cursor_style: None,
                        });
                    }
                    PlatformInput::MouseMove(MouseMoveEvent {
                        position,
                        pressed_button: Some(MouseButton::Left),
                        modifiers: Modifiers::default(),
                    })
                }
                FileDropEvent::Pending { position } => {
                    self.mouse_position = position;
                    PlatformInput::MouseMove(MouseMoveEvent {
                        position,
                        pressed_button: Some(MouseButton::Left),
                        modifiers: Modifiers::default(),
                    })
                }
                FileDropEvent::Submit { position } => {
                    cx.activate(true);
                    self.mouse_position = position;
                    PlatformInput::MouseUp(MouseUpEvent {
                        button: MouseButton::Left,
                        position,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    })
                }
                FileDropEvent::Exited => {
                    cx.active_drag.take();
                    PlatformInput::FileDrop(FileDropEvent::Exited)
                }
            },
            PlatformInput::KeyDown(_) | PlatformInput::KeyUp(_) => event,
        };
        // Left, the pointer is over nothing in the window: what it was over
        // unlights, and hover listeners hear it's gone.
        match &event {
            PlatformInput::MouseExited(_) | PlatformInput::FileDrop(FileDropEvent::Exited) => {
                self.pointer_outside = true;
                self.refresh();
            }
            PlatformInput::MouseMove(_)
            | PlatformInput::MouseDown(_)
            | PlatformInput::MouseUp(_)
            | PlatformInput::ScrollWheel(_)
            | PlatformInput::TouchHold(_)
            | PlatformInput::Pinch(_) => self.pointer_outside = false,
            _ => {}
        }
        // The menu a hold opened closed as its finger moved. Drawn without
        // it, the press that begins the drag reaches what's under it.
        if matches!(event, PlatformInput::MouseDown(_)) && mem::take(&mut self.pulled) {
            self.draw(cx).clear();
        }

        self.draw_recorded(&event, cx);
        let dragged = cx.has_active_drag();
        if let Some(any_mouse_event) = event.mouse_event() {
            self.dispatch_mouse_event(any_mouse_event, cx);
            self.feel_held(&event, dragged);
        } else if let Some(any_key_event) = event.keyboard_event() {
            self.dispatch_key_event(any_key_event, cx);
        }

        DispatchEventResult {
            propagate: cx.propagate_event,
            default_prevented: self.default_prevented,
        }
    }

    /// What a finger that holds something feels of it, whatever that is: here for all there is
    /// to hold.
    fn feel_held(&mut self, event: &PlatformInput, dragged: bool) {
        match event {
            PlatformInput::TouchHold(hold) => match hold.phase {
                // Something under it can be pulled from here on, and a menu may yet open.
                crate::TouchHold::Held if self.default_prevented => {
                    self.haptic_of(Haptic::Lift, 0.6)
                }
                crate::TouchHold::Opened if !self.default_prevented => self.haptic(Haptic::Lift),
                _ => {}
            },
            PlatformInput::MouseUp(_) if dragged => self.haptic(Haptic::Drop),
            _ => {}
        }
    }

    /// What's under the pointer in `frame`: nothing once it has left the
    /// window.
    fn pointer_hit_test(&self, frame: &Frame) -> HitTest {
        if self.pointer_outside {
            HitTest::default()
        } else {
            frame.hit_test(self.mouse_position)
        }
    }

    fn dispatch_mouse_event(&mut self, event: &dyn Any, cx: &mut App) {
        if event
            .downcast_ref::<crate::ScrollWheelEvent>()
            .is_some_and(|event| event.touch_phase == crate::TouchPhase::Ended)
        {
            if crate::platform::touch::pan_cancelled() {
                self.take_from_scrolling(cx);
            } else {
                self.let_go_of_pulled(cx);
            }
        }
        let hit_test = self.pointer_hit_test(&self.rendered_frame);
        if hit_test != self.mouse_hit_test {
            self.mouse_hit_test = hit_test;
            self.reset_cursor_style(cx);
        }

        let mut mouse_listeners = mem::take(&mut self.rendered_frame.mouse_listeners);
        let generation = self.frame_generation;
        let listeners_out = mem::replace(&mut self.listeners_out, true);

        // Capture phase, events bubble from back to front. Handlers for this phase are used for
        // special purposes, such as detecting events outside of a given Bounds.
        for listener in &mut mouse_listeners {
            let listener = listener.as_mut().unwrap();
            listener(event, DispatchPhase::Capture, self, cx);
            if !cx.propagate_event {
                break;
            }
        }

        // Bubble phase, where most normal handlers do their work.
        if cx.propagate_event {
            for listener in mouse_listeners.iter_mut().rev() {
                let listener = listener.as_mut().unwrap();
                listener(event, DispatchPhase::Bubble, self, cx);
                if !cx.propagate_event {
                    break;
                }
            }
        }

        self.listeners_out = listeners_out;
        // A listener that drew the window replaced the frame these came
        // from: the new frame has its own, which these mustn't overwrite.
        if self.frame_generation == generation {
            self.rendered_frame.mouse_listeners = mouse_listeners;
        }

        if cx.has_active_drag() {
            if event.is::<MouseMoveEvent>() {
                // If this was a mouse move event, redraw the window so that the
                // active drag can follow the mouse cursor.
                self.refresh();
            } else if event.is::<MouseUpEvent>() {
                // If this was a mouse up event, cancel the active drag and redraw
                // the window.
                cx.active_drag = None;
                self.refresh();
            }
        }
    }

    fn dispatch_key_event(&mut self, event: &dyn Any, cx: &mut App) {
        if self.invalidator.is_dirty() {
            self.draw(cx).clear();
        }

        let node_id = self.focus_node_id_in_rendered_frame(self.focus);
        let dispatch_path = self.rendered_frame.dispatch_tree.dispatch_path(node_id);

        let mut keystroke: Option<Keystroke> = None;

        if let Some(event) = event.downcast_ref::<ModifiersChangedEvent>() {
            if event.modifiers.number_of_modifiers() == 0
                && self.pending_modifier.modifiers.number_of_modifiers() == 1
                && !self.pending_modifier.saw_keystroke
            {
                let key = match self.pending_modifier.modifiers {
                    modifiers if modifiers.shift => Some("shift"),
                    modifiers if modifiers.control => Some("control"),
                    modifiers if modifiers.alt => Some("alt"),
                    modifiers if modifiers.platform => Some("platform"),
                    modifiers if modifiers.function => Some("function"),
                    _ => None,
                };
                if let Some(key) = key {
                    keystroke = Some(Keystroke {
                        key: key.to_string(),
                        key_char: None,
                        modifiers: Modifiers::default(),
                    });
                }
            }

            if self.pending_modifier.modifiers.number_of_modifiers() == 0
                && event.modifiers.number_of_modifiers() == 1
            {
                self.pending_modifier.saw_keystroke = false
            }
            self.pending_modifier.modifiers = event.modifiers
        } else if let Some(key_down_event) = event.downcast_ref::<KeyDownEvent>() {
            self.pending_modifier.saw_keystroke = true;
            keystroke = Some(key_down_event.keystroke.clone());
            self.note_key_press(&key_down_event.keystroke, key_down_event.is_held);
        }

        let Some(keystroke) = keystroke else {
            self.finish_dispatch_key_event(event, dispatch_path, self.context_stack(), cx);
            return;
        };

        cx.propagate_event = true;
        self.dispatch_keystroke_interceptors(event, self.context_stack(), cx);
        if !cx.propagate_event {
            self.finish_dispatch_key_event(event, dispatch_path, self.context_stack(), cx);
            return;
        }

        let mut currently_pending = self.pending_input.take().unwrap_or_default();
        if currently_pending.focus.is_some() && currently_pending.focus != self.focus {
            currently_pending = PendingInput::default();
        }

        let match_result = self.rendered_frame.dispatch_tree.dispatch_key(
            currently_pending.keystrokes,
            keystroke,
            &dispatch_path,
        );

        if !match_result.to_replay.is_empty() {
            self.replay_pending_input(match_result.to_replay, cx);
            cx.propagate_event = true;
        }

        if !match_result.pending.is_empty() {
            currently_pending.keystrokes = match_result.pending;
            currently_pending.focus = self.focus;
            currently_pending.timer = Some(self.spawn(cx, async move |cx| {
                cx.background_executor.timer(Duration::from_secs(1)).await;
                cx.update(move |window, cx| {
                    let Some(currently_pending) = window
                        .pending_input
                        .take()
                        .filter(|pending| pending.focus == window.focus)
                    else {
                        return;
                    };

                    let node_id = window.focus_node_id_in_rendered_frame(window.focus);
                    let dispatch_path = window.rendered_frame.dispatch_tree.dispatch_path(node_id);

                    let to_replay = window
                        .rendered_frame
                        .dispatch_tree
                        .flush_dispatch(currently_pending.keystrokes, &dispatch_path);

                    window.pending_input_changed(cx);
                    window.replay_pending_input(to_replay, cx)
                })
                .log_err();
            }));
            self.pending_input = Some(currently_pending);
            self.pending_input_changed(cx);
            cx.propagate_event = false;
            return;
        }

        for binding in match_result.bindings {
            self.dispatch_action_on_node(node_id, binding.action.as_ref(), cx);
            if !cx.propagate_event {
                self.dispatch_keystroke_observers(
                    event,
                    Some(binding.action),
                    match_result.context_stack,
                    cx,
                );
                self.pending_input_changed(cx);
                return;
            }
        }

        self.finish_dispatch_key_event(event, dispatch_path, match_result.context_stack, cx);
        self.pending_input_changed(cx);
    }

    fn finish_dispatch_key_event(
        &mut self,
        event: &dyn Any,
        dispatch_path: SmallVec<[DispatchNodeId; 32]>,
        context_stack: Vec<KeyContext>,
        cx: &mut App,
    ) {
        self.arrow_area = None;
        self.dispatch_key_down_up_event(event, &dispatch_path, cx);
        let area = self.arrow_area.take();
        if !cx.propagate_event {
            return;
        }
        // A key nothing took moves the focus by where things are
        // (`keyboard.rs`). An arrow kept inside a dialog ends there, whether
        // or not it moved.
        if let Some(KeyDownEvent { keystroke, is_held, .. }) =
            event.downcast_ref::<KeyDownEvent>()
            && self.move_focus_by_key(keystroke, *is_held, area.as_ref(), cx)
        {
            cx.propagate_event = false;
            return;
        }

        self.dispatch_modifiers_changed_event(event, &dispatch_path, cx);
        if !cx.propagate_event {
            return;
        }

        self.dispatch_keystroke_observers(event, None, context_stack, cx);
    }

    fn pending_input_changed(&mut self, cx: &mut App) {
        self.pending_input_observers
            .clone()
            .retain(&(), |callback| callback(self, cx));
    }

    fn dispatch_key_down_up_event(
        &mut self,
        event: &dyn Any,
        dispatch_path: &SmallVec<[DispatchNodeId; 32]>,
        cx: &mut App,
    ) {
        // Capture phase
        for node_id in dispatch_path {
            let node = self.rendered_frame.dispatch_tree.node(*node_id);

            for key_listener in node.key_listeners.clone() {
                key_listener(event, DispatchPhase::Capture, self, cx);
                if !cx.propagate_event {
                    return;
                }
            }
        }

        // Bubble phase
        for node_id in dispatch_path.iter().rev() {
            // Handle low level key events
            let node = self.rendered_frame.dispatch_tree.node(*node_id);
            for key_listener in node.key_listeners.clone() {
                key_listener(event, DispatchPhase::Bubble, self, cx);
                if !cx.propagate_event {
                    return;
                }
            }
        }
    }

    fn dispatch_modifiers_changed_event(
        &mut self,
        event: &dyn Any,
        dispatch_path: &SmallVec<[DispatchNodeId; 32]>,
        cx: &mut App,
    ) {
        let Some(event) = event.downcast_ref::<ModifiersChangedEvent>() else {
            return;
        };
        for node_id in dispatch_path.iter().rev() {
            let node = self.rendered_frame.dispatch_tree.node(*node_id);
            for listener in node.modifiers_changed_listeners.clone() {
                listener(event, self, cx);
                if !cx.propagate_event {
                    return;
                }
            }
        }
    }

    pub(crate) fn clear_pending_keystrokes(&mut self) {
        self.pending_input.take();
    }

    fn replay_pending_input(&mut self, replays: SmallVec<[Replay; 1]>, cx: &mut App) {
        let node_id = self.focus_node_id_in_rendered_frame(self.focus);
        let dispatch_path = self.rendered_frame.dispatch_tree.dispatch_path(node_id);

        'replay: for replay in replays {
            let event = KeyDownEvent {
                keystroke: replay.keystroke.clone(),
                is_held: false,
                keycode: None,
            };

            cx.propagate_event = true;
            for binding in replay.bindings {
                self.dispatch_action_on_node(node_id, binding.action.as_ref(), cx);
                if !cx.propagate_event {
                    self.dispatch_keystroke_observers(
                        &event,
                        Some(binding.action),
                        Vec::default(),
                        cx,
                    );
                    continue 'replay;
                }
            }

            self.dispatch_key_down_up_event(&event, &dispatch_path, cx);
            if !cx.propagate_event {
                continue 'replay;
            }
            if let Some(input) = replay.keystroke.key_char.as_ref().cloned()
                && let Some(mut input_handler) = self.platform_window.take_input_handler()
            {
                input_handler.dispatch_input(&input, self, cx);
                self.platform_window.set_input_handler(input_handler)
            }
        }
    }

    /// Where keys and actions go: the focused element, or, while it isn't
    /// drawn (a pressed button that went away, a closed page's field), the
    /// nearest element still drawn around where the focus last was. With
    /// nothing focused, the root.
    ///
    /// The root is the root view's own node, outside every element the view
    /// draws: falling back to it, a gone element took the window's own key
    /// context (bindings such as Ctrl+Q on the outermost element) with it,
    /// and the window answered no shortcut until a click focused something.
    fn focus_node_id_in_rendered_frame(&self, focus_id: Option<FocusId>) -> DispatchNodeId {
        let tree = &self.rendered_frame.dispatch_tree;
        let Some(focus_id) = focus_id else {
            return tree.root_node_id();
        };
        tree.focusable_node_id(focus_id)
            .or_else(|| {
                self.drawn_focus_path
                    .iter()
                    .rev()
                    .find_map(|&around| tree.focusable_node_id(around))
            })
            .unwrap_or_else(|| tree.root_node_id())
    }

    fn dispatch_action_on_node(
        &mut self,
        node_id: DispatchNodeId,
        action: &dyn Action,
        cx: &mut App,
    ) {
        let dispatch_path = self.rendered_frame.dispatch_tree.dispatch_path(node_id);

        // Capture phase for global actions.
        cx.propagate_event = true;
        if let Some(mut global_listeners) = cx
            .global_action_listeners
            .remove(&action.as_any().type_id())
        {
            for listener in &global_listeners {
                listener(action.as_any(), DispatchPhase::Capture, cx);
                if !cx.propagate_event {
                    break;
                }
            }

            global_listeners.extend(
                cx.global_action_listeners
                    .remove(&action.as_any().type_id())
                    .unwrap_or_default(),
            );

            cx.global_action_listeners
                .insert(action.as_any().type_id(), global_listeners);
        }

        if !cx.propagate_event {
            return;
        }

        // Capture phase for window actions.
        for node_id in &dispatch_path {
            let node = self.rendered_frame.dispatch_tree.node(*node_id);
            for DispatchActionListener {
                action_type,
                listener,
            } in node.action_listeners.clone()
            {
                let any_action = action.as_any();
                if action_type == any_action.type_id() {
                    listener(any_action, DispatchPhase::Capture, self, cx);

                    if !cx.propagate_event {
                        return;
                    }
                }
            }
        }

        // Bubble phase for window actions.
        for node_id in dispatch_path.iter().rev() {
            let node = self.rendered_frame.dispatch_tree.node(*node_id);
            for DispatchActionListener {
                action_type,
                listener,
            } in node.action_listeners.clone()
            {
                let any_action = action.as_any();
                if action_type == any_action.type_id() {
                    cx.propagate_event = false; // Actions stop propagation by default during the bubble phase
                    listener(any_action, DispatchPhase::Bubble, self, cx);

                    if !cx.propagate_event {
                        return;
                    }
                }
            }
        }

        // Bubble phase for global actions.
        if let Some(mut global_listeners) = cx
            .global_action_listeners
            .remove(&action.as_any().type_id())
        {
            for listener in global_listeners.iter().rev() {
                cx.propagate_event = false; // Actions stop propagation by default during the bubble phase

                listener(action.as_any(), DispatchPhase::Bubble, cx);
                if !cx.propagate_event {
                    break;
                }
            }

            global_listeners.extend(
                cx.global_action_listeners
                    .remove(&action.as_any().type_id())
                    .unwrap_or_default(),
            );

            cx.global_action_listeners
                .insert(action.as_any().type_id(), global_listeners);
        }
    }

    /// Register the given handler to be invoked whenever the global of the given type
    /// is updated.
    pub fn observe_global<G: Global>(
        &mut self,
        cx: &mut App,
        f: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Subscription {
        let window_handle = self.handle;
        let (subscription, activate) = cx.global_observers.insert(
            TypeId::of::<G>(),
            Box::new(move |cx| {
                window_handle
                    .update(cx, |_, window, cx| f(window, cx))
                    .is_ok()
            }),
        );
        cx.defer(move |_| activate());
        subscription
    }

    /// Focus the current window and bring it to the foreground at the platform level.
    pub fn activate_window(&self) {
        self.platform_window.activate();
    }

    /// Brings the window forward with `token`, an activation token another
    /// program handed over (on Wayland, an `xdg_activation_v1` token, such
    /// as a notification portal's). The desktop honours it where it would
    /// refuse [`Window::activate_window`] without recent input.
    pub fn activate_window_with_token(&self, token: String) {
        self.platform_window.activate_with_token(token);
    }

    /// Minimize the current window at the platform level.
    pub fn minimize_window(&self) {
        self.platform_window.minimize();
    }

    /// Updates the window's title at the platform level.
    pub fn set_window_title(&mut self, title: &str) {
        self.platform_window.set_title(title);
    }

    /// Toggle full screen status on the current window at the platform level.
    pub fn toggle_fullscreen(&self) {
        self.platform_window.toggle_fullscreen();
    }

    /// Returns the current context stack.
    pub fn context_stack(&self) -> Vec<KeyContext> {
        let node_id = self.focus_node_id_in_rendered_frame(self.focus);
        let dispatch_tree = &self.rendered_frame.dispatch_tree;
        dispatch_tree
            .dispatch_path(node_id)
            .iter()
            .filter_map(move |&node_id| dispatch_tree.node(node_id).context.clone())
            .collect()
    }

    /// Returns all available actions for the focused element.
    pub fn available_actions(&self, cx: &App) -> Vec<Box<dyn Action>> {
        let node_id = self.focus_node_id_in_rendered_frame(self.focus);
        let mut actions = self.rendered_frame.dispatch_tree.available_actions(node_id);
        for action_type in cx.global_action_listeners.keys() {
            if let Err(ix) = actions.binary_search_by_key(action_type, |a| a.as_any().type_id()) {
                let action = cx.actions.build_action_type(action_type).ok();
                if let Some(action) = action {
                    actions.insert(ix, action);
                }
            }
        }
        actions
    }

    /// Returns key bindings that invoke an action on the currently focused element. Bindings are
    /// returned in the order they were added. For display, the last binding should take precedence.
    pub fn bindings_for_action(&self, action: &dyn Action) -> Vec<KeyBinding> {
        self.rendered_frame
            .dispatch_tree
            .bindings_for_action(action, &self.rendered_frame.dispatch_tree.context_stack)
    }

    /// Returns the highest precedence key binding that invokes an action on the currently focused
    /// element. This is more efficient than getting the last result of `bindings_for_action`.
    pub fn highest_precedence_binding_for_action(&self, action: &dyn Action) -> Option<KeyBinding> {
        self.rendered_frame
            .dispatch_tree
            .highest_precedence_binding_for_action(
                action,
                &self.rendered_frame.dispatch_tree.context_stack,
            )
    }

    /// Register a callback that can interrupt the closing of the current window based the returned boolean.
    /// If the callback returns false, the window won't be closed.
    pub fn on_window_should_close(
        &self,
        cx: &App,
        f: impl Fn(&mut Window, &mut App) -> bool + 'static,
    ) {
        let mut cx = self.to_async(cx);
        self.platform_window.on_should_close(Box::new(move || {
            cx.update(|window, cx| f(window, cx)).unwrap_or(true)
        }))
    }

    /// Register an action listener on the window for the next frame. The type of action
    /// is determined by the first parameter of the given listener. When the next frame is rendered
    /// the listener will be cleared.
    ///
    /// This is a fairly low-level method, so prefer using action handlers on elements unless you have
    /// a specific need to register a global listener.
    pub fn on_action(
        &mut self,
        action_type: TypeId,
        listener: impl Fn(&dyn Any, DispatchPhase, &mut Window, &mut App) + 'static,
    ) {
        self.next_frame
            .dispatch_tree
            .on_action(action_type, Rc::new(listener));
    }

    /// Read information about the GPU backing this window.
    /// Currently returns None on Mac and Windows.
    pub fn gpu_specs(&self) -> Option<GpuSpecs> {
        self.platform_window.gpu_specs()
    }

    /// Register a listener for an accessibility action on a specific node.
    /// The listener will be called when a screen reader requests the given
    /// action on the node identified by `node_id`.
    ///
    /// Skaera's `docs/architecture.md` has an overview of accessibility.
    pub fn on_a11y_action(
        &mut self,
        node_id: accesskit::NodeId,
        action: accesskit::Action,
        listener: impl FnMut(Option<&accesskit::ActionData>, &mut Window, &mut App) + 'static,
    ) {
        self.a11y
            .add_action_listener(node_id, action, Box::new(listener));
    }

    pub(crate) fn handle_a11y_action(
        &mut self,
        mut request: accesskit::ActionRequest,
        cx: &mut App,
    ) {
        // A selection set in a field's text runs (`aria_text`) reaches its
        // listener as characters of the field's whole text.
        if let Some(accesskit::ActionData::SetTextSelection(selection)) = request.data.as_mut() {
            let field = request.target_node;
            for position in [&mut selection.anchor, &mut selection.focus] {
                if let Some(character) = a11y::text_position_character(field, position) {
                    *position = accesskit::TextPosition {
                        node: field,
                        character_index: character,
                    };
                }
            }
        }
        // Take each listener out while it's called, so it can borrow the
        // window mutably, and put it back after unless it drew a new frame.
        let places = self
            .a11y
            .action_listeners_for(request.target_node, request.action);
        if !places.is_empty() {
            let extra_data = request.data.as_ref();
            for place in places {
                let Some(mut listener) = self.a11y.take_action_listener(place) else {
                    continue;
                };
                let generation = self.frame_generation;
                let listeners_out = mem::replace(&mut self.listeners_out, true);
                listener(extra_data, self, cx);
                self.listeners_out = listeners_out;
                if self.frame_generation != generation {
                    return;
                }
                self.a11y.restore_action_listener(place, listener);
            }
            return;
        }

        // Fall back to built-in action handling.
        match request.action {
            accesskit::Action::Click => {
                if let Some(bounds) = self.a11y.node_bounds(request.target_node) {
                    let center = bounds.center();
                    let mouse_down = PlatformInput::MouseDown(crate::MouseDownEvent {
                        button: MouseButton::Left,
                        position: center,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                        first_mouse: false,
                    });
                    let mouse_up = PlatformInput::MouseUp(MouseUpEvent {
                        button: MouseButton::Left,
                        position: center,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    });
                    self.dispatch_event(mouse_down, cx);
                    self.dispatch_event(mouse_up, cx);
                }
            }
            accesskit::Action::Focus => {
                if let Some(focus_id) = self.a11y.focus_id(request.target_node)
                    && let Some(handle) = FocusHandle::for_id(focus_id, &cx.focus_handles)
                {
                    self.focus(&handle);
                }
            }
            accesskit::Action::Blur => {
                self.blur();
            }
            _ => {
                log::debug!(
                    "Unhandled a11y action: {:?} on {:?}",
                    request.action,
                    request.target_node
                );
            }
        }
    }

    /// Borrow the last painted scene for headless renderer tests.
    #[cfg(any(test, feature = "test-support"))]
    pub fn rendered_scene(&self) -> &crate::platform::Scene {
        &self.rendered_frame.scene
    }
}

// #[derive(Clone, Copy, Eq, PartialEq, Hash)]
slotmap::new_key_type! {
    /// A unique identifier for a window.
    pub struct WindowId;
}

impl WindowId {
    /// Converts this window ID to a `u64`.
    pub fn as_u64(&self) -> u64 {
        self.0.as_ffi()
    }
}

impl From<u64> for WindowId {
    fn from(value: u64) -> Self {
        WindowId(slotmap::KeyData::from_ffi(value))
    }
}

/// A handle to a window with a specific root view type.
/// Note that this does not keep the window alive on its own.
pub struct WindowHandle<V> {
    pub(crate) any_handle: AnyWindowHandle,
    state_type: PhantomData<fn(V) -> V>,
}

crate::util::derefs!([V] WindowHandle<V> => any_handle: AnyWindowHandle);

impl<V> Debug for WindowHandle<V> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WindowHandle")
            .field("any_handle", &self.any_handle.id.as_u64())
            .finish()
    }
}

impl<V: 'static + Render> WindowHandle<V> {
    /// Creates a new handle from a window ID.
    /// This does not check if the root type of the window is `V`.
    pub fn new(id: WindowId) -> Self {
        WindowHandle {
            any_handle: AnyWindowHandle {
                id,
                state_type: TypeId::of::<V>(),
            },
            state_type: PhantomData,
        }
    }

    /// Get the root view out of this window.
    ///
    /// This will fail if the window is closed or if the root view's type does not match `V`.
    #[cfg(any(test, feature = "test-support"))]
    pub fn root<C>(&self, cx: &mut C) -> Result<Entity<V>>
    where
        C: AppContext,
    {
        crate::Flatten::flatten(cx.update_window(self.any_handle, |root_view, _, _| {
            root_view
                .downcast::<V>()
                .map_err(|_| anyhow!("the type of the window's root view has changed"))
        }))
    }

    /// Updates the root view of this window.
    ///
    /// This will fail if the window has been closed or if the root view's type does not match
    pub fn update<C, R>(
        &self,
        cx: &mut C,
        update: impl FnOnce(&mut V, &mut Window, &mut Context<V>) -> R,
    ) -> Result<R>
    where
        C: AppContext,
    {
        cx.update_window(self.any_handle, |root_view, window, cx| {
            let view = root_view
                .downcast::<V>()
                .map_err(|_| anyhow!("the type of the window's root view has changed"))?;

            Ok(view.update(cx, |view, cx| update(view, window, cx)))
        })?
    }

    /// Read the root view out of this window.
    ///
    /// This will fail if the window is closed or if the root view's type does not match `V`.
    pub fn read<'a>(&self, cx: &'a App) -> Result<&'a V> {
        let x = cx
            .windows
            .get(self.id)
            .and_then(|window| {
                window
                    .as_deref()
                    .and_then(|window| window.root.clone())
                    .map(|root_view| root_view.downcast::<V>())
            })
            .context("window not found")?
            .map_err(|_| anyhow!("the type of the window's root view has changed"))?;

        Ok(x.read(cx))
    }

    /// Read the root view out of this window, with a callback
    ///
    /// This will fail if the window is closed or if the root view's type does not match `V`.
    pub fn read_with<C, R>(&self, cx: &C, read_with: impl FnOnce(&V, &App) -> R) -> Result<R>
    where
        C: AppContext,
    {
        cx.read_window(self, |root_view, cx| read_with(root_view.read(cx), cx))
    }

    /// Read the root view pointer off of this window.
    ///
    /// This will fail if the window is closed or if the root view's type does not match `V`.
    pub fn entity<C>(&self, cx: &C) -> Result<Entity<V>>
    where
        C: AppContext,
    {
        cx.read_window(self, |root_view, _cx| root_view)
    }

    /// Check if this window is 'active'.
    ///
    /// Will return `None` if the window is closed or currently
    /// borrowed.
    pub fn is_active(&self, cx: &mut App) -> Option<bool> {
        cx.update_window(self.any_handle, |_, window, _| window.is_window_active())
            .ok()
    }
}

impl<V> Copy for WindowHandle<V> {}

impl<V> Clone for WindowHandle<V> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<V> PartialEq for WindowHandle<V> {
    fn eq(&self, other: &Self) -> bool {
        self.any_handle == other.any_handle
    }
}

impl<V> Eq for WindowHandle<V> {}

impl<V> Hash for WindowHandle<V> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.any_handle.hash(state);
    }
}

impl<V: 'static> From<WindowHandle<V>> for AnyWindowHandle {
    fn from(val: WindowHandle<V>) -> Self {
        val.any_handle
    }
}

/// A handle to a window with any root view type, which can be downcast to a window with a specific root view type.
#[derive(Copy, Clone, PartialEq, Eq, Hash)]
pub struct AnyWindowHandle {
    pub(crate) id: WindowId,
    state_type: TypeId,
}

impl AnyWindowHandle {
    /// Get the ID of this window.
    pub fn window_id(&self) -> WindowId {
        self.id
    }

    /// Attempt to convert this handle to a window handle with a specific root view type.
    /// If the types do not match, this will return `None`.
    pub fn downcast<T: 'static>(&self) -> Option<WindowHandle<T>> {
        if TypeId::of::<T>() == self.state_type {
            Some(WindowHandle {
                any_handle: *self,
                state_type: PhantomData,
            })
        } else {
            None
        }
    }

    /// Updates the state of the root view of this window.
    ///
    /// This will fail if the window has been closed.
    pub fn update<C, R>(
        self,
        cx: &mut C,
        update: impl FnOnce(AnyView, &mut Window, &mut App) -> R,
    ) -> Result<R>
    where
        C: AppContext,
    {
        cx.update_window(self, update)
    }

    /// Read the state of the root view of this window.
    ///
    /// This will fail if the window has been closed.
    pub fn read<T, C, R>(self, cx: &C, read: impl FnOnce(Entity<T>, &App) -> R) -> Result<R>
    where
        C: AppContext,
        T: 'static,
    {
        let view = self
            .downcast::<T>()
            .context("the type of the window's root view has changed")?;

        cx.read_window(&view, read)
    }
}

impl HasWindowHandle for Window {
    fn window_handle(&self) -> Result<raw_window_handle::WindowHandle<'_>, HandleError> {
        self.platform_window.window_handle()
    }
}

impl HasDisplayHandle for Window {
    fn display_handle(
        &self,
    ) -> std::result::Result<raw_window_handle::DisplayHandle<'_>, HandleError> {
        self.platform_window.display_handle()
    }
}

/// An identifier for an [`Element`].
///
/// Can be constructed with a string, a number, or both, as well
/// as other internal representations.
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub enum ElementId {
    /// The ID of a View element
    View(EntityId),
    /// An integer ID.
    Integer(u64),
    /// A string based ID.
    Name(SharedString),
    /// An ID that's equated with a focus handle.
    FocusHandle(FocusId),
    /// A combination of a name and an integer.
    NamedInteger(SharedString, u64),
    /// A path.
    Path(Arc<std::path::Path>),
    /// A code location.
    CodeLocation(core::panic::Location<'static>),
    /// A labeled child of an element.
    NamedChild(Box<ElementId>, SharedString),
}

impl ElementId {
    /// Constructs an `ElementId::NamedInteger` from a name and `usize`.
    pub fn named_usize(name: impl Into<SharedString>, integer: usize) -> ElementId {
        Self::NamedInteger(name.into(), integer as u64)
    }
}

impl Display for ElementId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ElementId::View(entity_id) => write!(f, "view-{}", entity_id)?,
            ElementId::Integer(ix) => write!(f, "{}", ix)?,
            ElementId::Name(name) => write!(f, "{}", name)?,
            ElementId::FocusHandle(_) => write!(f, "FocusHandle")?,
            ElementId::NamedInteger(s, i) => write!(f, "{}-{}", s, i)?,
            ElementId::Path(path) => write!(f, "{}", path.display())?,
            ElementId::CodeLocation(location) => write!(f, "{}", location)?,
            ElementId::NamedChild(id, name) => write!(f, "{}-{}", id, name)?,
        }

        Ok(())
    }
}

impl TryInto<SharedString> for ElementId {
    type Error = anyhow::Error;

    fn try_into(self) -> anyhow::Result<SharedString> {
        if let ElementId::Name(name) = self {
            Ok(name)
        } else {
            anyhow::bail!("element id is not string")
        }
    }
}

impl From<usize> for ElementId {
    fn from(id: usize) -> Self {
        ElementId::Integer(id as u64)
    }
}

impl From<i32> for ElementId {
    fn from(id: i32) -> Self {
        Self::Integer(id as u64)
    }
}

impl From<SharedString> for ElementId {
    fn from(name: SharedString) -> Self {
        ElementId::Name(name)
    }
}

impl From<Arc<std::path::Path>> for ElementId {
    fn from(path: Arc<std::path::Path>) -> Self {
        ElementId::Path(path)
    }
}

impl From<&'static str> for ElementId {
    fn from(name: &'static str) -> Self {
        ElementId::Name(name.into())
    }
}

impl<'a> From<&'a FocusHandle> for ElementId {
    fn from(handle: &'a FocusHandle) -> Self {
        ElementId::FocusHandle(handle.id)
    }
}

impl From<(&'static str, EntityId)> for ElementId {
    fn from((name, id): (&'static str, EntityId)) -> Self {
        ElementId::NamedInteger(name.into(), id.as_u64())
    }
}

impl From<(&'static str, usize)> for ElementId {
    fn from((name, id): (&'static str, usize)) -> Self {
        ElementId::NamedInteger(name.into(), id as u64)
    }
}

impl From<(SharedString, usize)> for ElementId {
    fn from((name, id): (SharedString, usize)) -> Self {
        ElementId::NamedInteger(name, id as u64)
    }
}

impl From<(&'static str, u64)> for ElementId {
    fn from((name, id): (&'static str, u64)) -> Self {
        ElementId::NamedInteger(name.into(), id)
    }
}

impl From<(&'static str, u32)> for ElementId {
    fn from((name, id): (&'static str, u32)) -> Self {
        ElementId::NamedInteger(name.into(), id.into())
    }
}

impl<T: Into<SharedString>> From<(ElementId, T)> for ElementId {
    fn from((id, name): (ElementId, T)) -> Self {
        ElementId::NamedChild(Box::new(id), name.into())
    }
}

impl From<&'static core::panic::Location<'static>> for ElementId {
    fn from(location: &'static core::panic::Location<'static>) -> Self {
        ElementId::CodeLocation(*location)
    }
}

/// A rectangle to be rendered in the window at the given position and size.
/// Passed as an argument [`Window::paint_quad`].
#[derive(Clone)]
pub struct PaintQuad {
    /// The bounds of the quad within the window.
    pub bounds: Bounds<Pixels>,
    /// The radii of the quad's corners.
    pub corner_radii: Corners<Pixels>,
    /// The background color of the quad.
    pub background: Background,
    /// The widths of the quad's borders.
    pub border_widths: Edges<Pixels>,
    /// The color of the quad's borders.
    pub border_color: Hsla,
    /// The style of the quad's borders.
    pub border_style: BorderStyle,
}

impl BoxShadow {
    /// As it's drawn under a box at `bounds`, clipped by nothing. `snapped`,
    /// it's on the whole pixels that box is on.
    fn scaled(
        &self,
        bounds: Bounds<Pixels>,
        corner_radii: Corners<Pixels>,
        scale_factor: f32,
        snapped: bool,
        opacity: f32,
    ) -> Shadow {
        let place = |bounds: Bounds<Pixels>| match snapped {
            true => snap_to_pixels(bounds.scale(scale_factor)),
            false => bounds.scale(scale_factor),
        };
        Shadow {
            order: 0,
            blur_radius: self.blur_radius.scale(scale_factor),
            bounds: place((bounds + self.offset).dilate(self.spread_radius)),
            content_mask: ContentMask::default(),
            corner_radii: corner_radii.scale(scale_factor),
            color: self.color.opacity(opacity),
            element_bounds: place(bounds),
        }
    }
}

impl PaintQuad {
    /// In device pixels, `opacity` as opaque, clipped by nothing yet.
    /// `snapped`, a box's edges sit on whole ones, as browsers snap
    /// backgrounds and borders: the layout isn't rounded, so a box whose
    /// width came from its text started a fraction into a pixel, one side
    /// soft and the other sharp. Zoomed, it's mid-animation and moves
    /// smoothly instead.
    fn scaled(self, scale_factor: f32, snapped: bool, opacity: f32) -> Quad {
        let mut bounds = self.bounds.scale(scale_factor);
        if snapped {
            bounds = snap_to_pixels(bounds);
        }
        Quad {
            order: 0,
            bounds,
            content_mask: ContentMask::default(),
            background: self.background.opacity(opacity),
            border_color: self.border_color.opacity(opacity),
            corner_radii: self.corner_radii.scale(scale_factor),
            border_widths: self.border_widths.scale(scale_factor),
            border_style: self.border_style,
        }
    }

    /// Sets the corner radii of the quad.
    pub fn corner_radii(self, corner_radii: impl Into<Corners<Pixels>>) -> Self {
        PaintQuad {
            corner_radii: corner_radii.into(),
            ..self
        }
    }

    /// Sets the border widths of the quad.
    pub fn border_widths(self, border_widths: impl Into<Edges<Pixels>>) -> Self {
        PaintQuad {
            border_widths: border_widths.into(),
            ..self
        }
    }

    /// Sets the border color of the quad.
    pub fn border_color(self, border_color: impl Into<Hsla>) -> Self {
        PaintQuad {
            border_color: border_color.into(),
            ..self
        }
    }

    /// Sets the background color of the quad.
    pub fn background(self, background: impl Into<Background>) -> Self {
        PaintQuad {
            background: background.into(),
            ..self
        }
    }
}

/// Creates a quad with the given parameters.
pub fn quad(
    bounds: Bounds<Pixels>,
    corner_radii: impl Into<Corners<Pixels>>,
    background: impl Into<Background>,
    border_widths: impl Into<Edges<Pixels>>,
    border_color: impl Into<Hsla>,
    border_style: BorderStyle,
) -> PaintQuad {
    PaintQuad {
        bounds,
        corner_radii: corner_radii.into(),
        background: background.into(),
        border_widths: border_widths.into(),
        border_color: border_color.into(),
        border_style,
    }
}

/// Creates a filled quad with the given bounds and background color.
pub fn fill(bounds: impl Into<Bounds<Pixels>>, background: impl Into<Background>) -> PaintQuad {
    PaintQuad {
        bounds: bounds.into(),
        corner_radii: (0.).into(),
        background: background.into(),
        border_widths: (0.).into(),
        border_color: transparent_black(),
        border_style: BorderStyle::default(),
    }
}

/// Creates a rectangle outline with the given bounds, border color, and a 1px border width
pub fn outline(
    bounds: impl Into<Bounds<Pixels>>,
    border_color: impl Into<Hsla>,
    border_style: BorderStyle,
) -> PaintQuad {
    PaintQuad {
        bounds: bounds.into(),
        corner_radii: (0.).into(),
        background: transparent_black().into(),
        border_widths: (1.).into(),
        border_color: border_color.into(),
        border_style,
    }
}

/// A glyph's coverage mask, `width` by `height`, padded by `pad` on every
/// side and blurred by a Gaussian of standard deviation `sigma` (in two
/// passes, across then down): the shape a text shadow draws. Returns the
/// blurred mask and its size.
fn blur_coverage(
    coverage: &[u8],
    width: usize,
    height: usize,
    sigma: f32,
    pad: usize,
) -> (Vec<u8>, usize, usize) {
    let (w, h) = (width + 2 * pad, height + 2 * pad);
    let mut image = vec![0f32; w * h];
    for y in 0..height {
        for x in 0..width {
            image[(y + pad) * w + x + pad] = coverage[y * width + x] as f32;
        }
    }
    if sigma > 0.05 {
        let radius = (sigma * 3.).ceil() as isize;
        let kernel: Vec<f32> = (-radius..=radius)
            .map(|i| (-((i * i) as f32) / (2. * sigma * sigma)).exp())
            .collect();
        let total: f32 = kernel.iter().sum();
        let kernel: Vec<f32> = kernel.iter().map(|k| k / total).collect();
        let mut pass = vec![0f32; w * h];
        for y in 0..h {
            for x in 0..w {
                let mut sum = 0.;
                for (k, weight) in kernel.iter().enumerate() {
                    let sx = x as isize + k as isize - radius;
                    if sx >= 0 && (sx as usize) < w {
                        sum += image[y * w + sx as usize] * weight;
                    }
                }
                pass[y * w + x] = sum;
            }
        }
        for y in 0..h {
            for x in 0..w {
                let mut sum = 0.;
                for (k, weight) in kernel.iter().enumerate() {
                    let sy = y as isize + k as isize - radius;
                    if sy >= 0 && (sy as usize) < h {
                        sum += pass[sy as usize * w + x] * weight;
                    }
                }
                image[y * w + x] = sum;
            }
        }
    }
    (
        image.iter().map(|v| v.round().clamp(0., 255.) as u8).collect(),
        w,
        h,
    )
}

#[cfg(test)]
mod text_shadow_tests {
    use super::blur_coverage;

    #[test]
    fn a_blurred_glyph_spreads_into_its_padding_and_keeps_its_weight() {
        // A 2 x 2 solid square, padded by 3 and blurred by 1.
        let (blurred, w, h) = blur_coverage(&[255; 4], 2, 2, 1., 3);
        assert_eq!((w, h), (8, 8));
        // It reaches into the padding, and is weakest at the corners.
        assert!(blurred[w + 3] > 0);
        assert!(blurred[0] < blurred[3 * w + 3]);
        // Blurring moves coverage around without adding or losing much.
        let total: u32 = blurred.iter().map(|&v| v as u32).sum();
        assert!((total as i32 - 4 * 255).abs() < 40, "{total}");
    }

    #[test]
    fn a_picture_that_ends_with_its_clip_keeps_the_clips_corners() {
        use crate::{Bounds, ContentMask, Corners, Pixels, Point, point, px, size};
        // A picture growing with the rounded box it fills, in each frame: the
        // box is worked out outright, the picture scaled about its centre.
        let own = Bounds::new(point(px(113.5), px(57.)), size(px(640.), px(220.)));
        for step in 0..240 {
            let t = step as f32 / 240.;
            let scale = 0.61 + 0.39 * t;
            let centre = point(px(301.3 + 132.2 * t), px(612.7 - 445.7 * t));
            let half = own.size.map(|side| side * scale / 2.);
            let origin = point(centre.x - half.width, centre.y - half.height);
            let clip = Bounds::new(origin, own.size.map(|side| side * scale));
            let clip = ContentMask::rounded(clip, Corners::all(px(12. + 8. * t))).scale(2.);
            let moved = own.center() * (1. - scale) + (centre - own.center());
            let at = |along: Point<Pixels>| point(along.x * scale, along.y * scale) + moved;
            let picture = Bounds::from_corners(at(own.origin), at(own.bottom_right()));
            let drawn = ContentMask::new(picture).scale(2.).intersect(&clip);
            assert_eq!(drawn.corner_radii, clip.corner_radii, "at {t}");
        }
    }

    #[test]
    fn intersected_masks_keep_the_rounded_corners_they_share() {
        use crate::{Bounds, ContentMask, Corners, point, px, size};
        let rounded = |x: f32, y: f32, w: f32, h: f32, r: f32| {
            ContentMask::rounded(
                Bounds::new(point(px(x), px(y)), size(px(w), px(h))),
                Corners::all(px(r)),
            )
        };
        // A scroll area below a header, in a rounded page: it's the page's
        // shape, clipped to the scroll area, so its bottom corners are the
        // page's and its top ones, cut well past the page's curve, square.
        let page = rounded(0., 0., 400., 300., 12.);
        let scroll = ContentMask::new(Bounds::new(point(px(0.), px(40.)), size(px(400.), px(260.))));
        let mask = page.intersect(&scroll);
        assert_eq!(mask.bounds, scroll.bounds);
        assert_eq!(mask.corner_bounds, page.corner_bounds);
        assert_eq!(mask.corner_radii, Corners::all(px(12.)));
        // Nested inside, a rounded child keeps its own corners.
        let child = rounded(20., 60., 100., 100., 8.);
        assert_eq!(mask.intersect(&child).corner_radii, Corners::all(px(8.)));
        // Sharing a corner, the larger rounding wins.
        let corner = rounded(200., 150., 200., 150., 20.);
        assert_eq!(page.intersect(&corner).corner_radii.bottom_right, px(20.));
        assert_eq!(page.intersect(&corner).corner_radii.top_left, px(20.));
    }

    #[test]
    fn corners_just_cut_off_keep_their_curve() {
        use crate::{Bounds, ContentMask, Corners, point, px, size};
        // A card scrolled 2 points under a list's top edge: most of each
        // top corner's 12-point curve still shows, so they stay round, on
        // the card's own shape.
        let list = ContentMask::new(Bounds::new(point(px(0.), px(70.)), size(px(1000.), px(700.))));
        let card = ContentMask::rounded(
            Bounds::new(point(px(50.), px(68.)), size(px(900.), px(300.))),
            Corners::all(px(12.)),
        );
        for mask in [list.intersect(&card), card.intersect(&list)] {
            assert_eq!(mask.bounds.top(), px(70.));
            assert_eq!(mask.corner_radii, Corners::all(px(12.)));
            assert_eq!(mask.corner_bounds, card.corner_bounds);
        }
    }

    #[test]
    fn a_shape_cut_twice_isnt_rounded_at_the_cut() {
        use crate::{Bounds, ContentMask, Corners, point, px, size};
        let page = |x: f32, w: f32, r: f32| {
            ContentMask::rounded(
                Bounds::new(point(px(x), px(0.)), size(px(w), px(300.))),
                Corners::all(px(r)),
            )
        };
        // A rounded window, cut at x 100 by a page sliding over it, and in
        // it the page underneath, drifting, 20 to the left: what shows is
        // square at the cut, its curve still off at the window's edge.
        let window = page(0., 400., 12.);
        let shown = window.intersect(&page(0., 100., 0.)).intersect(&page(-20., 400., 12.));
        assert_eq!(shown.bounds.right(), px(100.));
        assert_eq!(shown.corner_bounds.right(), px(400.));
        // And its left corners stay the window's.
        assert_eq!(shown.corner_bounds.left(), px(0.));
        assert_eq!(shown.corner_radii.bottom_left, px(12.));
    }

    #[test]
    fn an_element_cut_across_keeps_its_corners_radius() {
        use crate::{Bounds, ContentMask, Corners, point, px, size};
        // A list ending at y 300, and a rounded cover from y 290, so only
        // 10 of its 240 show: its corners stay 12, round on the cover's own
        // shape, not squeezed to the 10 that show; the bottom ones, cut off
        // far past their curve, show nothing of it.
        let list = ContentMask::new(Bounds::new(point(px(0.), px(0.)), size(px(400.), px(300.))));
        let cover = ContentMask::rounded(
            Bounds::new(point(px(20.), px(290.)), size(px(180.), px(240.))),
            Corners::all(px(12.)),
        );
        for mask in [list.intersect(&cover), cover.intersect(&list)] {
            assert_eq!(mask.bounds.size.height, px(10.));
            assert_eq!(mask.corner_radii, Corners::all(px(12.)));
            assert_eq!(mask.corner_bounds, cover.corner_bounds);
        }
    }
}

#[cfg(test)]
mod pointer_tests {
    use crate::{
        self as skaera, Context, InteractiveElement, IntoElement, Modifiers, MouseExitEvent,
        MouseMoveEvent, ParentElement, Render, StatefulInteractiveElement, Styled, TestAppContext,
        Window, div, point, px,
    };
    use std::{cell::RefCell, rc::Rc};

    /// A box that says when the pointer comes and goes.
    struct Watched(Rc<RefCell<Vec<bool>>>);

    impl Render for Watched {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let heard = self.0.clone();
            div().size_full().child(
                div()
                    .id("watched")
                    .debug_selector(|| "watched".into())
                    .size(px(100.))
                    .on_hover(move |hovered, _, _| heard.borrow_mut().push(*hovered)),
            )
        }
    }

    #[skaera::test]
    fn the_pointer_leaving_the_window_leaves_what_it_was_over(cx: &mut TestAppContext) {
        let heard = Rc::new(RefCell::new(Vec::new()));
        let (_, cx) = cx.add_window_view(|_, _| Watched(heard.clone()));
        cx.run_until_parked();
        let at = point(px(50.), px(50.));
        cx.simulate_mouse_move(at, None, Modifiers::default());
        assert_eq!(*heard.borrow(), [true]);
        cx.simulate_event(MouseExitEvent {
            position: at,
            ..Default::default()
        });
        assert_eq!(*heard.borrow(), [true, false], "left with the window");
        // Nothing is under the pointer where it last was, drawn again.
        cx.update(|window, _| {
            assert!(window.mouse_hit_test.ids.is_empty());
            window.refresh();
        });
        cx.run_until_parked();
        cx.update(|window, _| assert!(window.mouse_hit_test.ids.is_empty()));
        // Back in, it's over the box again.
        cx.simulate_event(MouseMoveEvent {
            position: at,
            ..Default::default()
        });
        assert_eq!(*heard.borrow(), [true, false, true]);
    }

    /// Two rows that touch.
    struct Rows(Rc<RefCell<Vec<(usize, bool)>>>);

    impl Render for Rows {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().children((0..2).map(|row| {
                let heard = self.0.clone();
                div()
                    .id(row)
                    .size(px(100.))
                    .on_hover(move |hovered, _, _| heard.borrow_mut().push((row, *hovered)))
            }))
        }
    }

    #[skaera::test]
    fn the_line_between_two_rows_is_one_of_theirs(cx: &mut TestAppContext) {
        let heard = Rc::new(RefCell::new(Vec::new()));
        let (_, cx) = cx.add_window_view(|_, _| Rows(heard.clone()));
        cx.run_until_parked();
        cx.simulate_mouse_move(point(px(50.), px(100.)), None, Modifiers::default());
        assert_eq!(*heard.borrow(), [(1, true)]);
        cx.simulate_mouse_move(point(px(50.), px(200.)), None, Modifiers::default());
        assert_eq!(*heard.borrow(), [(1, true), (1, false)], "past the last");
    }

    struct Scrolls([crate::ScrollHandle; 2]);

    impl skaera::Render for Scrolls {
        fn render(
            &mut self,
            _: &mut skaera::Window,
            _: &mut skaera::Context<Self>,
        ) -> impl skaera::IntoElement {
            let [page, strip] = &self.0;
            let page = div().id("page").size(px(100.)).overflow_y_scroll().track_scroll(page);
            let strip = div().id("strip").size(px(100.)).overflow_x_scroll().track_scroll(strip);
            div()
                .child(page.child(div().size(px(400.))))
                .child(strip.child(div().size(px(400.))))
        }
    }

    /// Only a mouse's wheel, which has one way to go, scrolls the other way.
    #[skaera::test]
    fn a_swipe_scrolls_only_the_way_it_goes(cx: &mut TestAppContext) {
        use crate::{ScrollDelta, ScrollWheelEvent, TouchHold, TouchHoldEvent, TouchPhase};
        let handles = [crate::ScrollHandle::new(), crate::ScrollHandle::new()];
        let [page, strip] = handles.clone();
        let (_, cx) = cx.add_window_view(|_, _| Scrolls(handles));
        cx.run_until_parked();
        let swipe = |cx: &mut skaera::VisualTestContext, y, x_by, y_by| {
            cx.simulate_event(ScrollWheelEvent {
                position: point(px(50.), px(y)),
                delta: ScrollDelta::Pixels(point(px(x_by), px(y_by))),
                modifiers: Modifiers::default(),
                touch_phase: TouchPhase::Moved,
            });
        };
        swipe(cx, 50., -20., 0.);
        assert_eq!(page.offset(), point(px(0.), px(0.)));
        swipe(cx, 50., 0., -20.);
        assert_eq!(page.offset(), point(px(0.), px(-20.)));
        // A touchpad has always scrolled a strip either way.
        swipe(cx, 150., 0., -20.);
        assert_eq!(strip.offset(), point(px(-20.), px(0.)));
        cx.simulate_event(TouchHoldEvent {
            position: point(px(50.), px(150.)),
            phase: TouchHold::Touched,
        });
        swipe(cx, 150., 0., -20.);
        assert_eq!(strip.offset(), point(px(-20.), px(0.)));
        swipe(cx, 150., -20., 0.);
        assert_eq!(strip.offset(), point(px(-40.), px(0.)));
    }

    /// From when a finger lands, through its scrolling and lifting, until a mouse moves.
    #[skaera::test]
    fn a_finger_is_what_was_used_last_until_a_mouse_moves(cx: &mut TestAppContext) {
        use crate::platform::touch::{Gesture, give};
        let (_, cx) = cx.add_window_view(|_, _| Rows(Rc::default()));
        let position = point(px(50.), px(50.));
        let touched = |cx: &mut skaera::VisualTestContext| cx.update(|window, _| window.touched());
        let finger = |cx: &mut skaera::VisualTestContext, gesture| {
            cx.update(|window, cx| {
                let cell = RefCell::new((window, cx));
                give(gesture, Modifiers::default(), |input| {
                    let (window, cx) = &mut *cell.borrow_mut();
                    window.dispatch_event(input, cx)
                });
            });
        };
        cx.simulate_mouse_move(position, None, Modifiers::default());
        assert!(!touched(cx));
        let delta = point(px(0.), px(-9.));
        for gesture in [
            Gesture::Touch { position },
            Gesture::Click { position, count: 1 },
            Gesture::Touch { position },
            Gesture::Rest { position },
            Gesture::Scroll { position, delta },
            Gesture::Lift { position },
        ] {
            finger(cx, gesture);
            assert!(touched(cx), "{gesture:?}");
        }
        cx.simulate_mouse_move(position, None, Modifiers::default());
        assert!(!touched(cx));
    }
}

#[cfg(test)]
mod inert_tests {
    use crate::{
        self as skaera, AnyElement, App, Bounds, Context, Element, ElementId, GlobalElementId,
        InteractiveElement, IntoElement, LayoutId, Modifiers, ParentElement, Pixels, Render,
        StatefulInteractiveElement, Styled, TestAppContext, Window, div, px,
    };
    use std::{cell::Cell, rc::Rc};

    /// Its child drawn inert while `inert` says.
    struct Inert(AnyElement, bool);

    impl IntoElement for Inert {
        type Element = Self;
        fn into_element(self) -> Self {
            self
        }
    }

    impl Element for Inert {
        type RequestLayoutState = ();
        type PrepaintState = ();
        fn id(&self) -> Option<ElementId> {
            None
        }
        fn request_layout(
            &mut self,
            _: Option<&GlobalElementId>,
            window: &mut Window,
            cx: &mut App,
        ) -> (LayoutId, ()) {
            (self.0.request_layout(window, cx), ())
        }
        fn prepaint(
            &mut self,
            _: Option<&GlobalElementId>,
            _: Bounds<Pixels>,
            _: &mut (),
            window: &mut Window,
            cx: &mut App,
        ) {
            let child = &mut self.0;
            window.with_inert(self.1, |window| child.prepaint(window, cx));
        }
        fn paint(
            &mut self,
            _: Option<&GlobalElementId>,
            _: Bounds<Pixels>,
            _: &mut (),
            _: &mut (),
            window: &mut Window,
            cx: &mut App,
        ) {
            let child = &mut self.0;
            window.with_inert(self.1, |window| child.paint(window, cx));
        }
    }

    struct Button {
        inert: bool,
        clicks: Rc<Cell<u32>>,
    }

    impl Render for Button {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let clicks = self.clicks.clone();
            div().size_full().child(Inert(
                div()
                    .id("button")
                    .debug_selector(|| "button".into())
                    .size(px(40.))
                    .on_click(move |_, _, _| clicks.set(clicks.get() + 1))
                    .into_any_element(),
                self.inert,
            ))
        }
    }

    #[skaera::test]
    fn inert_controls_take_no_clicks(cx: &mut TestAppContext) {
        let clicks = Rc::new(Cell::new(0));
        let (view, cx) = cx.add_window_view(|_, _| Button {
            inert: false,
            clicks: clicks.clone(),
        });
        cx.run_until_parked();
        let at = cx.debug_bounds("button").unwrap().center();
        cx.simulate_click(at, Modifiers::default());
        assert_eq!(clicks.get(), 1);

        view.update(cx, |view, cx| {
            view.inert = true;
            cx.notify();
        });
        cx.run_until_parked();
        // Still drawn where it was, but a click goes through it.
        assert!(cx.debug_bounds("button").is_some());
        cx.simulate_click(at, Modifiers::default());
        assert_eq!(clicks.get(), 1);
    }
}

#[cfg(test)]
mod display_colour_tests {
    use crate::{
        self as skaera, Context, DisplayColour, HdrFrame, HdrFrames, ImageColorSpace,
        IntoElement, ParentElement, Render, RenderImage, Styled, TestAppContext, Window, div, img,
        px,
    };
    use smallvec::SmallVec;
    use std::{cell::Cell, rc::Rc, sync::Arc};

    const HDR: DisplayColour = DisplayColour {
        hdr: true,
        reference_white: 203.0,
        min_luminance: 0.005,
        max_luminance: 1000.0,
    };

    /// A 2 × 2 HDR picture with a highlight 4 times reference white.
    fn hdr_picture() -> Arc<RenderImage> {
        let sdr = image::Frame::new(image::RgbaImage::from_pixel(2, 2, image::Rgba([255; 4])));
        let pixels = [4.0_f32, 4.0, 4.0, 1.0]
            .iter()
            .cycle()
            .take(16)
            .map(|v| skaera_decode::f16::from_f32(*v))
            .collect();
        Arc::new(RenderImage::decoded(
            SmallVec::from_elem(sdr, 1),
            1.0,
            ImageColorSpace::Pq,
            Some(HdrFrames {
                frames: SmallVec::from_elem(
                    HdrFrame {
                        width: 2,
                        height: 2,
                        pixels,
                    },
                    1,
                ),
                peak: 4.0,
            }),
        ))
    }

    struct Picture {
        image: Arc<RenderImage>,
        _subscription: skaera::Subscription,
    }

    impl Render for Picture {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().child(img(self.image.clone()).size(px(20.)))
        }
    }

    #[skaera::test]
    fn a_window_says_its_displays_refresh_rate(cx: &mut TestAppContext) {
        let (_, cx) = cx.add_window_view(|_, _| skaera::Empty);
        // The test display's, as a Wayland output's current mode gives it.
        assert_eq!(cx.update(|window, _| window.refresh_rate()), Some(60.));
    }

    #[skaera::test]
    fn hdr_pictures_draw_their_hdr_frames_on_an_hdr_display(cx: &mut TestAppContext) {
        let changes = Rc::new(Cell::new(0));
        let (_, cx) = cx.add_window_view(|window, cx| {
            let changes = changes.clone();
            let subscription = cx.observe_display_colour(window, move |_, _, _| {
                changes.set(changes.get() + 1);
            });
            Picture {
                image: hdr_picture(),
                _subscription: subscription,
            }
        });
        cx.run_until_parked();
        let peaks = |cx: &mut skaera::VisualTestContext| {
            cx.update(|window, _| {
                window
                    .rendered_frame
                    .scene
                    .polychrome_sprites
                    .iter()
                    .map(|sprite| sprite.hdr_peak)
                    .collect::<Vec<_>>()
            })
        };
        // SDR: the picture's 8-bit, tone-mapped frame, marked as an HDR
        // picture's.
        assert_eq!(cx.update(|window, _| window.display_colour()), DisplayColour::SDR);
        assert_eq!(peaks(cx), [-4.0]);
        assert!(cx.update(|window, _| window.rendered_frame.scene.shows_hdr_pictures()));

        // The window moves to an HDR display: observers hear of it once,
        // and the picture draws its HDR frame, with its peak.
        cx.simulate_display_colour(HDR);
        assert_eq!(changes.get(), 1);
        let colour = cx.update(|window, _| window.display_colour());
        assert!(colour.hdr && (colour.headroom() - 4.926).abs() < 0.01, "{colour:?}");
        assert_eq!(peaks(cx), [4.0]);

        // The same again isn't a change; back to SDR is.
        cx.simulate_display_colour(HDR);
        assert_eq!(changes.get(), 1);
        cx.simulate_display_colour(DisplayColour::SDR);
        assert_eq!(changes.get(), 2);
        assert_eq!(peaks(cx), [-4.0]);
    }

    #[skaera::test]
    fn sdr_pictures_never_draw_as_hdr(cx: &mut TestAppContext) {
        let (_, cx) = cx.add_window_view(|window, cx| Picture {
            image: Arc::new(RenderImage::new([image::Frame::new(
                image::RgbaImage::from_pixel(2, 2, image::Rgba([255; 4])),
            )])),
            _subscription: cx.observe_display_colour(window, |_, _, _| {}),
        });
        cx.simulate_display_colour(HDR);
        let peaks: Vec<f32> = cx.update(|window, _| {
            window
                .rendered_frame
                .scene
                .polychrome_sprites
                .iter()
                .map(|sprite| sprite.hdr_peak)
                .collect()
        });
        assert_eq!(peaks, [0.0]);
        assert!(!cx.update(|window, _| window.rendered_frame.scene.shows_hdr_pictures()));
    }
}

/// How far short of a half or a whole pixel still counts as there: more than
/// the error in a sum of layout offsets, less than anybody could see.
const PIXEL_SLACK: f32 = 0.01;

/// The whole device pixel nearest `at`, a half going up. Centred things sit
/// on halves, and moving, the error in adding up where they are put them now
/// a hair under, now over: rounded as is, text and icons flickered a pixel
/// against each other in a page sliding slowly.
fn nearest_pixel(at: f32) -> f32 {
    (at + 0.5 + PIXEL_SLACK).floor()
}

/// `bounds`, in device pixels, with each edge on the nearest whole pixel.
/// Something there but less than a pixel across keeps one pixel, so a
/// hairline never vanishes.
fn snap_to_pixels(bounds: Bounds<ScaledPixels>) -> Bounds<ScaledPixels> {
    let edges = |start: f32, length: f32| {
        let from = nearest_pixel(start);
        let to = nearest_pixel(start + length);
        let to = if length > 0. && to <= from { from + 1. } else { to };
        (from, to - from)
    };
    let (x, width) = edges(bounds.origin.x.0, bounds.size.width.0);
    let (y, height) = edges(bounds.origin.y.0, bounds.size.height.0);
    Bounds {
        origin: point(ScaledPixels(x), ScaledPixels(y)),
        size: size(ScaledPixels(width), ScaledPixels(height)),
    }
}

#[cfg(test)]
mod fade_tests {
    use super::faded_strips;

    #[test]
    fn text_fades_evenly_to_nothing_at_the_edges_that_fade() {
        let zone = (0., 100.);
        // Clear of them, it's one whole piece.
        assert_eq!(faded_strips((30., 60.), zone, (20., 20.), 2.)[..], [(30., 60., 1.)]);
        assert_eq!(faded_strips((-5., 60.), zone, (0., 20.), 2.)[..], [(-5., 60., 1.)]);
        // Over both, every place once, and more opaque the further in.
        let parts = faded_strips((-10., 110.), zone, (20., 20.), 2.);
        let mut parts = parts.to_vec();
        parts.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert_eq!((parts[0].0, parts[parts.len() - 1].1), (0., 100.));
        assert!(parts.windows(2).all(|two| two[0].1 == two[1].0), "{parts:?}");
        let middle = parts.iter().position(|part| part.2 == 1.).unwrap();
        assert_eq!((parts[middle].0, parts[middle].1), (20., 80.));
        assert!(parts[..=middle].is_sorted_by(|a, b| a.2 < b.2), "{parts:?}");
        assert!(parts[middle..].is_sorted_by(|a, b| a.2 > b.2), "{parts:?}");
        // Past an edge that fades there's nothing.
        assert!(faded_strips((120., 130.), zone, (0., 20.), 2.).is_empty());
    }
}
