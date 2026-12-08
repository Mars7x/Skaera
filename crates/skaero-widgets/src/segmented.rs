//! A segmented control: a few choices side by side in a rounded track, one
//! chosen.
//!
//! The chosen segment fills in place, fading in where it is; nothing slides
//! between segments. Each segment lights under the pointer and springs on a
//! press, as the chips do ([`crate::Button`]).

use crate::button::rim;
use crate::press::{Fill, ROUND, rimmed_press_fill};
use crate::style::{Style, text};
use skaero::prelude::*;
use skaero::{App, Div, SharedString, Stateful, Window, div, px, transparent_black};
use std::rc::Rc;

type SelectHandler = Rc<dyn Fn(&usize, &mut Window, &mut App) + 'static>;

/// A segmented control: its choices, which one's chosen, and what choosing
/// one does.
#[derive(IntoElement)]
pub struct SegmentedControl {
    id: SharedString,
    options: Vec<(SharedString, SharedString)>,
    selected: usize,
    on_select: Option<SelectHandler>,
}

impl SegmentedControl {
    pub fn new(id: impl Into<SharedString>) -> Self {
        SegmentedControl {
            id: id.into(),
            options: Vec::new(),
            selected: 0,
            on_select: None,
        }
    }

    /// Adds a choice called `id`, reading `label`.
    pub fn option(mut self, id: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        self.options.push((id.into(), label.into()));
        self
    }

    /// Which choice is chosen, counting from 0.
    pub fn selected(mut self, index: usize) -> Self {
        self.selected = index;
        self
    }

    /// What a click on a choice does: called with its index. Taken by
    /// reference, so `cx.listener` makes one.
    pub fn on_select(mut self, handler: impl Fn(&usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_select = Some(Rc::new(handler));
        self
    }

    /// The control drawn in `style`.
    pub fn build(self, style: &Style) -> Stateful<Div> {
        self.build_with(style, |_, segment| segment)
    }

    /// The control drawn in `style`, each segment passed through `each`
    /// (with its index) on its way in: for an app to give it a focus ring,
    /// a width, or a handler of its own.
    pub fn build_with(
        self,
        style: &Style,
        mut each: impl FnMut(usize, Stateful<Div>) -> Stateful<Div>,
    ) -> Stateful<Div> {
        let SegmentedControl {
            id,
            options,
            selected,
            on_select,
        } = self;
        let count = options.len();
        let segments = options.into_iter().enumerate().map(|(index, (id, label))| {
            let chosen = index == selected;
            let segment = div()
                .id(id.clone())
                .tab_index(0)
                .role(skaero::Role::RadioButton)
                .aria_label(label.clone())
                .aria_toggled(if chosen {
                    skaero::Toggled::True
                } else {
                    skaero::Toggled::False
                })
                .aria_position_in_set(index + 1)
                .aria_size_of_set(count)
                .relative()
                // As wide as its label, sharing out any room the track has
                // spare; squeezed, never past the track (its label
                // truncates).
                .flex_auto()
                .min_w_0()
                .h(px(28.))
                .px(px(6.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .text_size(px(text::SECONDARY.size))
                .text_color(if chosen {
                    style.text
                } else {
                    style.muted
                })
                .when(!chosen, |segment| {
                    let text = style.text;
                    segment.hover(move |segment| segment.text_color(text))
                })
                // On glass the chosen one has a rim, drawn with its fill so a
                // press shrinks both together.
                .child(rimmed_press_fill(
                    id.to_string(),
                    Fill {
                        rest: if chosen {
                            style.selected
                        } else {
                            transparent_black()
                        },
                        hover: if chosen {
                            style.selected
                        } else {
                            style.fill
                        },
                        pressed: style.window_button_hover,
                        radius: ROUND,
                        spring: true,
                    },
                    style.rim.filter(|_| chosen),
                ))
                .child(div().relative().truncate().child(label))
                .when_some(on_select.clone(), |segment, select| {
                    segment.on_click(move |_, window, cx| select(&index, window, cx))
                });
            each(index, segment)
        });
        div()
            .id(id)
            .role(skaero::Role::RadioGroup)
            .p(px(3.))
            .flex()
            .gap(px(2.))
            .rounded_full()
            // The palette's inset and selected fills: on glass they're
            // washes, so the blur behind shows through the track.
            .bg(style.inset)
            .map(|track| rim(track, style))
            .children(segments.collect::<Vec<_>>())
    }
}

impl RenderOnce for SegmentedControl {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        self.build(cx.global::<Style>())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use skaero::{
        Context, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Render, TestAppContext,
    };

    struct Choice {
        chosen: usize,
    }

    impl Render for Choice {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let style = cx.global::<Style>().clone();
            let view = cx.entity().downgrade();
            div().w(px(300.)).child(
                SegmentedControl::new("clicks")
                    .option("single", "Single click")
                    .option("double", "Double click")
                    .selected(self.chosen)
                    .on_select(move |&index, _, cx| {
                        view.update(cx, |choice, cx| {
                            choice.chosen = index;
                            cx.notify();
                        })
                        .ok();
                    })
                    .build_with(&style, |index, segment| {
                        segment.debug_selector(move || format!("segment-{index}"))
                    }),
            )
        }
    }

    #[skaero::test]
    fn a_click_on_a_segment_picks_it(cx: &mut TestAppContext) {
        cx.update(|cx| {
            cx.set_global(Style::for_scheme(
                "Inter".into(),
                false,
                crate::style::DEFAULT_ACCENT,
            ))
        });
        let (view, window) = cx.add_window_view(|_, _| Choice { chosen: 0 });
        window.run_until_parked();
        let first = window.debug_bounds("segment-0").unwrap();
        let second = window.debug_bounds("segment-1").unwrap();
        // The two share the track evenly.
        assert_eq!(first.size, second.size);
        let at = second.center();
        window.simulate_event(MouseDownEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: Modifiers::default(),
            click_count: 1,
            first_mouse: false,
        });
        window.simulate_event(MouseUpEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: Modifiers::default(),
            click_count: 1,
        });
        window.run_until_parked();
        view.read_with(window, |choice, _| assert_eq!(choice.chosen, 1));
    }

    struct Narrow;

    impl Render for Narrow {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let style = cx.global::<Style>().clone();
            div().w(px(220.)).child(
                SegmentedControl::new("status")
                    .option("online", "Online")
                    .option("away", "Away")
                    .option("busy", "Busy")
                    .option("offline", "Offline")
                    .selected(3)
                    .build_with(&style, |index, segment| {
                        segment.debug_selector(move || format!("status-{index}"))
                    })
                    .debug_selector(|| "status".into()),
            )
        }
    }

    #[skaero::test]
    fn segments_stay_inside_a_narrow_track(cx: &mut TestAppContext) {
        cx.update(|cx| {
            cx.set_global(Style::for_scheme(
                "Inter".into(),
                false,
                crate::style::DEFAULT_ACCENT,
            ))
        });
        let (_, window) = cx.add_window_view(|_, _| Narrow);
        window.run_until_parked();
        let track = window.debug_bounds("status").unwrap();
        let last = window.debug_bounds("status-3").unwrap();
        assert!(track.right() <= px(220.) + px(0.5), "{track:?}");
        assert!(last.right() <= track.right(), "{last:?} past {track:?}");
    }

    struct Loose;

    impl Render for Loose {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let style = cx.global::<Style>().clone();
            // In a row whose end sizes to what it holds, as a settings row's.
            div().w(px(600.)).flex().child(div().flex_1()).child(
                SegmentedControl::new("open")
                    .option("single", "Single click")
                    .option("double", "Double click")
                    // Each its own width, as Aera gives them.
                    .build_with(&style, |index, segment| {
                        segment
                            .debug_selector(move || format!("open-{index}"))
                            .flex_none()
                            .w(px(104.))
                    })
                    .flex_none(),
            )
        }
    }

    #[skaero::test]
    fn a_segment_given_a_width_keeps_it(cx: &mut TestAppContext) {
        cx.update(|cx| {
            cx.set_global(Style::for_scheme(
                "Inter".into(),
                false,
                crate::style::DEFAULT_ACCENT,
            ))
        });
        let (_, window) = cx.add_window_view(|_, _| Loose);
        window.run_until_parked();
        for selector in ["open-0", "open-1"] {
            let segment = window.debug_bounds(selector).unwrap();
            assert_eq!(segment.size.width, px(104.), "{segment:?}");
        }
    }
}
