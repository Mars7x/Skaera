//! What opens over the page: an event's card and the one adding an event,
//! a calendar's colours, the dialogs, and the menus and months their
//! choosers open.

use crate::data::{ALERTS, clock};
use crate::draft::Draft;
use crate::{Card, Choice, Diary, Open, bar, noted};
use skaera::widgets::calendar::{Date, DateTime};
use skaera::widgets::icons::icon;
use skaera::widgets::menu::Align;
use skaera::widgets::motion::Phase;
use skaera::widgets::style::{ACCENT_NAMES, radius, space, text};
use skaera::widgets::{
    ActionRow, AlertDialog, Button, ButtonSize, Calendar, CalendarColour, ColourRow, ComboRow,
    Dialog, Entry, EntryRow, EventTime, Menu, MenuItem, Popover, PopoverMenu, PreferencesGroup,
    ResponseAppearance, ShortcutsDialog, ShortcutsItem, ShortcutsSection, Style, SwitchRow,
};
use skaera::{
    AnyElement, Bounds, Context, Div, Focusable, FontWeight, SharedString, Stateful, Window, div,
    prelude::*, px,
};
use std::cell::Cell;
use std::rc::Rc;

/// "Tuesday, December 22".
fn day(date: Date) -> String {
    date.strftime("%A, %B %-d").to_string()
}

/// "Tue, Dec 22".
fn short_day(date: Date) -> String {
    date.strftime("%a, %b %-d").to_string()
}

impl Diary {
    /// The card about an event, or adding one.
    pub fn card(&self, style: &Style, cx: &mut Context<Self>) -> Option<Popover> {
        let what = self.card.what?;
        let popover = Popover::new("card")
            .anchor(self.card.from)
            .align(Align::Center)
            .beside()
            .open(self.card.open)
            .held(self.choosing.open)
            .on_close(Self::act(cx, |diary, _, _| diary.card.open = false));
        Some(match what {
            Card::Event(id) => popover
                .label("Event")
                .width(320.)
                .children(self.details(id, style, cx)),
            Card::Add => popover
                .label("New event")
                .width(340.)
                .map(|popover| match &self.quick {
                    Some(draft) => popover.initial_focus(&draft.title.focus_handle(cx)),
                    None => popover,
                })
                .children(self.adding(style, cx)),
        })
    }

    /// A button filling its share of a card's foot.
    fn foot(
        &self,
        id: &'static str,
        button: Button,
        style: &Style,
        cx: &Context<Self>,
        act: impl Fn(&mut Diary, &mut Window, &mut Context<Diary>) + 'static,
    ) -> Stateful<Div> {
        let act = Self::act(cx, act);
        let button = button
            .size(ButtonSize::Small)
            .on_click(move |_, window, cx| act(window, cx))
            .build(style)
            .flex_1();
        self.ring.control(button, id.into(), radius::BUTTON, cx)
    }

    fn details(&self, id: usize, style: &Style, cx: &Context<Self>) -> Vec<AnyElement> {
        // Gone, as its card fades.
        let Some(entry) = self.entry(id) else {
            return Vec::new();
        };
        let source = &self.sources[entry.calendar];
        let small = |words: String| {
            div()
                .text_size(text::SECONDARY.px())
                .line_height(text::SECONDARY.line_px())
                .font_weight(FontWeight::NORMAL)
                .text_color(style.muted)
                .child(words)
        };
        let line = |name: &'static str, words: Div| {
            div()
                .flex()
                .items_start()
                .gap(px(space::M))
                .child(
                    div()
                        .h(text::BODY.line_px())
                        .flex()
                        .items_center()
                        .text_color(style.muted)
                        .child(icon(name, 16.)),
                )
                .child(words.flex_1().min_w_0())
                .into_any_element()
        };
        let (first, last) = entry.days();
        let when = match entry.time {
            EventTime::AllDay { .. } if first == last => "All day".to_owned(),
            EventTime::AllDay { .. } => format!("Until {}", day(last)),
            EventTime::Timed { start, end } if first == last => {
                format!("{} to {}", clock(start), clock(end))
            }
            EventTime::Timed { start, end } => {
                format!("{} to {} on {}", clock(start), clock(end), day(end.date()))
            }
        };
        let head = div()
            .flex()
            .gap(px(space::M))
            .child(
                // As wide as the icons under it.
                div()
                    .w(px(16.))
                    .flex()
                    .justify_center()
                    .child(bar(source.colour, style)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(text::TITLE_4.px())
                            .line_height(text::TITLE_4.line_px())
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(entry.title.clone()),
                    )
                    .child(small(match source.own {
                        true => format!("{} calendar", source.name),
                        false => format!("{}, a subscribed calendar", source.name),
                    })),
            );
        let mut card = vec![head.into_any_element()];
        card.push(line("clock", div().child(day(first)).child(small(when))));
        if !entry.place.is_empty() {
            card.push(line("location", div().child(entry.place.clone())));
        }
        if entry.alert > 0 {
            card.push(line("alarm", div().child(ALERTS[entry.alert])));
        }
        if !entry.notes.is_empty() {
            card.push(line("notes", small(entry.notes.to_string())));
        }
        if source.own {
            let edit = Button::new("edit").label("Edit").icon("document-edit");
            let delete = Button::new("delete")
                .label("Delete")
                .icon("user-trash")
                .destructive();
            card.push(
                div()
                    .flex()
                    .gap(px(space::S))
                    .child(self.foot("edit", edit, style, cx, move |diary, window, cx| {
                        diary.edit(Some(id), window, cx);
                    }))
                    .child(self.foot("delete", delete, style, cx, move |diary, _, _| {
                        diary.show_dialog(Open::Delete(id));
                    }))
                    .into_any_element(),
            );
        }
        card
    }

    /// An event in full, as a phone has it: what the card says, with room.
    fn event_sheet(
        &self,
        id: usize,
        phase: Phase,
        style: &Style,
        close: impl Fn(&mut Window, &mut skaera::App) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(entry) = self.entry(id) else {
            return div().into_any_element();
        };
        let source = &self.sources[entry.calendar];
        let (first, last) = entry.days();
        let dates = match first == last {
            true => day(first),
            false => format!("{} to {}", day(first), day(last)),
        };
        let times = match entry.time {
            EventTime::AllDay { .. } => "All day".to_owned(),
            EventTime::Timed { start, end } => format!("{} to {}", clock(start), clock(end)),
        };
        let head = div()
            .flex()
            .gap(px(space::M))
            .child(
                bar(source.colour, style),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(text::TITLE_3.px())
                            .line_height(text::TITLE_3.line_px())
                            .font_weight(FontWeight::BOLD)
                            .child(entry.title.clone()),
                    )
                    .child(div().pt(px(space::XS)).child(dates))
                    .child(div().text_color(style.muted).child(times)),
            );
        let said = |words: SharedString| {
            div().text_color(style.muted).child(words)
        };
        let options = PreferencesGroup::new()
            .row(
                ActionRow::new("Calendar")
                    .suffix(said(source.name.into()))
                    .build(style),
            )
            .row(
                ActionRow::new("Alert")
                    .suffix(said(ALERTS[entry.alert].into()))
                    .build(style),
            );
        let words = |heading: &'static str, words: SharedString| {
            PreferencesGroup::new()
                .heading(heading)
                .row(div().py(px(space::M)).child(words))
                .build(style)
        };
        let delete = Button::new("delete")
            .label("Delete event")
            .icon("user-trash")
            .destructive();
        let content = div()
            .flex()
            .flex_col()
            .gap(px(space::XL))
            .child(head)
            .children(self.slice(entry, style))
            .when(!entry.place.is_empty(), |sheet| {
                sheet.child(words("Location", entry.place.clone()))
            })
            .child(options.build(style))
            .when(!entry.notes.is_empty(), |sheet| {
                sheet.child(words("Notes", entry.notes.clone()))
            })
            .when(source.own, |sheet| {
                sheet.child(div().flex().child(self.foot(
                    "delete",
                    delete,
                    style,
                    cx,
                    move |diary, _, _| diary.show_dialog(Open::Delete(id)),
                )))
            });
        Dialog::new("event-sheet")
            .title("Event")
            .cancel("Close")
            .when(source.own, |sheet| {
                sheet
                    .action("edit", "Edit", ResponseAppearance::Default)
                    .on_action(Self::act(cx, move |diary, window, cx| {
                        diary.edit(Some(id), window, cx)
                    }))
            })
            .focus_ring(&self.ring)
            .phase(phase)
            .on_close(close)
            .child(content)
            .into_any_element()
    }

    /// The part of its day an event has, an hour either side of it: not for
    /// one so long there'd be nothing round it to see.
    fn slice(&self, entry: &crate::data::Entry, style: &Style) -> Option<Div> {
        const HOUR: f32 = 32.;
        let EventTime::Timed { start, end } = entry.time else {
            return None;
        };
        let past = |time: DateTime| f32::from(time.hour()) + f32::from(time.minute()) / 60.;
        let (from, to) = (past(start), past(end));
        if start.date() != end.date() || to - from > 4. {
            return None;
        }
        let source = &self.sources[entry.calendar];
        let first = from.ceil() as i32 - 1;
        let last = to.floor() as i32 + 1;
        let above = f32::from(text::CAPTION.line_px()) / 2.;
        let hours = (first.max(0)..=last.min(24)).map(|hour| {
            div()
                .absolute()
                .top(px((hour - first) as f32 * HOUR))
                .left_0()
                .right_0()
                .flex()
                .items_center()
                .gap(px(space::S))
                .child(
                    div()
                        .w(px(44. * text::scale()))
                        .text_right()
                        .text_size(text::CAPTION.px())
                        .line_height(text::CAPTION.line_px())
                        .text_color(style.muted)
                        .child(format!("{:02}:00", hour % 24)),
                )
                .child(div().flex_1().h(px(1.)).bg(style.divider))
        });
        let block = div()
            .absolute()
            .top(px((from - first as f32) * HOUR + above + 1.))
            .h(px((to - from) * HOUR - 1.))
            .left(px(44. * text::scale() + space::M))
            .right_0()
            .px(px(space::S))
            .rounded(px(radius::CONTROL))
            .overflow_hidden()
            .bg(source.colour.colour(style).opacity(0.35))
            .flex()
            .items_center()
            .text_size(text::CAPTION.px())
            .line_height(text::CAPTION.line_px())
            .child(div().text_fade().child(entry.title.clone()));
        Some(
            div()
                .p(px(space::M))
                .rounded(px(radius::ROW))
                .bg(style.sidebar)
                .child(
                    div()
                        .relative()
                        .h(px((last - first) as f32 * HOUR + above * 2.))
                        .children(hours)
                        .child(block),
                ),
        )
    }

    /// A start or end time's field.
    fn time_field(
        &self,
        id: &'static str,
        draft: &Draft,
        end: bool,
        style: &Style,
        cx: &mut Context<Self>,
    ) -> Div {
        let field = if end { &draft.to } else { &draft.from };
        div().flex_none().w(px(76. * text::scale())).child(
            Entry::new(id, field.clone())
                .focus_ring(&self.ring)
                .build(style, cx),
        )
    }

    fn adding(&self, style: &Style, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(draft) = &self.quick else {
            return Vec::new();
        };
        let time = draft.time(cx);
        let title = Entry::new("quick-title", draft.title.clone())
            .focus_ring(&self.ring)
            .build(style, cx);
        let when = div()
            .flex()
            .items_center()
            .gap(px(space::S))
            .child(div().flex_1().child(short_day(draft.first)))
            .child(self.time_field("quick-from", draft, false, style, cx))
            .child(div().text_color(style.muted).child("to"))
            .child(self.time_field("quick-to", draft, true, style, cx));
        let from = Rc::new(Cell::new(Bounds::default()));
        let bounds = from.clone();
        let chooser = Button::new("quick-calendar")
            .size(ButtonSize::Small)
            .label(self.sources[draft.calendar].name)
            .chevron(true)
            .on_click(Self::on(cx, move |diary, _| {
                diary.choosing.show(Choice::Calendar, bounds.get());
            }))
            .build(style)
            .aria_label(format!("Calendar: {}", self.sources[draft.calendar].name));
        let chooser = self
            .ring
            .control(chooser, "quick-calendar".into(), radius::BUTTON, cx);
        let calendar = div()
            .flex()
            .items_center()
            .child(div().flex_1().child("Calendar"))
            .child(noted(chooser, &from));
        let more = Button::new("more").label("More options");
        let add = Button::new("add")
            .label("Add event")
            .primary()
            .disabled(time.is_err());
        let foot = div()
            .flex()
            .gap(px(space::S))
            .child(self.foot("more", more, style, cx, |diary, window, cx| {
                diary.edit(None, window, cx);
            }))
            .child(self.foot("add", add, style, cx, Diary::save));
        let mut card = vec![title.into_any_element(), when.into_any_element()];
        if let Err(wrong) = time {
            card.push(self.wrong(wrong, style).into_any_element());
        }
        card.push(calendar.into_any_element());
        card.push(foot.into_any_element());
        card
    }

    /// What's wrong with what's typed.
    fn wrong(&self, words: &'static str, style: &Style) -> Stateful<Div> {
        div()
            .id("wrong")
            .role(skaera::Role::Alert)
            .aria_label(words)
            .text_size(text::SECONDARY.px())
            .text_color(style.error)
            .child(words)
    }

    pub fn colour_card(
        &self,
        at: usize,
        style: &Style,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = style.clone();
        let row = ACCENT_NAMES.iter().enumerate().fold(
            ColourRow::new("colour", self.sources[at].name, self.colour),
            |row, (accent, name)| row.swatch(*name, CalendarColour::Accent(accent).colour(style)),
        );
        let row = row
            .stacked(true)
            .custom_open(self.mixing)
            .focus_ring(&self.ring)
            .on_custom(Self::on(cx, |diary, &open| diary.mixing = open))
            .on_change(Self::on(cx, move |diary, &colour| {
                diary.colour = colour;
                diary.sources[at].colour = CalendarColour::of(colour, &palette);
            }))
            .build(style, window, cx);
        // The card has room round it already, and the row more of its own.
        div().mt(px(-space::L)).mb(px(-space::M)).child(row).into_any_element()
    }

    pub fn dialog(
        &self,
        open: Open,
        phase: Phase,
        style: &Style,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let close = Self::act(cx, |diary, window, _| diary.close_dialog(window));
        match open {
            Open::Edit => self.editor(phase, style, close, cx),
            Open::Delete(id) => {
                let title = self.entry(id).map(|entry| entry.title.clone());
                let title = title.unwrap_or_default();
                let answer = cx.entity().downgrade();
                AlertDialog::new("delete-event", format!("Delete “{title}”?"))
                    .body("It will be gone from its calendar. This can’t be undone.")
                    .response("cancel", "Cancel", ResponseAppearance::Default)
                    .response("delete", "Delete", ResponseAppearance::Destructive)
                    .focus_ring(&self.ring)
                    .phase(phase)
                    .on_response(move |response, _, cx| {
                        if response == "delete" {
                            let _ = answer.update(cx, |diary, cx| {
                                diary.delete(id);
                                cx.notify();
                            });
                        }
                    })
                    .on_close(close)
                    .into_any_element()
            }
            Open::Event(id) => self.event_sheet(id, phase, style, close, cx),
            Open::Calendars => Dialog::new("calendars-sheet")
                .title("Calendars")
                .focus_ring(&self.ring)
                .phase(phase)
                .on_close(close)
                .child(self.calendars(style, window, cx))
                .into_any_element(),
            Open::Shortcuts => {
                let going = ShortcutsSection::new("Getting about")
                    .item(ShortcutsItem::new("Month", "ctrl-1"))
                    .item(ShortcutsItem::new("Week", "ctrl-2"))
                    .item(ShortcutsItem::new("Agenda", "ctrl-3"))
                    .item(ShortcutsItem::new("Today", "ctrl-t"))
                    .item(ShortcutsItem::new("Month or week before", "pageup"))
                    .item(ShortcutsItem::new("Month or week after", "pagedown"))
                    .item(ShortcutsItem::new("Search", "ctrl-f"))
                    .item(ShortcutsItem::new("Sidebar", "ctrl-b"));
                let events = ShortcutsSection::new("Events")
                    .item(ShortcutsItem::new("Open an event", "enter"))
                    .item(ShortcutsItem::new("Add an event, on a day of the week", "enter"));
                ShortcutsDialog::new("shortcuts")
                    .sections([going, events])
                    .focus_ring(&self.ring)
                    .phase(phase)
                    .on_close(close)
                    .into_any_element()
            }
        }
    }

    fn editor(
        &self,
        phase: Phase,
        style: &Style,
        close: impl Fn(&mut Window, &mut skaera::App) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(draft) = &self.editing else {
            return div().into_any_element();
        };
        let time = draft.time(cx);
        let words = PreferencesGroup::new()
            .row(
                EntryRow::new("edit-title", draft.title.clone())
                    .title("Title")
                    .focus_ring(&self.ring)
                    .build(style, cx),
            )
            .row(
                EntryRow::new("edit-place", draft.place.clone())
                    .title("Location")
                    .focus_ring(&self.ring)
                    .build(style, cx),
            );
        let all_day = SwitchRow::new("all-day-switch", "All day", draft.all_day)
            .on_toggle(Self::on(cx, |diary, &on| {
                if let Some(draft) = &mut diary.editing {
                    draft.all_day = on;
                }
            }))
            .build(style);
        let starts = self.when_row(draft, false, None, style, cx);
        let ends = self.when_row(draft, true, time.err(), style, cx);
        let when = PreferencesGroup::new().row(all_day).row(starts).row(ends);
        let calendar = self.combo(
            Choice::Calendar,
            "Calendar",
            self.sources[draft.calendar].name,
            style,
            cx,
        );
        let alert = self.combo(Choice::Alert, "Alert", ALERTS[draft.alert], style, cx);
        let rest = PreferencesGroup::new().row(calendar).row(alert);
        let (title, action) = match draft.id {
            Some(_) => ("Edit event", "Save"),
            None => ("New event", "Add"),
        };
        Dialog::new("editor")
            .title(title)
            .cancel("Cancel")
            .action("save", action, ResponseAppearance::Suggested)
            .action_enabled(time.is_ok())
            .on_action(Self::act(cx, Diary::save))
            .content_width(460.)
            .initial_focus(&draft.title.focus_handle(cx))
            .focus_ring(&self.ring)
            .phase(phase)
            .on_close(close)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(space::L))
                    .child(words.build(style))
                    .child(when.build(style))
                    .child(rest.build(style)),
            )
            .into_any_element()
    }

    /// The day an event starts or ends, which opens a month, and its time.
    fn when_row(
        &self,
        draft: &Draft,
        end: bool,
        wrong: Option<&'static str>,
        style: &Style,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (title, date) = match end {
            false => ("Starts", draft.first),
            true => ("Ends", draft.last),
        };
        let (id, field) = match end {
            false => ("first-day", "edit-from"),
            true => ("last-day", "edit-to"),
        };
        let from = Rc::new(Cell::new(Bounds::default()));
        let bounds = from.clone();
        let button = Button::new(id)
            .size(ButtonSize::Small)
            .label(short_day(date))
            .chevron(true)
            .on_click(Self::on(cx, move |diary, _| {
                diary.picked = date;
                diary.picking.show(end, bounds.get());
            }))
            .build(style)
            .aria_label(format!("{title}: {}", day(date)));
        let button = self.ring.control(button, id.into(), radius::BUTTON, cx);
        let time = (!draft.all_day).then(|| self.time_field(field, draft, end, style, cx));
        ActionRow::new(title)
            .when_some(wrong, |row, wrong| {
                row.subtitle(wrong).subtitle_colour(style.error)
            })
            .suffix(
                div()
                    .flex()
                    .items_center()
                    .gap(px(space::S))
                    .child(noted(button, &from))
                    .children(time),
            )
            .build(style)
    }

    fn combo(
        &self,
        choice: Choice,
        title: &'static str,
        value: &'static str,
        style: &Style,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        ComboRow::new(format!("choose-{title}"), title, value)
            .open(self.choosing.open && self.choosing.what == Some(choice))
            .on_open(Self::on(cx, move |diary, &from| {
                diary.choosing.show(choice, from);
            }))
            .build(style)
    }

    /// The menu a chooser opened.
    pub fn menu(&self, window: &Window, cx: &Context<Self>) -> Option<PopoverMenu> {
        let choice = self.choosing.what?;
        let draft = match self.open {
            Some(Open::Edit) => self.editing.as_ref()?,
            _ => self.quick.as_ref()?,
        };
        let item = |at: usize, name: &'static str, on: bool| {
            MenuItem::radio(format!("choice-{at}"), name, on).on_activate(Self::act(
                cx,
                move |diary, _, _| {
                    if let Some(draft) = diary.draft() {
                        match choice {
                            Choice::Calendar => draft.calendar = at,
                            Choice::Alert => draft.alert = at,
                        }
                    }
                },
            ))
        };
        let (label, items): (SharedString, Vec<MenuItem>) = match choice {
            Choice::Calendar => {
                let own = self.sources.iter().enumerate().filter(|(_, source)| source.own);
                let own = own.map(|(at, source)| item(at, source.name, draft.calendar == at));
                ("Calendar".into(), own.collect())
            }
            Choice::Alert => {
                let alerts = ALERTS.iter().enumerate();
                let alerts = alerts.map(|(at, name)| item(at, name, draft.alert == at));
                ("Alert".into(), alerts.collect())
            }
        };
        Some(
            PopoverMenu::new("choices", Menu::new().items(items))
                .label(label)
                .anchor(self.choosing.from)
                .open(self.choosing.open)
                .keyboard(window.focus_visible())
                .on_close(Self::act(cx, |diary, _, _| diary.choosing.open = false)),
        )
    }

    /// The month a day is picked from, in the dialog.
    pub fn picker(
        &self,
        style: &Style,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Popover> {
        let end = self.picking.what?;
        let draft = self.editing.as_ref()?;
        let month = Calendar::new("picker", self.picked)
            .today(self.today())
            .selected(Some(if end { draft.last } else { draft.first }))
            .focus(&self.days)
            .focus_ring(&self.ring)
            .on_cursor(Self::on(cx, |diary, &date| diary.picked = date))
            .on_select(Self::on(cx, move |diary, &date| {
                if let Some(draft) = &mut diary.editing {
                    match end {
                        true => draft.last = date,
                        false => draft.start_on(date),
                    }
                }
                diary.picking.open = false;
            }))
            .build(style, window, cx);
        Some(
            Popover::new("picker-card")
                .label(if end { "Last day" } else { "First day" })
                .anchor(self.picking.from)
                .width(300.)
                .initial_focus(&self.days)
                .open(self.picking.open)
                .on_close(Self::act(cx, |diary, _, _| diary.picking.open = false))
                .child(month),
        )
    }
}
