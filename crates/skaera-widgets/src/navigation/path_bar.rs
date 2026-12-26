//! A path bar, as Files (Nautilus) has: the folders on the way to the one
//! shown, in one rounded track.
//!
//! Each folder on the way is a button that opens it; the folder shown,
//! last, is drawn stronger, and a press on it (or on the track beside the
//! folders) asks to type a location in its place ([`PathBar::on_edit`]):
//! the track then holds the app's [`TextInput`](crate::TextInput)
//! ([`PathBar::editing`]). Ctrl+L asks the same, wherever the keyboard is,
//! once the app binds it ([`bind_keys`]). A folder a drag would drop into
//! shows as a drop target: an accent ring and tint ([`PathBar::drop_target`]).
//! Too long for the track, the path keeps its end in view and fades out at
//! its start, where it's cut.
//!
//! Screen readers hear a navigation landmark named by its `label`, holding
//! a button for each folder; the folder shown says it's the current one and
//! that it opens the location to type in. Each is a Tab stop that Enter and
//! Space press.

use crate::icons::icon;
use crate::press::{Fill, press_fill};
use crate::style::{Style, radius, size, text};
use skaera::prelude::*;
use skaera::{
    App, Bounds, Corners, Div, ElementId, Entity, FontWeight, KeyBinding, SharedString, Stateful, Window,
    canvas, div, fill, linear_color_stop, linear_gradient, px, size as extent,
};
use std::cell::Cell;
use std::rc::Rc;

skaera::actions!(path_bar, [EditLocation]);

/// Binds Ctrl+L to [`EditLocation`] in `context` (the app's window's key
/// context): its handler opens the location to type in, as the bar's
/// [`PathBar::on_edit`] does.
pub fn bind_keys(cx: &mut App, context: &str) {
    cx.bind_keys([KeyBinding::new("ctrl-l", EditLocation, Some(context))]);
}

type ActivateHandler = Rc<dyn Fn(&usize, &mut Window, &mut App) + 'static>;
type Handler = Rc<dyn Fn(&mut Window, &mut App) + 'static>;

/// A folder on the way: what it's called, and an icon for a place with
/// one (Home, a drive).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathSegment {
    pub label: SharedString,
    pub icon: Option<SharedString>,
    pub disabled: bool,
}

impl PathSegment {
    pub fn new(label: impl Into<SharedString>) -> Self {
        PathSegment {
            label: label.into(),
            icon: None,
            disabled: false,
        }
    }

    /// The icon before its name.
    pub fn icon(mut self, name: impl Into<SharedString>) -> Self {
        self.icon = Some(name.into());
        self
    }

    /// Drawn faded, taking no clicks or focus: a place that's away.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

/// A path bar: `PathBar::new(id).segment(..).on_activate(..).on_edit(..)`.
#[derive(IntoElement)]
pub struct PathBar {
    id: SharedString,
    label: SharedString,
    segments: Vec<PathSegment>,
    on_activate: Option<ActivateHandler>,
    on_edit: Option<Handler>,
    editing: Option<Entity<crate::TextInput>>,
    drop_target: Option<usize>,
    touch: bool,
}

impl PathBar {
    /// A path bar called `id`: its element id and debug selector, and the
    /// start of its folders' (`{id}-{index}`).
    pub fn new(id: impl Into<SharedString>) -> Self {
        PathBar {
            id: id.into(),
            label: "Location".into(),
            segments: Vec::new(),
            on_activate: None,
            on_edit: None,
            editing: None,
            drop_target: None,
            touch: false,
        }
    }

    /// What screen readers call it; "Location" by default.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = label.into();
        self
    }

    /// Adds a folder, after any earlier one: the last is the one shown.
    pub fn segment(mut self, segment: PathSegment) -> Self {
        self.segments.push(segment);
        self
    }

    /// What opening a folder on the way does: called with its index.
    pub fn on_activate(
        mut self,
        activate: impl Fn(&usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_activate = Some(Rc::new(activate));
        self
    }

    /// What asking to type a location does: the app makes its field and
    /// hands it to [`PathBar::editing`].
    pub fn on_edit(mut self, edit: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_edit = Some(Rc::new(edit));
        self
    }

    /// The field to type a location in, while one is: shown in the track in
    /// the folders' place.
    pub fn editing(mut self, field: Option<Entity<crate::TextInput>>) -> Self {
        self.editing = field;
        self
    }

    /// The folder, by index, a drag over it would drop into.
    pub fn drop_target(mut self, index: Option<usize>) -> Self {
        self.drop_target = index;
        self
    }

    /// Sized for a touchscreen.
    pub fn touch(mut self, touch: bool) -> Self {
        self.touch = touch;
        self
    }

    /// The bar drawn in `style`.
    pub fn build(self, style: &Style) -> Stateful<Div> {
        self.build_with(style, |_, segment| segment)
    }

    /// The bar drawn in `style`, each folder passed through `each` (with
    /// its index) on its way in: for an app to give it a focus ring, a
    /// debug selector or a drop target's handlers.
    pub fn build_with(
        self,
        style: &Style,
        mut each: impl FnMut(usize, Stateful<Div>) -> Stateful<Div>,
    ) -> Stateful<Div> {
        let PathBar {
            id,
            label,
            segments,
            on_activate,
            on_edit,
            editing,
            drop_target,
            touch,
        } = self;
        let height = size::control_height(touch);
        // Its folders light on the bar's own fill.
        let on_bar = style.on(style.fill);
        let selector = id.clone();
        let track = div()
            .id(ElementId::Name(id.clone()))
            .debug_selector(move || selector.to_string())
            .role(skaera::Role::Navigation)
            .aria_label(label)
            .relative()
            .flex_1()
            .min_w_0()
            .h(px(height))
            .px(px(4.))
            .flex()
            .items_center()
            .rounded(px(radius::BUTTON))
            .bg(style.fill)
            .overflow_hidden();
        if let Some(field) = editing {
            return track
                .px(px(14.))
                .gap(px(8.))
                .text_size(text::BODY.px())
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .flex()
                        .items_center()
                        .child(field),
                );
        }
        let last = segments.len().saturating_sub(1);
        let segment_height = if touch { 40. } else { 28. };
        // Each segment concentric with the track, inside the room round it.
        let corners = (radius::BUTTON - (height - segment_height) / 2.).max(4.);
        let mut row = div().flex_none().flex().items_center().gap(px(2.));
        for (index, segment) in segments.into_iter().enumerate() {
            if index > 0 {
                row = row.child(icon("go-next", 14.).text_color(style.muted).opacity(0.7));
            }
            let current = index == last;
            let target = drop_target == Some(index);
            let PathSegment {
                label,
                icon: symbol,
                disabled,
            } = segment;
            let ink = if target {
                style.accent
            } else if current {
                style.text
            } else {
                style.muted
            };
            let segment_id = format!("{id}-{index}");
            let selector = segment_id.clone();
            let mut el = div()
                .id(ElementId::Name(segment_id.clone().into()))
                .debug_selector(move || selector)
                .role(skaera::Role::Button)
                .aria_label(label.clone())
                .when(current, |el| {
                    el.aria_description("Current folder, opens the location to type in")
                })
                .relative()
                .flex_none()
                .h(px(segment_height))
                .px(px(10.))
                .flex()
                .items_center()
                .gap(px(6.))
                .rounded(px(corners))
                .text_size(text::BODY.px())
                .font_weight(if current {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .child(press_fill(
                    segment_id.clone(),
                    Fill {
                        rest: if target {
                            style.accent.opacity(0.18)
                        } else {
                            style.hover.opacity(0.)
                        },
                        hover: if target {
                            style.accent.opacity(0.18)
                        } else {
                            on_bar.hover
                        },
                        pressed: on_bar.pressed,
                        radius: corners,
                        spring: false,
                    },
                ))
                // Its line and its words fade as its fill does.
                .child(crate::motion::reveal_still(
                    SharedString::from(format!("{segment_id}-target")),
                    target,
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(px(corners))
                        .border(px(1.5))
                        .border_color(style.accent),
                ))
                .child(crate::press::ink(
                    segment_id,
                    ink,
                    if target { ink } else { style.text },
                    div()
                        .relative()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .children(symbol.map(|name| icon(name, 16.)))
                        .child(div().whitespace_nowrap().child(label)),
                ));
            if disabled {
                el = el.opacity(0.5).aria_disabled(true);
            } else {
                el = el.tab_index(0);
                el = if current {
                    match on_edit.clone() {
                        Some(edit) => el.on_click(move |_, window, cx| {
                            cx.stop_propagation();
                            edit(window, cx)
                        }),
                        None => el,
                    }
                } else {
                    match on_activate.clone() {
                        Some(activate) => el.on_click(move |_, window, cx| {
                            cx.stop_propagation();
                            activate(&index, window, cx)
                        }),
                        None => el,
                    }
                };
            }
            row = row.child(each(index, el));
        }
        // Too long for the track, the path keeps its end in view: the
        // folders' width and the room for them, measured as they're laid
        // out, say whether the start is cut, to fade it.
        let widths = Rc::new(Cell::new((0f32, 0f32)));
        let (measure_row, measure_room, edge) = (widths.clone(), widths.clone(), widths);
        let row = row.relative().child(
            canvas(
                move |b, _, _| measure_row.set((f32::from(b.size.width), measure_row.get().1)),
                |_, _, _, _| {},
            )
            .absolute()
            .size_full(),
        );
        let fade = style.fill;
        let path = div()
            .flex_shrink()
            .min_w_0()
            .h_full()
            .flex()
            .items_center()
            .justify_end()
            .overflow_hidden()
            .relative()
            .child(row)
            .child(
                canvas(
                    move |b, _, _| {
                        measure_room.set((measure_room.get().0, f32::from(b.size.width)))
                    },
                    move |b, _, w, _| {
                        let (content, room) = edge.get();
                        if content > room + 0.5 {
                            // Round at its start, as the track is.
                            let round = px(radius::BUTTON);
                            let start = Bounds::new(
                                b.origin,
                                extent(px(32.).min(b.size.width / 2.), b.size.height),
                            );
                            let colours = linear_gradient(
                                90.,
                                linear_color_stop(fade, 0.),
                                linear_color_stop(fade.opacity(0.), 1.),
                            );
                            w.paint_quad(fill(start, colours).corner_radii(Corners {
                                top_left: round,
                                bottom_left: round,
                                ..Corners::default()
                            }));
                        }
                    },
                )
                .absolute()
                .size_full(),
            );
        track
            .child(path)
            // The track beside the folders asks for the location too.
            .child(
                div()
                    .id(ElementId::Name(format!("{id}-blank").into()))
                    .flex_1()
                    .h_full()
                    .when_some(on_edit, |blank, edit| {
                        blank.on_click(move |_, window, cx| edit(window, cx))
                    }),
            )
    }
}

impl RenderOnce for PathBar {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        self.build(&style)
    }
}
