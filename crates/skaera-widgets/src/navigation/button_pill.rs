//! Icon buttons that share a pill at the top of a phone's page, drawn as the bar along its
//! foot is.

use super::floating;
use crate::style::Style;
use skaera::prelude::*;
use skaera::{AnyElement, App, Div, SharedString, Stateful, Window, div, px};

/// The room round its buttons, inside its edge: less than round the tabs along the foot, as
/// a header is less high.
const PADDING: f32 = 2.;
const GAP: f32 = 2.;

/// Icon buttons in one pill, or one alone in a circle: for a narrow window's header, over a page with a
/// [`crate::ViewSwitcherBar`] along its foot. Give it buttons built with
/// [`in_pill`](crate::Button::in_pill), in [`floating_palette`](super::floating_palette). They spring under a press as
/// the tabs do.
#[derive(IntoElement)]
pub struct ButtonPill {
    id: SharedString,
    buttons: Vec<AnyElement>,
}

impl ButtonPill {
    pub fn new(id: impl Into<SharedString>) -> Self {
        ButtonPill {
            id: id.into(),
            buttons: Vec::new(),
        }
    }

    /// Adds a button, after any earlier one.
    pub fn button(mut self, button: impl IntoElement) -> Self {
        self.buttons.push(button.into_any_element());
        self
    }

    /// Drawn in the page's `style`.
    pub fn build(self, style: &Style) -> Stateful<Div> {
        let selector = self.id.clone();
        let row = div()
            .id(self.id)
            .debug_selector(move || selector.to_string())
            .relative()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(GAP));
        floating::surface(row, style).p(px(PADDING)).children(self.buttons)
    }
}

impl RenderOnce for ButtonPill {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        self.build(cx.global::<Style>())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::floating_palette;
    use crate::{Button, ButtonSize};
    use skaera::{Context, Render, TestAppContext, point};

    struct Page;

    impl Render for Page {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let style = floating_palette(cx.global::<Style>());
            let button = |id: &'static str| {
                let button = Button::new(id).in_pill().size(ButtonSize::Icon).icon("list-add").label(id);
                button.build(&style).debug_selector(move || id.into())
            };
            let pill = ButtonPill::new("pill").button(button("find")).button(button("add"));
            div().flex().items_start().child(pill)
        }
    }

    /// Circles as far from the pill's edge all round, so that its ends go round them.
    #[skaera::test]
    fn its_buttons_are_round_and_fill_it(cx: &mut TestAppContext) {
        cx.update(|cx| {
            cx.set_global(Style::for_scheme("Inter".into(), false, crate::style::DEFAULT_ACCENT));
        });
        let (_, window) = cx.add_window_view(|_, _| Page);
        window.run_until_parked();
        let mut place = |id| window.debug_bounds(id).unwrap();
        let (pill, find, add) = (place("pill"), place("find"), place("add"));
        let room = px(PADDING + 1.);
        assert_eq!(find.size.width, find.size.height);
        assert_eq!(find.origin, pill.origin + point(room, room));
        assert_eq!(add.bottom_right() + point(room, room), pill.bottom_right());
        assert_eq!(add.left() - find.right(), px(GAP));
    }
}
