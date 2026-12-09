//! Helpers the widgets' tests share for reading the accessibility tree.

use skaera::Role;
use skaera::accesskit::Node;

/// The node with `role` called `label`; panics, listing the tree, if there
/// isn't one.
pub(crate) fn find<'a>(nodes: &'a [Node], role: Role, label: &str) -> &'a Node {
    nodes
        .iter()
        .find(|node| node.role() == role && node.label() == Some(label))
        .unwrap_or_else(|| {
            let seen: Vec<_> = nodes
                .iter()
                .map(|node| (node.role(), node.label()))
                .collect();
            panic!("no {role:?} called {label:?} in {seen:?}")
        })
}

/// Every node with `role`.
pub(crate) fn all(nodes: &[Node], role: Role) -> Vec<&Node> {
    nodes.iter().filter(|node| node.role() == role).collect()
}

/// The focused node's role and label.
pub(crate) fn focused(window: &mut skaera::VisualTestContext) -> Option<(Role, String)> {
    window
        .a11y_focused()
        .map(|node| (node.role(), node.label().unwrap_or_default().to_owned()))
}
