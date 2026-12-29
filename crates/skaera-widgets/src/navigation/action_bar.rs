//! A bar of actions on what's chosen: Jellyfiche's Copy, Cut and Trash for the files
//! picked in selection mode. In Skaera's look it floats: a rounded bar with a soft shadow
//! near the window's foot, solid as a menu is. In a narrow window it takes the tabs' place
//! as a pill ([`ActionBar::pill`]). Its buttons are built in
//! [`Style::raised`]. The app places it and times its coming and going (it rises
//! with the mode it belongs to).
//!
//! Screen readers hear a toolbar named by its `label`, holding its
//! buttons. It takes no keys of its own: each button is a Tab stop.

use super::Give;
use super::floating::{HEIGHT, pill, shadow, surface};
use crate::style::Style;
use skaera::prelude::*;
use skaera::{AnyElement, Div, SharedString, Stateful, div, px};

/// The room round its buttons, inside its edge.
pub const PADDING: f32 = 4.;
/// The room between its buttons.
pub const GAP: f32 = 8.;

/// A floating bar of actions: `ActionBar::new(id).label("Selection")`,
/// its buttons as children. Its element id and debug selector are `id`.
pub struct ActionBar {
    id: SharedString,
    label: SharedString,
    pill: bool,
    children: Vec<AnyElement>,
}

impl ActionBar {
    pub fn new(id: impl Into<SharedString>) -> Self {
        ActionBar {
            id: id.into(),
            label: "Actions".into(),
            pill: false,
            children: Vec::new(),
        }
    }

    /// What screen readers call it ("Actions" unless told).
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = label.into();
        self
    }

    /// A pill as wide as it's given, for a page's
    /// [`floating_bar`](super::NavigationPage::floating_bar) in a narrow window. What's in
    /// it is built in [`floating_palette`](super::floating_palette) and has round ends too
    /// ([`Button::pill`](crate::Button::pill), [`ViewSwitcher::pill`](super::ViewSwitcher::pill)).
    pub fn pill(mut self, pill: bool) -> Self {
        self.pill = pill;
        self
    }

    /// One more action: a `Button`, or another widget.
    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.children.push(child.into_any_element());
        self
    }

    pub fn children(mut self, children: impl IntoIterator<Item = impl IntoElement>) -> Self {
        self.children
            .extend(children.into_iter().map(IntoElement::into_any_element));
        self
    }

    /// The bar, drawn in `style`: as wide as its buttons, unless the app
    /// stretches it.
    pub fn build(self, style: &Style) -> Stateful<Div> {
        let selector = self.id.clone();
        let bar = div()
            .id(self.id)
            .debug_selector(move || selector.to_string())
            .role(skaera::Role::Toolbar)
            .aria_label(self.label)
            .flex()
            .items_center()
            .gap(px(GAP));
        if self.pill {
            let surface = surface("pill".into(), style, Give::default());
            return pill(bar, HEIGHT).w_full().child(surface).children(self.children);
        }
        bar
            .p(px(PADDING))
            // Concentric with the buttons in it.
            .rounded(px(crate::style::radius::BUTTON + PADDING))
            .bg(style.surface)
            .border_1()
            .border_color(style.edge)
            .shadow(vec![shadow(style)])
            .children(self.children)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::a11y_tests::find;
    use crate::{Button, ButtonSize};
    use skaera::{Context, Render, Role, TestAppContext, Window, size};
    use std::cell::Cell;
    use std::rc::Rc;

    struct Picked {
        copied: Rc<Cell<usize>>,
    }

    impl Render for Picked {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let style = cx.global::<Style>().clone();
            let copied = self.copied.clone();
            div().size_full().flex().items_end().justify_center().child(
                ActionBar::new("selection")
                    .label("Selection")
                    .child(
                        Button::new("copy")
                            .size(ButtonSize::Medium)
                            .icon("edit-copy")
                            .label("Copy")
                            .on_click(move |_, _, _| copied.set(copied.get() + 1))
                            .build(&style),
                    )
                    .child(
                        Button::new("trash")
                            .size(ButtonSize::Medium)
                            .label("Trash")
                            .build(&style),
                    )
                    .build(&style),
            )
        }
    }

    #[skaera::test]
    fn a_toolbar_of_buttons_each_a_tab_stop(cx: &mut TestAppContext) {
        cx.update(|cx| {
            cx.set_global(Style::for_scheme(
                "Inter".into(),
                false,
                crate::style::DEFAULT_ACCENT,
            ));
        });
        let copied = Rc::new(Cell::new(0));
        let shared = copied.clone();
        let (_, window) = cx.add_window_view(|_, _| Picked { copied: shared });
        window.simulate_resize(size(px(500.), px(300.)));
        window.run_until_parked();
        let nodes = window.a11y_tree();
        find(&nodes, Role::Toolbar, "Selection");
        find(&nodes, Role::Button, "Copy");
        find(&nodes, Role::Button, "Trash");
        // As wide as its buttons, a pill round them.
        let bar = window.debug_bounds("selection").unwrap();
        assert!(bar.size.width < px(300.), "{bar:?}");
        // Its first button is the first Tab stop.
        window.update(|window, _| window.focus_next());
        window.run_until_parked();
        window.simulate_keystrokes("enter");
        assert_eq!(copied.get(), 1);
    }
}
