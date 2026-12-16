//! Accessibility support, provided by [AccessKit][accesskit].
//!
//! Skaera's `docs/architecture.md` has an overview for apps.
//!
//! ## Architecture
//!
//! ```text
//!                              ┌────────────────────────────────┐   ┌─────────────────────┐
//!                           ┌─▶│ AccessKit Adapter (MacOS)      │◀─▶│ MacOS System APIs   │
//!                           │  └────────────────────────────────┘   └─────────────────────┘
//!                           │
//! ┌──────┐   ┌───────────┐  │  ┌────────────────────────────────┐   ┌─────────────────────┐
//! │Skaera│◀─▶│ AccessKit │◀─┼─▶│ AccessKit Adapter (Windows)    │◀─▶│ Windows System APIs │
//! └──────┘   └───────────┘  │  └────────────────────────────────┘   └─────────────────────┘
//!                           │
//!                           │  ┌────────────────────────────────┐   ┌─────────────────────┐
//!                           └─▶│ AccessKit Adapter (Linux)      │◀─▶│ dbus                │
//!                              └────────────────────────────────┘   └─────────────────────┘
//! ```
//!
//! In order for Skaera apps to be usable for people using assistive technology,
//! we must do a few things:
//! - Inform the system when the UI changes meaningfully. This includes:
//!   - Reporting new/removed/changed UI elements
//!   - *Not* reporting irrelevant UI changes, e.g. an invisible `div()` being
//!     added.
//!   - Reporting the appearance and capabilities of each UI element. For example:
//!     - What does this piece of text say?
//!     - How far along is this progress bar?
//!     - Can this node be focused?
//!     - Can this node have a value directly assigned? (e.g. a slider)
//! - Allowing the system to interact with the UI by dispatching actions to
//!   nodes. Note that AccessKit has its own [`Action`] type, which is not the
//!   [`crate::Action`] trait.
//! - Activate and deactivate accessibility features when requested by the
//!   system.
//!
//! Activating and deactivating at the right time is trivial, so I won't go into
//! detail here. The other two are almost orthogonal in implementation.
//!
//! The state for both lives in the [`A11y`] struct in this module.
//!
//! ### Reporting UI changes
//!
//! Every frame, we build the whole tree, and send the platform-specific
//! adapter a [`TreeUpdate`] of the nodes new or changed since the last
//! frame's (the whole tree when the adapter has nothing to change, as when a
//! screen reader has just started). Nodes no parent lists any more are
//! removed, by the adapter. It calls platform-specific APIs to inform screen
//! readers about the changes. Nodes may have been created, destroyed, or
//! updated.
//!
//! A cached view ([`crate::AnyView::cached`]) that isn't drawn again copies
//! its nodes, focus handles and action listeners from the last frame's tree.
//!
//! Each node has an ID, and this ID *should* be stable across frames. If a
//! node's ID changes, then, from AccessKit's point of view, it is a different
//! node.
//!
//! We derive the node ID from the [`GlobalElementId`] in
//! [`GlobalElementId::accesskit_node_id`]. Nodes without [`GlobalElementId`]s
//! cannot produce an AccessKit [`NodeId`], and so are not included in the
//! accessibility tree. We try to warn when using accessibility APIs on
//! [`div()`] without setting an ID.
//!
//! This all happens in [`Drawable::prepaint`]. The [`A11y`] struct maintains a
//! stack of nodes during prepainting, which we can use to calculate the
//! [`NodeId`]s, and record parent-child relationships. Once all [`Element`]s in
//! a frame have been prepainted, we send the resulting [`TreeUpdate`] object to
//! the adapter and the screen reader can announce the changes.
//!
//! ### Responding to actions
//!  
//! On adapter creation, we provide a callback to the adapter, which can be used
//! to dispatch actions. This callback forwards to the frame's action
//! listeners, each a [`NodeId`] and an action with its handler (basically
//! just `Box<dyn Fn()>`).
//!
//! This is populated in:
//! - [`Window::on_a11y_action`], which is called by:
//! - [`Interactivity::paint`], which is called by:
//! - [`InteractiveElement::on_a11y_action`], which is a public-facing API
//!
//! These are cleared at the start of a frame, and re-populated during painting.
//!
//! [`Element`]: crate::Element
//! [`GlobalElementId`]: crate::GlobalElementId
//! [`div()`]: crate::div
//! [`Interactivity::paint`]: crate::Interactivity::paint
//! [`InteractiveElement::on_a11y_action`]: crate::InteractiveElement::on_a11y_action
//! [`NodeId`]: accesskit::NodeId
//! [`Drawable::prepaint`]: crate::Drawable::prepaint

use crate::collections::FxHashMap;
use crate::{App, Bounds, FocusId, Pixels, SharedString, Window};
use accesskit::{Action, NodeId, TreeUpdate};
use smallvec::SmallVec;
use std::{
    mem,
    ops::Range,
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
};

/// A text field's text for screen readers (`aria_text`): what it shows and
/// its caret or selection, counted in characters (grapheme clusters). A
/// screen reader then follows the caret and selection, reads by
/// character and word, and moves the caret itself (`SetTextSelection`,
/// whose positions reach the field's listener as characters of this
/// text, on the field's own node).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct A11yText {
    /// What the field shows (a password's dots, not its characters).
    pub text: SharedString,
    /// The selection's end that stays put, in characters.
    pub anchor: usize,
    /// The selection's end that moves, where the caret is, in characters.
    pub focus: usize,
}

/// Characters in one text run: AccessKit counts a run's characters in
/// bytes, so a longer text goes in several runs.
const RUN_CHARACTERS: usize = 255;

/// The node id of a field's `index`th text run.
fn text_run_id(field: NodeId, index: usize) -> NodeId {
    // splitmix64 of the field's id and the run's place.
    let mut x = field.0 ^ (index as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    NodeId(x ^ (x >> 31))
}

/// A field's text as AccessKit text runs (children of its node, at its
/// bounds), and its selection in their positions.
pub(crate) fn text_runs(
    field: NodeId,
    text: &A11yText,
    bounds: accesskit::Rect,
) -> (Vec<(NodeId, accesskit::Node)>, accesskit::TextSelection) {
    use unicode_segmentation::UnicodeSegmentation;
    let characters: Vec<&str> = text.text.graphemes(true).collect();
    let mut runs = Vec::new();
    for (index, chunk) in characters
        .chunks(RUN_CHARACTERS)
        .chain(characters.is_empty().then_some(&[][..]))
        .enumerate()
    {
        let value: String = chunk.concat();
        let mut word_starts = Vec::new();
        let mut character = 0;
        let mut byte = 0;
        for (start, word) in value.split_word_bound_indices() {
            while byte < start {
                byte += chunk[character].len();
                character += 1;
            }
            if word.chars().next().is_some_and(char::is_alphanumeric) {
                word_starts.push(character as u8);
            }
        }
        let mut node = accesskit::Node::new(accesskit::Role::TextRun);
        node.set_bounds(bounds);
        node.set_character_lengths(
            chunk
                .iter()
                .map(|c| c.len().min(u8::MAX as usize) as u8)
                .collect::<Vec<_>>(),
        );
        node.set_word_starts(word_starts);
        node.set_value(value);
        runs.push((text_run_id(field, index), node));
    }
    let position = |character: usize| {
        let character = character.min(characters.len());
        let index = (character / RUN_CHARACTERS).min(runs.len() - 1);
        accesskit::TextPosition {
            node: runs[index].0,
            character_index: character - index * RUN_CHARACTERS,
        }
    };
    let selection = accesskit::TextSelection {
        anchor: position(text.anchor),
        focus: position(text.focus),
    };
    (runs, selection)
}

/// A position in one of `field`'s text runs as a character of its whole
/// text; `None` for a node that isn't one of its runs.
pub(crate) fn text_position_character(
    field: NodeId,
    position: &accesskit::TextPosition,
) -> Option<usize> {
    if position.node == field {
        return Some(position.character_index);
    }
    // Runs are few (a run per 255 characters): look for its place.
    (0..1 << 16)
        .find(|&index| text_run_id(field, index) == position.node)
        .map(|index| index * RUN_CHARACTERS + position.character_index)
}

/// The tree an adapter starts with when a screen reader starts: the
/// window's root alone, until the next frame sends the whole tree.
pub(crate) fn root_tree() -> TreeUpdate {
    TreeUpdate {
        nodes: vec![(ROOT_NODE_ID, accesskit::Node::new(accesskit::Role::Window))],
        tree: Some(accesskit::Tree::new(ROOT_NODE_ID)),
        tree_id: accesskit::TreeId::ROOT,
        focus: ROOT_NODE_ID,
    }
}

/// The fixed AccessKit node ID used for the root of every window's a11y tree.
pub(crate) const ROOT_NODE_ID: NodeId = NodeId(0);

/// A listener for an accessibility action on a specific node.
pub(crate) type A11yActionListener =
    Box<dyn FnMut(Option<&accesskit::ActionData>, &mut Window, &mut App) + 'static>;

/// Whether a screen reader is listening, set from AccessKit's thread, with
/// a count of the times one started to. Each start hands the adapter a
/// fresh tree of just the root, so the next update after one is sent in
/// full rather than as changes from the last.
#[derive(Default)]
pub(crate) struct A11yActiveFlag {
    active: AtomicBool,
    activations: AtomicU64,
}

impl A11yActiveFlag {
    pub(crate) fn new(active: bool) -> Self {
        Self {
            active: AtomicBool::new(active),
            activations: AtomicU64::new(0),
        }
    }

    /// Sets whether one is listening; `true` counts an activation.
    pub(crate) fn store(&self, active: bool, ordering: Ordering) {
        if active {
            self.activations.fetch_add(1, ordering);
        }
        self.active.store(active, ordering);
    }

    pub(crate) fn load(&self, ordering: Ordering) -> bool {
        self.active.load(ordering)
    }

    pub(crate) fn activations(&self) -> u64 {
        self.activations.load(Ordering::SeqCst)
    }
}

/// A node's place in [`A11yFrame::nodes`] while it's still being built.
const ON_STACK: u32 = u32::MAX;

/// A finished node.
struct A11yEntry {
    id: NodeId,
    node: accesskit::Node,
    /// How many nodes are above it, the root's children at 1.
    depth: u32,
    /// Copied unchanged from the last frame, for a cached view.
    reused: bool,
}

/// One frame's tree, and what's needed to answer a screen reader's
/// requests on it.
struct A11yFrame {
    /// Each node after its descendants (as they finish), the root last.
    /// The nodes made while prepainting an element are a run of these, so
    /// a cached view's are copied to the next frame as one.
    nodes: Vec<A11yEntry>,
    /// Each node's place in `nodes` ([`ON_STACK`] while it's being built).
    index: FxHashMap<NodeId, u32>,
    focus_ids: Vec<(NodeId, FocusId)>,
    node_bounds: Vec<(NodeId, Bounds<Pixels>)>,
    /// Taken out while being called.
    action_listeners: Vec<(NodeId, Action, Option<A11yActionListener>)>,
    focus: NodeId,
}

impl A11yFrame {
    fn new() -> Self {
        Self {
            nodes: Vec::new(),
            index: FxHashMap::default(),
            focus_ids: Vec::new(),
            node_bounds: Vec::new(),
            action_listeners: Vec::new(),
            focus: ROOT_NODE_ID,
        }
    }

    fn clear(&mut self) {
        self.nodes.clear();
        self.index.clear();
        self.focus_ids.clear();
        self.node_bounds.clear();
        self.action_listeners.clear();
        self.focus = ROOT_NODE_ID;
    }

    fn node(&self, id: NodeId) -> Option<&accesskit::Node> {
        let place = *self.index.get(&id)?;
        self.nodes.get(place as usize).map(|entry| &entry.node)
    }
}

/// How far a frame's tree had been built, for undoing a prepaint
/// ([`Window::transact`]) and for copying a cached view's nodes.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct A11yPrepaintIndex {
    nodes: usize,
    focus_ids: usize,
    node_bounds: usize,
    /// The nodes being built, and how many children the innermost had.
    stack: usize,
    children: usize,
    focus: Option<NodeId>,
}

/// Per-window accessibility state.
///
/// Manages the AccessKit tree that is built each frame and the mappings
/// needed to dispatch incoming action requests back to the right elements.
pub(crate) struct A11y {
    /// Whether accessibility has been [forcibly disabled] for this window.
    ///
    /// [forcibly disabled]: crate::Application::inaccessible
    force_disabled: bool,
    /// Whether a11y features have been requested by the system.
    ///
    /// Updated by AccessKit using callbacks provided to the adapter. Can change
    /// halfway through a frame.
    active_flag: std::sync::Arc<A11yActiveFlag>,
    /// Whether a11y features are active for *this specific frame*.
    ///
    /// At the start of each frame, we load [`Self::active_flag`] (using
    /// [`Self::sync_active_flag`]) and use this to determine whether we
    /// should construct a [`TreeUpdate`] for this frame. It's important that
    /// this value is stable within a frame, because the builder API exposed by
    /// this type maintains a stack of nodes and each must be pushed and popped
    /// exactly once.
    ///
    /// At the end of the frame, we re-call [`Self::sync_active_flag`] to
    /// determine whether we should actually send the finished [`TreeUpdate`].
    active_this_frame: bool,
    /// The tree being built.
    next: A11yFrame,
    /// The last frame's, which a screen reader's requests act on.
    rendered: A11yFrame,
    /// `rendered` was built: the last frame drawn was drawn with a11y on.
    rendered_built: bool,
    /// The activation whose adapter has `rendered` as its tree, so the next
    /// update can be the nodes changed since; `None` when it hasn't.
    synced: Option<u64>,
    /// The nodes being built, innermost last; the root first.
    stack: SmallVec<[(NodeId, accesskit::Node); 16]>,
}

impl A11y {
    pub(crate) fn new(active_flag: std::sync::Arc<A11yActiveFlag>, force_disabled: bool) -> Self {
        Self {
            force_disabled,
            active_flag,
            active_this_frame: false,
            next: A11yFrame::new(),
            rendered: A11yFrame::new(),
            rendered_built: false,
            synced: None,
            stack: SmallVec::new(),
        }
    }

    /// Ensures that [`Self::is_active`] returns up to date information.
    ///
    /// See the docs for [`Self::active_flag`] and [`Self::active_this_frame`]
    /// for more commentary.
    pub(crate) fn sync_active_flag(&mut self) {
        self.active_this_frame =
            !self.force_disabled && self.active_flag.load(Ordering::SeqCst);
    }

    pub(crate) fn is_active(&self) -> bool {
        self.active_this_frame
    }

    /// Clears the tree being built and pushes the root to start a new frame.
    /// Returns whether the last frame's tree was built, for a cached view's
    /// nodes to be copied from; when it wasn't, nothing may be.
    pub(crate) fn begin_frame(&mut self) -> bool {
        self.next.clear();
        self.stack.clear();
        self.stack.push((
            ROOT_NODE_ID,
            accesskit::Node::new(accesskit::Role::Window),
        ));
        self.rendered_built
    }

    /// A frame drawn with a11y off: no tree, and what an adapter has is
    /// out of date.
    pub(crate) fn skip_frame(&mut self) {
        if self.rendered_built {
            self.rendered.clear();
            self.next.clear();
            self.rendered_built = false;
        }
        self.synced = None;
    }

    /// Push a new node onto the stack, shown at `bounds`. It becomes a child
    /// of the current top-of-stack node.
    ///
    /// Returns `true` if the node was successfully pushed.
    pub(crate) fn push(
        &mut self,
        id: NodeId,
        node: accesskit::Node,
        bounds: Bounds<Pixels>,
    ) -> bool {
        debug_assert!(!self.stack.is_empty(), "push called before begin_frame");

        if id == ROOT_NODE_ID || self.next.index.contains_key(&id) {
            debug_assert!(
                false,
                "Duplicate a11y node id: {id:?}. In a release build, this node would be silently discarded from the a11y tree."
            );
            // We need to return `false` here because inserting a duplicate
            // node will cause a panic in accesskit
            return false;
        }

        self.next.index.insert(id, ON_STACK);
        if let Some((_, parent)) = self.stack.last_mut() {
            parent.push_child(id);
        }
        self.next.node_bounds.push((id, bounds));
        self.stack.push((id, node));
        true
    }

    /// Pop the current node off the stack, finishing it.
    pub(crate) fn pop(&mut self) {
        debug_assert!(self.stack.len() > 1, "pop would remove the root node");
        if self.stack.len() > 1
            && let Some((id, node)) = self.stack.pop()
        {
            self.finish(id, node);
        }
    }

    fn finish(&mut self, id: NodeId, node: accesskit::Node) {
        self.next.index.insert(id, self.next.nodes.len() as u32);
        self.next.nodes.push(A11yEntry {
            id,
            node,
            depth: self.stack.len() as u32,
            reused: false,
        });
    }

    /// Returns whether a node with the given ID has been pushed in this frame.
    pub(crate) fn has_node(&self, id: NodeId) -> bool {
        id == ROOT_NODE_ID || self.next.index.contains_key(&id)
    }

    /// Set the focused node for this frame.
    pub(crate) fn set_focus(&mut self, id: NodeId) {
        debug_assert!(
            self.next.focus == ROOT_NODE_ID,
            "set_focus called more than once in a single frame"
        );
        self.next.focus = id;
    }

    /// Notes that the node is the element with this focus handle, for a
    /// screen reader to focus it.
    pub(crate) fn add_focus_id(&mut self, id: NodeId, focus: FocusId) {
        self.next.focus_ids.push((id, focus));
    }

    pub(crate) fn add_action_listener(
        &mut self,
        id: NodeId,
        action: Action,
        listener: A11yActionListener,
    ) {
        self.next.action_listeners.push((id, action, Some(listener)));
    }

    pub(crate) fn prepaint_index(&self) -> A11yPrepaintIndex {
        if !self.active_this_frame {
            return A11yPrepaintIndex::default();
        }
        A11yPrepaintIndex {
            nodes: self.next.nodes.len(),
            focus_ids: self.next.focus_ids.len(),
            node_bounds: self.next.node_bounds.len(),
            stack: self.stack.len(),
            children: self
                .stack
                .last()
                .map_or(0, |(_, node)| node.children().len()),
            focus: (self.next.focus != ROOT_NODE_ID).then_some(self.next.focus),
        }
    }

    /// Undoes what was built since `index`, for a prepaint done again
    /// ([`Window::transact`]): its nodes, and their places among their
    /// parent's children.
    pub(crate) fn truncate(&mut self, index: &A11yPrepaintIndex) {
        if !self.active_this_frame {
            return;
        }
        debug_assert_eq!(self.stack.len(), index.stack, "a11y stack unbalanced");
        for entry in self.next.nodes.drain(index.nodes.min(self.next.nodes.len())..) {
            self.next.index.remove(&entry.id);
        }
        if self.stack.len() == index.stack
            && let Some((_, parent)) = self.stack.last_mut()
            && parent.children().len() > index.children
        {
            let kept = parent.children()[..index.children].to_vec();
            parent.set_children(kept);
        }
        self.next.focus_ids.truncate(index.focus_ids);
        self.next.node_bounds.truncate(index.node_bounds);
        self.next.focus = index.focus.unwrap_or(ROOT_NODE_ID);
    }

    /// Copies what a cached view built in the last frame (`range`) into
    /// this one, as children of the node being built, taking the focus if
    /// `focused` is among them.
    pub(crate) fn reuse_prepaint(
        &mut self,
        range: Range<A11yPrepaintIndex>,
        focused: Option<FocusId>,
    ) {
        if !self.active_this_frame || !self.rendered_built {
            return;
        }
        let rendered = &self.rendered;
        let next = &mut self.next;
        let nodes = range.start.nodes..range.end.nodes;
        if let Some(entries) = rendered.nodes.get(nodes) {
            if entries
                .iter()
                .any(|entry| entry.id == ROOT_NODE_ID || next.index.contains_key(&entry.id))
            {
                debug_assert!(false, "a cached view's a11y nodes are already in the tree");
            } else if let Some(last) = entries.last() {
                // Its outermost nodes are at the last's depth (each
                // finishes after what's inside it), and become children of
                // the node being built.
                let outer = last.depth;
                let depth = self.stack.len() as u32;
                for entry in entries {
                    if entry.depth == outer
                        && let Some((_, parent)) = self.stack.last_mut()
                    {
                        parent.push_child(entry.id);
                    }
                    next.index.insert(entry.id, next.nodes.len() as u32);
                    next.nodes.push(A11yEntry {
                        id: entry.id,
                        node: entry.node.clone(),
                        depth: entry.depth - outer + depth,
                        reused: true,
                    });
                }
            }
        }
        if let Some(bounds) = rendered
            .node_bounds
            .get(range.start.node_bounds..range.end.node_bounds)
        {
            next.node_bounds.extend_from_slice(bounds);
        }
        if let Some(focus_ids) = rendered
            .focus_ids
            .get(range.start.focus_ids..range.end.focus_ids)
        {
            for &(id, focus) in focus_ids {
                next.focus_ids.push((id, focus));
                if Some(focus) == focused
                    && next.focus == ROOT_NODE_ID
                    && next.index.contains_key(&id)
                {
                    next.focus = id;
                }
            }
        }
    }

    pub(crate) fn paint_index(&self) -> usize {
        self.next.action_listeners.len()
    }

    /// Moves the action listeners a cached view painted in the last frame
    /// (`range`) into this one.
    pub(crate) fn reuse_paint(&mut self, range: Range<usize>) {
        if !self.active_this_frame || !self.rendered_built {
            return;
        }
        if let Some(listeners) = self.rendered.action_listeners.get_mut(range) {
            self.next.action_listeners.extend(
                listeners
                    .iter_mut()
                    .map(|(id, action, listener)| (*id, *action, listener.take())),
            );
        }
    }

    /// Where the listeners for `action` on node `id` are, in the frame drawn.
    pub(crate) fn action_listeners_for(&self, id: NodeId, action: Action) -> SmallVec<[usize; 2]> {
        self.rendered
            .action_listeners
            .iter()
            .enumerate()
            .filter(|(_, (node, listens_for, _))| *node == id && *listens_for == action)
            .map(|(place, _)| place)
            .collect()
    }

    /// Takes a listener out of the frame drawn, to call it.
    pub(crate) fn take_action_listener(&mut self, place: usize) -> Option<A11yActionListener> {
        self.rendered
            .action_listeners
            .get_mut(place)
            .and_then(|(_, _, listener)| listener.take())
    }

    /// Puts back a listener [`Self::take_action_listener`] took.
    pub(crate) fn restore_action_listener(&mut self, place: usize, listener: A11yActionListener) {
        if let Some((_, _, slot)) = self.rendered.action_listeners.get_mut(place) {
            *slot = Some(listener);
        }
    }

    /// Where node `id` was in the frame drawn.
    pub(crate) fn node_bounds(&self, id: NodeId) -> Option<Bounds<Pixels>> {
        self.rendered
            .node_bounds
            .iter()
            .rev()
            .find(|(node, _)| *node == id)
            .map(|(_, bounds)| *bounds)
    }

    /// The focus handle node `id` is for, in the frame drawn.
    pub(crate) fn focus_id(&self, id: NodeId) -> Option<FocusId> {
        self.rendered
            .focus_ids
            .iter()
            .rev()
            .find(|(node, _)| *node == id)
            .map(|(_, focus)| *focus)
    }

    /// Finishes the tree, and makes it the one a screen reader's requests
    /// act on. With `send`, returns the update for the platform adapter:
    /// only the nodes new or changed since the last one sent, or the whole
    /// tree when the adapter doesn't have that (a screen reader just
    /// started, or a frame went unsent); nothing when nothing changed.
    pub(crate) fn end_frame(&mut self, send: bool) -> Option<crate::A11yUpdate> {
        self.finalize();

        let activation = self.active_flag.activations();
        let full = !self.rendered_built || self.synced != Some(activation);
        let update = send
            .then(|| {
                let rendered = &self.rendered;
                let nodes: Vec<(NodeId, accesskit::Node)> = self
                    .next
                    .nodes
                    .iter()
                    .filter(|entry| {
                        full || (!entry.reused
                            && rendered
                                .node(entry.id)
                                .is_none_or(|node| *node != entry.node))
                    })
                    .map(|entry| (entry.id, entry.node.clone()))
                    .collect();
                (full || !nodes.is_empty() || self.next.focus != rendered.focus).then(|| {
                    let tree = TreeUpdate {
                        nodes,
                        tree: Some(accesskit::Tree::new(ROOT_NODE_ID)),
                        tree_id: accesskit::TreeId::ROOT,
                        focus: self.next.focus,
                    };
                    // A whole tree fits whatever the adapter has; changes
                    // only the tree they were built against.
                    let changes_for = (!full).then(|| (activation, self.active_flag.clone()));
                    crate::A11yUpdate::new(tree, changes_for)
                })
            })
            .flatten();

        mem::swap(&mut self.next, &mut self.rendered);
        self.rendered_built = true;
        // Unchanged, the adapter's tree is still this one.
        self.synced = send.then_some(activation);
        update
    }

    fn finalize(&mut self) {
        // Stack should contain only the root node
        debug_assert_eq!(self.stack.len(), 1);
        debug_assert_eq!(self.stack.first().map(|(id, _)| *id), Some(ROOT_NODE_ID));

        if self.stack.len() != 1 {
            log::error!(
                "a11y: Stack imbalance at end of frame: expected 1 (root), got {}. \
                 Some elements may have pushed without popping.",
                self.stack.len()
            );
        }

        // Pop remaining nodes (should just be the root).
        while let Some((id, node)) = self.stack.pop() {
            self.finish(id, node);
        }

        self.repair();
    }

    /// Accesskit panics on invalid [`TreeUpdate`]s. This function defensively
    /// checks invariants that accesskit panics on, and tries to fix them.
    fn repair(&mut self) {
        let A11yFrame {
            nodes,
            index,
            focus,
            ..
        } = &mut self.next;
        let exists = |id: &NodeId| index.contains_key(id);

        // Focus must point to a node in the tree.
        if !exists(focus) && *focus != ROOT_NODE_ID {
            log::error!(
                "a11y: Focused node {:?} is not in the tree ({} nodes). \
                 Falling back to root. This is a bug in the a11y tree builder.",
                focus,
                nodes.len()
            );
            *focus = ROOT_NODE_ID;
        }

        // Every child reference must point to a node in the tree.
        for entry in nodes.iter_mut() {
            let node = &mut entry.node;
            if !node.children().iter().all(exists) {
                let children = node.children();
                let invalid_count = children.iter().filter(|child| !exists(child)).count();
                log::error!(
                    "a11y: Node {:?} references {} children not present in the tree. \
                     Stripping invalid child references.",
                    entry.id,
                    invalid_count
                );
                let valid: Vec<NodeId> = children.iter().copied().filter(exists).collect();
                node.set_children(valid);
                entry.reused = false;
            }
            // The item the keyboard is on in a windowed list may have
            // scrolled out of the frame, and so out of the tree.
            if node.active_descendant().is_some_and(|item| !exists(&item)) {
                node.clear_active_descendant();
                entry.reused = false;
            }
            // A node is described by another only while that one is drawn
            // (a tooltip shows only for a while): a reference to one that
            // isn't is dropped, as expected rather than a bug.
            if !node.described_by().iter().all(exists) {
                let valid: Vec<NodeId> = node.described_by().iter().copied().filter(exists).collect();
                if valid.is_empty() {
                    node.clear_described_by();
                } else {
                    node.set_described_by(valid);
                }
                entry.reused = false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn changes() -> TreeUpdate {
        TreeUpdate {
            nodes: vec![(NodeId(7), accesskit::Node::new(accesskit::Role::Button))],
            tree: Some(accesskit::Tree::new(ROOT_NODE_ID)),
            tree_id: accesskit::TreeId::ROOT,
            focus: ROOT_NODE_ID,
        }
    }

    #[test]
    fn changes_built_before_a_screen_reader_starts_give_the_root_alone() {
        let flag = Arc::new(A11yActiveFlag::new(false));
        flag.store(true, Ordering::SeqCst);
        let built_for = flag.activations();

        let current = crate::A11yUpdate::new(changes(), Some((built_for, flag.clone())));
        assert_eq!(current.into_tree_update().nodes[0].0, NodeId(7));

        let stale = crate::A11yUpdate::new(changes(), Some((built_for, flag.clone())));
        // A screen reader restarts between building and applying.
        flag.store(false, Ordering::SeqCst);
        flag.store(true, Ordering::SeqCst);
        let applied = stale.into_tree_update();
        assert_eq!(applied.nodes.len(), 1);
        assert_eq!(applied.nodes[0].0, ROOT_NODE_ID);

        // A whole tree fits whatever the adapter has.
        let whole = crate::A11yUpdate::new(changes(), None);
        assert_eq!(whole.into_tree_update().nodes[0].0, NodeId(7));
    }
}
