//! An app's About dialog: its icon, name, version and what it is, over a
//! group of rows opening a page each: what's new, the system it runs on (to
//! copy into a bug report), and what it's built on. A page slides in whole
//! over the first, its title with it, which stays where it is and dims,
//! and slides away again on Back. Two fingers (or one on a touchscreen) going
//! right take it back with them, and going left bring back the page just
//! left ([`crate::navigation::swipe`]). At phone width it's a sheet.
//!
//! ```ignore
//! AboutDialog::new("about")
//!     .icon("app.svg")
//!     .name("Jellyfiche")
//!     .version(env!("CARGO_PKG_VERSION"))
//!     .tagline("A file manager")
//!     .release_notes(about::recent_changes(include_str!("../CHANGELOG.md"), 8, 1))
//!     .system_details(about::system_details("Jellyfiche 1.0", window, cx))
//!     .credits(credits)
//!     .on_close(|window, cx| ...)
//! ```
//!
//! The dialog keeps its own state (the page shown, the slide, the two
//! scroll positions) in an [`AboutState`], kept for it by the window under
//! its id while it's drawn, and so fresh each time it opens. An app that
//! moves between the pages itself (from its own keys) makes the state and
//! hands it over ([`AboutDialog::state`]).
//!
//! An app with a dialog surface of its own puts [`AboutDialog::build_body`]
//! in it instead of the whole dialog.
//!
//! Screen readers hear a modal dialog called "About {name}", whose name,
//! version, tagline and pages' words are all read; its rows are buttons
//! opening their pages, Back a button. Tab goes round the rows and buttons,
//! Enter and Space press them, Alt+Left (or the mouse's back button) goes back
//! from a page, and Escape closes the dialog.
//!
//! Debug selectors, for an `id` of `about`: `about` (the card), `about-main`
//! (the first page), `about-icon`, `about-version`, `about-rows`, the rows
//! `about-new`, `about-details` and `about-credits`, a page's
//! `about-page-{title}`, `about-back`, `about-system-details`,
//! `about-copy`, `about-report`, `about-credits-content`, `about-header-shadow` and
//! `about-close`.

use crate::collections::ScrollBar;
use crate::button::{Button, ButtonSize};
use crate::dialog::{Dialog, title};
use crate::focus::Ring;
use crate::icons::icon;
use crate::motion::{self, Glide, Phase};
use crate::navigation::SwipeState;
use crate::navigation::navigation_view::{dimmed, page_edge};
use crate::preferences::{ActionRow, INSET_ROW_RADIUS, PreferencesGroup, sheet_height};
use crate::style::{Style, radius, size, space, text};
use crate::window::{DIALOG_CLOSE_INSET, Look, close_button};
use skaera::prelude::*;
use skaera::{
    AnyElement, App, ClickEvent, ClipboardItem, Div, Entity, FontWeight, MouseButton,
    NavigationDirection, ScrollHandle, SharedString, Stateful, Window, div, img, point, px,
    relative,
};
use std::rc::Rc;

/// The dialog's corners: rounder than other dialogs', as its rows are.
pub const RADIUS: f32 = crate::style::radius::SURFACE;
/// How tall the dialog is, where the window has room.
pub const HEIGHT: f32 = 400.;
/// The icon's size, and at phone width.
pub const ICON: f32 = 96.;
pub const ICON_SHEET: f32 = 80.;

/// One release's notes, as What's new lists them: its version (or the
/// title of a part of the changes) and what changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: SharedString,
    pub items: Vec<SharedString>,
}

/// A group of credits: what the people or projects named did, and them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreditGroup {
    pub heading: SharedString,
    pub names: Vec<SharedString>,
}

impl CreditGroup {
    pub fn new(
        heading: impl Into<SharedString>,
        names: impl IntoIterator<Item = impl Into<SharedString>>,
    ) -> Self {
        CreditGroup {
            heading: heading.into(),
            names: names.into_iter().map(Into::into).collect(),
        }
    }
}

/// A page of the dialog, past its first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AboutPage {
    /// What's new: the release notes.
    ReleaseNotes,
    /// System details, with Copy.
    Details,
    /// Credits.
    Credits,
}

impl AboutPage {
    /// What ends its row's id (and its debug selector) after the dialog's:
    /// `about-new` for a dialog called `about`.
    pub fn suffix(self) -> &'static str {
        match self {
            AboutPage::ReleaseNotes => "new",
            AboutPage::Details => "details",
            AboutPage::Credits => "credits",
        }
    }

    /// Its title, on its row and over the page.
    pub fn title(self) -> &'static str {
        match self {
            AboutPage::ReleaseNotes => "What’s new",
            AboutPage::Details => "System details",
            AboutPage::Credits => "Credits",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            AboutPage::ReleaseNotes => "document-open-recent",
            AboutPage::Details => "help-about",
            AboutPage::Credits => "system-users",
        }
    }
}

/// The dialog's own state: the page shown, the one sliding away, the
/// slide, and where each of its two scrolling areas is.
pub struct AboutState {
    page: Option<AboutPage>,
    leaving: Option<AboutPage>,
    /// The page Back left, for the mouse's forward button to return to.
    forward: Option<AboutPage>,
    slide: Glide,
    /// The fingers moving between the pages.
    swipe: SwipeState,
    /// The scrollbars of the first page and of the shown one.
    bars: (ScrollBar, ScrollBar),
    /// The first page's scrolling.
    pub home_scroll: ScrollHandle,
    /// The shown page's scrolling, back at the top each time one opens.
    pub page_scroll: ScrollHandle,
}

impl Default for AboutState {
    fn default() -> Self {
        Self::new()
    }
}

impl AboutState {
    /// On the first page, scrolled to its top.
    pub fn new() -> Self {
        Self::with_scrolls(ScrollHandle::new(), ScrollHandle::new())
    }

    /// On the first page, its areas scrolling through `home` and `page`:
    /// for an app that drives the scrolling itself, through handles of its
    /// own.
    pub fn with_scrolls(home: ScrollHandle, page: ScrollHandle) -> Self {
        AboutState {
            page: None,
            leaving: None,
            forward: None,
            slide: Glide::page(0.),
            swipe: SwipeState::default(),
            bars: Default::default(),
            home_scroll: home,
            page_scroll: page,
        }
    }

    /// The page shown; `None` for the first.
    pub fn page(&self) -> Option<AboutPage> {
        self.page
    }

    /// The page shown before this one, if any: on the first page again, the
    /// one just left, for the keyboard focus to return to its row.
    pub fn leaving(&self) -> Option<AboutPage> {
        self.leaving
    }

    /// The page the mouse's forward button returns to: the one Back left.
    pub fn forward(&self) -> Option<AboutPage> {
        self.forward
    }

    /// Shows `page` (`None`: the first), sliding when `animate`. A page
    /// opens at its top. Showing the page already shown does nothing.
    pub fn show(&mut self, page: Option<AboutPage>, animate: bool) {
        if page == self.page {
            return;
        }
        self.leaving = self.page;
        // Back keeps the page left for Forward; another page clears it.
        self.forward = if page.is_none() { self.page } else { None };
        self.page = page;
        self.slide
            .head_for(if page.is_some() { 1. } else { 0. }, animate);
        if page.is_some() {
            self.page_scroll.set_offset(point(px(0.), px(0.)));
        }
    }

    /// Shows `page`, which a swipe has brought to its place already: where it
    /// was scrolled to, too.
    fn arrive(&mut self, page: Option<AboutPage>) {
        let scrolled = self.page_scroll.offset();
        self.show(page, false);
        self.page_scroll.set_offset(scrolled);
    }
}

/// One line per detail, `label: value`, as Copy puts them on the clipboard.
pub fn details_text(details: &[(SharedString, SharedString)]) -> String {
    details
        .iter()
        .map(|(label, value)| format!("{label}: {value}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// What a bug report wants to know: the app and its version (`app`, such
/// as "Jellyfiche 1.0"), the Skaera version, desktop and session, system and kernel, the
/// window's scale, and light or dark.
pub fn system_details(
    app: impl Into<SharedString>,
    window: &Window,
    cx: &App,
) -> Vec<(SharedString, SharedString)> {
    // A Flatpak sees the host's release at /run/host; outside one, /etc.
    let os = ["/run/host/etc/os-release", "/etc/os-release"]
        .iter()
        .find_map(|path| std::fs::read_to_string(path).ok())
        .and_then(|release| {
            release.lines().find_map(|line| {
                line.strip_prefix("PRETTY_NAME=")
                    .map(|name| name.trim_matches('"').to_owned())
            })
        })
        .unwrap_or_else(|| "Unknown system".into());
    let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease")
        .map(|kernel| kernel.trim().to_owned())
        .unwrap_or_else(|_| "Unknown".into());
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_else(|_| "Unknown".into());
    let desktop = match std::env::var("XDG_SESSION_TYPE").as_deref() {
        Ok("wayland") => format!("{desktop} on Wayland"),
        Ok("x11") => format!("{desktop} on X11"),
        _ => desktop,
    };
    let scale = (window.scale_factor() * 100.).round();
    let light = cx.try_global::<Style>().is_some_and(|style| style.light);
    vec![
        ("Version".into(), app.into()),
        ("Skaera".into(), env!("CARGO_PKG_VERSION").into()),
        ("Desktop".into(), desktop.into()),
        ("System".into(), os.into()),
        ("Kernel".into(), kernel.into()),
        ("Display scale".into(), format!("{scale}%").into()),
        (
            "Appearance".into(),
            if light { "Light" } else { "Dark" }.into(),
        ),
    ]
}

/// Keep a Changelog's kinds of change: a release's parts under these
/// headings are one release, under its own heading.
const CHANGE_KINDS: [&str; 6] = ["Added", "Changed", "Deprecated", "Removed", "Fixed", "Security"];

/// Headings in a release with nothing that's new under them. They're for the
/// release's page, which `tools/release-notes` writes.
const NOT_CHANGES: [&str; 2] = ["Moving to this release", "Known problems"];

/// The releases in a changelog in Markdown, newest first, as it lists them.
///
/// Each heading with a list under it is one, the heading its title, and
/// each top-level item in the list one of its items, without its Markdown
/// (emphasis, code, links) and with its wrapped lines joined. A heading
/// with no list of its own (the document's title, or a release whose
/// changes come in parts under headings of their own) isn't one; Keep a
/// Changelog's kinds of change ("### Added", "### Fixed") are their
/// release's, under its heading. Items nested in another are left out, and so
/// is what's under "Moving to this release" and "Known problems".
pub fn parse_changelog(changelog: &str) -> Vec<Release> {
    let mut releases: Vec<Release> = Vec::new();
    // The last heading that isn't a kind of change, and the one whose list
    // is being read (with whether it's a kind of change).
    let mut release: Option<String> = None;
    let mut open: Option<(String, bool)> = None;
    let mut items: Vec<String> = Vec::new();
    // Whether the line before was part of an item: a top-level one (whose
    // wrapped lines join it), or one nested in it (left out).
    let mut in_item = false;
    let mut nested = false;
    let mut close = |open: &mut Option<(String, bool)>, items: &mut Vec<String>| {
        let Some((heading, kind)) = open.take() else {
            items.clear();
            return;
        };
        if items.is_empty() {
            return;
        }
        let found: Vec<SharedString> = items.drain(..).map(|item| plain(&item).into()).collect();
        match releases.last_mut() {
            Some(last) if kind && last.version.as_ref() == plain(&heading) => {
                last.items.extend(found)
            }
            _ => releases.push(Release {
                version: plain(&heading).into(),
                items: found,
            }),
        }
    };
    for line in changelog.lines() {
        let indent = line.len() - line.trim_start().len();
        let trimmed = line.trim();
        if let Some(heading) = trimmed
            .strip_prefix('#')
            .map(|rest| rest.trim_start_matches('#'))
            .filter(|rest| rest.starts_with(' '))
            .map(str::trim)
        {
            close(&mut open, &mut items);
            in_item = false;
            nested = false;
            let heading = heading.trim_start_matches('[').replacen(']', "", 1);
            // With no heading open, the list that follows is dropped.
            if NOT_CHANGES
                .iter()
                .any(|other| other.eq_ignore_ascii_case(&heading))
            {
                continue;
            }
            let kind = CHANGE_KINDS
                .iter()
                .any(|kind| kind.eq_ignore_ascii_case(&heading));
            open = match (&release, kind) {
                (Some(release), true) => Some((release.clone(), true)),
                _ => {
                    release = Some(heading.clone());
                    Some((heading, false))
                }
            };
            continue;
        }
        let bullet = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "));
        match bullet {
            Some(item) if indent < 2 => {
                items.push(item.to_owned());
                in_item = true;
                nested = false;
            }
            Some(_) => nested = in_item,
            None if trimmed.is_empty() => {
                in_item = false;
                nested = false;
            }
            None if in_item && !nested => {
                if let Some(item) = items.last_mut() {
                    item.push(' ');
                    item.push_str(trimmed);
                }
            }
            None => {}
        }
    }
    close(&mut open, &mut items);
    releases
}

/// The newest `releases` in a changelog ([`parse_changelog`]), each with
/// its first `items`: for What's new.
pub fn recent_changes(changelog: &str, releases: usize, items: usize) -> Vec<Release> {
    parse_changelog(changelog)
        .into_iter()
        .take(releases)
        .map(|mut release| {
            release.items.truncate(items);
            release
        })
        .collect()
}

/// `markdown` as plain text: emphasis and code marks gone, links their
/// text alone.
fn plain(markdown: &str) -> String {
    let mut out = String::with_capacity(markdown.len());
    let mut rest = markdown;
    while let Some(c) = rest.chars().next() {
        // A link, `[text](target)`: its text.
        if c == '['
            && let Some(close) = rest.find("](")
            && let Some(end) = rest[close..].find(')')
        {
            out.push_str(&plain(&rest[1..close]));
            rest = &rest[close + end + 1..];
            continue;
        }
        if rest.starts_with("__") {
            rest = &rest[2..];
            continue;
        }
        if !matches!(c, '*' | '`') {
            out.push(c);
        }
        rest = &rest[c.len_utf8()..];
    }
    out
}

type Handler = Rc<dyn Fn(&mut Window, &mut App) + 'static>;
type PageHandler = Rc<dyn Fn(&Option<AboutPage>, &mut Window, &mut App) + 'static>;
type CopyHandler = Rc<dyn Fn(&SharedString, &mut Window, &mut App) + 'static>;
type ScrollArea =
    Rc<dyn Fn(Option<AboutPage>, Stateful<Div>, &ScrollHandle, &mut Window, &mut App) -> AnyElement>;

/// An app's About dialog ([the module](self)). As an element it's a
/// [`Dialog`] over the dimmed window, with a close button in its corner.
#[derive(IntoElement)]
pub struct AboutDialog {
    id: SharedString,
    icon: Option<AnyElement>,
    name: SharedString,
    title: Option<SharedString>,
    version: SharedString,
    tagline: Option<SharedString>,
    developer: Option<SharedString>,
    releases: Vec<Release>,
    details: Vec<(SharedString, SharedString)>,
    credits: Vec<CreditGroup>,
    legal: Option<SharedString>,
    report: Option<SharedString>,
    sheet: bool,
    touch: bool,
    keyboard: bool,
    animate: Option<bool>,
    height: Option<f32>,
    phase: Phase,
    palette: Option<Style>,
    state: Option<Entity<AboutState>>,
    scroll_area: Option<ScrollArea>,
    on_page: Option<PageHandler>,
    on_copy: Option<CopyHandler>,
    on_close: Option<Handler>,
    /// Each page has a close button at its corner, going with it.
    closes: bool,
    ring: Option<Ring>,
}

/// `text`, read by screen readers as a label known by `id`.
fn spoken(id: String, text: impl Into<SharedString>) -> skaera::Text {
    skaera::Text::new(SharedString::from(id).into(), text.into())
}

impl AboutDialog {
    /// The dialog called `id`, which must be unique in the window.
    pub fn new(id: impl Into<SharedString>) -> Self {
        AboutDialog {
            id: id.into(),
            icon: None,
            name: SharedString::default(),
            title: None,
            version: SharedString::default(),
            tagline: None,
            developer: None,
            releases: Vec::new(),
            details: Vec::new(),
            credits: Vec::new(),
            legal: None,
            report: None,
            sheet: false,
            touch: false,
            keyboard: true,
            animate: None,
            height: None,
            phase: Phase::SHOWN,
            palette: None,
            state: None,
            scroll_area: None,
            on_page: None,
            on_copy: None,
            on_close: None,
            closes: false,
            ring: None,
        }
    }

    /// The window's focus ring, round its rows and buttons while they have
    /// the keyboard focus. (An app putting [`AboutDialog::build_body_with`]
    /// in its own dialog rings them itself.)
    pub fn focus_ring(mut self, ring: &Ring) -> Self {
        self.ring = Some(ring.clone());
        self
    }

    /// The app's icon, from its asset source (`"app.svg"`) or a file.
    pub fn icon(mut self, path: impl Into<SharedString>) -> Self {
        self.icon = Some(img(path.into()).size_full().into_any_element());
        self
    }

    /// The app's icon, drawn by the app: it fills the icon's square.
    pub fn icon_element(mut self, icon: impl IntoElement) -> Self {
        self.icon = Some(icon.into_any_element());
        self
    }

    /// The app's name, under its icon.
    pub fn name(mut self, name: impl Into<SharedString>) -> Self {
        self.name = name.into();
        self
    }

    /// What screen readers call the dialog: "About {name}" unless given.
    /// It isn't drawn, as the name is there under the icon.
    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// The app's version, in small print under its tagline.
    pub fn version(mut self, version: impl Into<SharedString>) -> Self {
        self.version = version.into();
        self
    }

    /// What the app is, in a line under its name.
    pub fn tagline(mut self, tagline: impl Into<SharedString>) -> Self {
        self.tagline = Some(tagline.into());
        self
    }

    /// Who made it, first on Credits.
    pub fn developer(mut self, developer: impl Into<SharedString>) -> Self {
        self.developer = Some(developer.into());
        self
    }

    /// What's new, newest first ([`recent_changes`] reads them from a
    /// changelog). Without any, there's no What's new.
    pub fn release_notes(mut self, releases: impl IntoIterator<Item = Release>) -> Self {
        self.releases.extend(releases);
        self
    }

    /// The system details, as labels and values ([`system_details`]).
    /// Without any, there's no System details.
    pub fn system_details(
        mut self,
        details: impl IntoIterator<Item = (impl Into<SharedString>, impl Into<SharedString>)>,
    ) -> Self {
        self.details
            .extend(details.into_iter().map(|(label, value)| (label.into(), value.into())));
        self
    }

    /// What the app is built on, by what each part does.
    pub fn credits(mut self, credits: impl IntoIterator<Item = CreditGroup>) -> Self {
        self.credits.extend(credits);
        self
    }

    /// Where problems are reported (a web address): a button beside Copy on
    /// System details opens it.
    pub fn report_problems_at(mut self, address: impl Into<SharedString>) -> Self {
        self.report = Some(address.into());
        self
    }

    /// A line of small print at the foot of Credits: the licence.
    pub fn legal(mut self, legal: impl Into<SharedString>) -> Self {
        self.legal = Some(legal.into());
        self
    }

    /// A sheet, at phone width.
    pub fn sheet(mut self, sheet: bool) -> Self {
        self.sheet = sheet;
        self
    }

    /// Sized for a touchscreen.
    pub fn touch(mut self, touch: bool) -> Self {
        self.touch = touch;
        self
    }

    /// Whether Enter and Space on a focused row or button press it, as
    /// they do unless an app's own keys already handle its focused
    /// controls.
    pub fn keyboard(mut self, keyboard: bool) -> Self {
        self.keyboard = keyboard;
        self
    }

    /// Whether the pages slide, for an app with its own motion setting; the
    /// desktop's ([`motion::animate`]) otherwise.
    pub fn animate(mut self, animate: bool) -> Self {
        self.animate = Some(animate);
        self
    }

    /// How tall it is, past its header and pages; worked out from the
    /// window otherwise ([`HEIGHT`], or a sheet's height).
    pub fn height(mut self, height: f32) -> Self {
        self.height = Some(height);
        self
    }

    /// How far through opening or closing it is ([`Dialog::phase`]).
    pub fn phase(mut self, phase: Phase) -> Self {
        self.phase = phase;
        self
    }

    /// The colours to draw it in; otherwise the [`Style`] global's.
    pub fn palette(mut self, style: &Style) -> Self {
        self.palette = Some(style.clone());
        self
    }

    /// The state to show and keep its pages in, for an app that moves
    /// between them itself; otherwise the window keeps one for it.
    pub fn state(mut self, state: Entity<AboutState>) -> Self {
        self.state = Some(state);
        self
    }

    /// Makes each page's area (`None` for the first page) scroll, through
    /// the handle given: for an app with scrolling of its own, and a
    /// scrollbar to lay beside it. The area scrolls plainly otherwise.
    pub fn scroll_area(
        mut self,
        area: impl Fn(Option<AboutPage>, Stateful<Div>, &ScrollHandle, &mut Window, &mut App) -> AnyElement
        + 'static,
    ) -> Self {
        self.scroll_area = Some(Rc::new(area));
        self
    }

    /// What happens after a row or Back shows a page (`None`: the first).
    pub fn on_page(
        mut self,
        handler: impl Fn(&Option<AboutPage>, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_page = Some(Rc::new(handler));
        self
    }

    /// What happens after Copy has put the details on the clipboard (given
    /// what it put there): a notice, say.
    pub fn on_copy(mut self, handler: impl Fn(&SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.on_copy = Some(Rc::new(handler));
        self
    }

    /// What the close button, Escape and a press on the scrim do.
    pub fn on_close(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(handler));
        self
    }

    /// The pages it has, in order.
    fn pages(&self) -> Vec<AboutPage> {
        [
            (!self.releases.is_empty()).then_some(AboutPage::ReleaseNotes),
            (!self.details.is_empty()).then_some(AboutPage::Details),
            (!self.credits.is_empty() || self.developer.is_some() || self.legal.is_some())
                .then_some(AboutPage::Credits),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    /// The first page: icon, name, tagline and version, over the rows.
    /// In the middle of the `room` there is.
    fn main(
        &mut self,
        room: f32,
        style: &Style,
        go: &impl Fn(Option<AboutPage>) -> Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>,
        wrap: &mut impl FnMut(&str, Stateful<Div>, f32, &App) -> Stateful<Div>,
        cx: &App,
    ) -> Div {
        let id = self.id.clone();
        let selector = |part: &str| {
            let selector = format!("{id}-{part}");
            move || selector
        };
        let rows: Vec<_> = self
            .pages()
            .into_iter()
            .map(|page| {
                let row_id = format!("{id}-{}", page.suffix());
                let click = go(Some(page));
                let row = ActionRow::new(page.title())
                    .inset(true)
                    .id(row_id.clone())
                    .prefix(icon(page.icon(), 16.).text_color(style.text))
                    .on_click(move |event, window, cx| click(event, window, cx))
                    .build(style);
                wrap(&row_id, row, INSET_ROW_RADIUS, cx)
            })
            .collect();
        div()
            .debug_selector(selector("main"))
            .min_h(px(room))
            .py(px(space::S))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .children(self.icon.take().map(|icon| {
                div()
                    .debug_selector(selector("icon"))
                    .flex_none()
                    .size(px(if self.sheet { ICON_SHEET } else { ICON }))
                    .mb(px(space::S))
                    .child(icon)
            }))
            .child(
                div()
                    .text_size(text::TITLE.px())
                    .line_height(text::TITLE.line_px())
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(spoken(format!("{id}-name"), self.name.clone())),
            )
            .children(self.tagline.clone().map(|tagline| {
                div()
                    .text_size(text::BODY.px())
                    .line_height(text::BODY.line_px())
                    .text_color(style.muted)
                    .font_weight(FontWeight::NORMAL)
                    .text_center()
                    .child(spoken(format!("{id}-tagline"), tagline))
            }))
            .when(!self.version.is_empty(), |main| {
                main.child(
                    div()
                        .debug_selector(selector("version"))
                        .mt(px(space::XS))
                        .text_size(text::CAPTION.px())
                        .line_height(text::CAPTION.line_px())
                        .text_color(style.muted)
                        .font_weight(FontWeight::NORMAL)
                        .child(spoken(
                            format!("{id}-version-label"),
                            format!("Version {}", self.version),
                        )),
                )
            })
            .when(!rows.is_empty(), |main| {
                main.child(
                    div()
                        .debug_selector(selector("rows"))
                        .w_full()
                        .mt(px(space::XL))
                        .child(PreferencesGroup::new().inset(true).rows(rows).build(style)),
                )
            })
    }

    /// A page's head: Back and its title, moving with it.
    fn head(
        &self,
        page: AboutPage,
        style: &Style,
        back: Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>,
        wrap: &mut impl FnMut(&str, Stateful<Div>, f32, &App) -> Stateful<Div>,
        cx: &App,
    ) -> Div {
        let id = format!("{}-back", self.id);
        let selector = id.clone();
        let button = Button::new(id.clone())
            .flat()
            .size(ButtonSize::Icon)
            .icon("go-previous")
            .label("Back")
            .shortcut("alt-left")
            .touch(self.touch)
            .on_click(move |event, window, cx| back(event, window, cx))
            .build(style)
            .debug_selector(move || selector);
        let tall = size::control_height(self.touch) + 2. * DIALOG_CLOSE_INSET;
        div()
            .flex_none()
            .h(px(tall))
            // Back's glyph lines up with the text below.
            .pl(px(space::L - 8.))
            .pr(px(tall))
            .flex()
            .items_center()
            .gap(px(space::XS))
            .child(wrap(&id, button, radius::control_highlight(self.touch), cx))
            .child(title(page.title()))
    }

    /// A page past the first: what it shows, under its head
    /// ([`AboutDialog::head`]).
    fn page(
        &self,
        page: AboutPage,
        style: &Style,
        wrap: &mut impl FnMut(&str, Stateful<Div>, f32, &App) -> Stateful<Div>,
        cx: &App,
    ) -> Div {
        let id = &self.id;
        let body = match page {
            AboutPage::ReleaseNotes => card(style).gap(px(space::L)).children(
                self.releases.iter().enumerate().map(|(r, release)| {
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(space::XS))
                        .child(
                            div()
                                .text_size(text::BODY.px())
                                .line_height(text::BODY.line_px())
                                .child(spoken(
                                    format!("{id}-release-{r}"),
                                    release.version.clone(),
                                )),
                        )
                        .children(release.items.iter().enumerate().map(|(i, item)| {
                            div()
                                .text_size(text::SECONDARY.px())
                                .line_height(text::SECONDARY.line_px())
                                .font_weight(FontWeight::NORMAL)
                                .text_color(style.muted)
                                .child(spoken(format!("{id}-release-{r}-{i}"), item.clone()))
                        }))
                }),
            ),
            AboutPage::Details => self.details_page(style, wrap, cx),
            AboutPage::Credits => self.credits_page(style),
        };
        let selector = format!("{id}-page-{}", page.title());
        div()
            .debug_selector(move || selector)
            .flex()
            .flex_col()
            .gap(px(space::M))
            .child(body)
    }

    /// The system details on a card, and Copy under them.
    fn details_page(
        &self,
        style: &Style,
        wrap: &mut impl FnMut(&str, Stateful<Div>, f32, &App) -> Stateful<Div>,
        cx: &App,
    ) -> Div {
        let id = &self.id;
        let copied: SharedString = details_text(&self.details).into();
        let on_copy = self.on_copy.clone();
        let keyboard = self.keyboard;
        let copy_id = format!("{id}-copy");
        let copy_selector = copy_id.clone();
        let copy = Button::new(copy_id.clone())
            .size(ButtonSize::Small)
            .icon("edit-copy")
            .label("Copy")
            .touch(self.touch)
            .on_click(move |event, window, cx| {
                if !keyboard && event.is_keyboard() {
                    return;
                }
                cx.stop_propagation();
                cx.write_to_clipboard(ClipboardItem::new_string(copied.to_string()));
                if let Some(on_copy) = &on_copy {
                    on_copy(&copied, window, cx);
                }
            })
            .build(style)
            .debug_selector(move || copy_selector);
        let report = self.report.clone().map(|address| {
            let report_id = format!("{id}-report");
            let selector = report_id.clone();
            let report = Button::new(report_id.clone())
                .size(ButtonSize::Small)
                .label("Report a problem")
                .touch(self.touch)
                .on_click(move |event, _, cx| {
                    if !keyboard && event.is_keyboard() {
                        return;
                    }
                    cx.stop_propagation();
                    cx.open_url(&address);
                })
                .build(style)
                .debug_selector(move || selector);
            wrap(&report_id, report, radius::BUTTON, cx)
        });
        let selector = format!("{id}-system-details");
        div()
            .flex()
            .flex_col()
            .gap(px(space::M))
            .child(
                div()
                    .debug_selector(move || selector)
                    .p(px(space::M))
                    .rounded(px(radius::SURFACE))
                    .bg(style.inset)
                    .text_size(text::SECONDARY.px())
                    .line_height(text::BODY.line_px())
                    .font_weight(FontWeight::NORMAL)
                    .flex()
                    .flex_col()
                    .gap(px(space::M))
                    .children(self.details.iter().enumerate().map(|(i, (label, value))| {
                        div()
                            .flex()
                            .gap(px(space::S))
                            .child(
                                div()
                                    .flex_none()
                                    .text_color(style.muted)
                                    .child(spoken(format!("{id}-detail-{i}"), label.clone())),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_right()
                                    .text_color(style.text)
                                    .child(spoken(format!("{id}-detail-{i}-value"), value.clone())),
                            )
                    })),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(space::S))
                    .children(report)
                    .child(wrap(&copy_id, copy, radius::BUTTON, cx)),
            )
    }

    /// Who made it and what it's built on, on a card, then its licence.
    fn credits_page(&self, style: &Style) -> Div {
        let id = &self.id;
        let credit = |key: String, heading: SharedString, names: Vec<SharedString>| {
            div()
                .flex()
                .flex_col()
                .gap(px(space::XS))
                .child(
                    div()
                        .text_size(text::SECONDARY.px())
                        .line_height(text::SECONDARY.line_px())
                        .font_weight(FontWeight::NORMAL)
                        .text_color(style.muted)
                        .child(spoken(format!("{id}-credit-{key}"), heading)),
                )
                .children(names.into_iter().enumerate().map(|(n, name)| {
                    div()
                        .text_size(text::BODY.px())
                        .line_height(text::BODY.line_px())
                        .child(spoken(format!("{id}-credit-{key}-{n}"), name))
                }))
        };
        let selector = format!("{}-credits-content", self.id);
        div()
            .debug_selector(move || selector)
            .flex()
            .flex_col()
            .gap(px(space::M))
            .when(self.developer.is_some() || !self.credits.is_empty(), |page| {
                let developer = self.developer.clone();
                let developer = developer
                    .map(|developer| credit("developer".into(), "Created by".into(), vec![developer]));
                let groups = self.credits.iter().enumerate();
                page.child(card(style).gap(px(space::L)).children(developer).children(groups.map(
                    |(g, group)| credit(g.to_string(), group.heading.clone(), group.names.clone()),
                )))
            })
            .children(self.legal.clone().map(|legal| {
                div()
                    .text_size(text::CAPTION.px())
                    .line_height(text::CAPTION.line_px())
                    .font_weight(FontWeight::NORMAL)
                    .text_color(style.muted)
                    .child(spoken(format!("{id}-legal"), legal))
            }))
    }

    /// What goes inside the dialog's card: its pages, with room at the top
    /// right for a close button of the app's. Each row and
    /// button is passed through `wrap` (for an app's focus ring) with its id
    /// and the corner radius a ring round it takes.
    pub fn build_body_with(
        mut self,
        style: &Style,
        window: &mut Window,
        cx: &mut App,
        mut wrap: impl FnMut(&str, Stateful<Div>, f32, &App) -> Stateful<Div>,
    ) -> Div {
        let id = self.id.clone();
        let animate = self.animate.unwrap_or_else(|| motion::animate(cx));
        let state = match self.state.clone() {
            Some(state) => state,
            None => window.use_keyed_state(
                SharedString::from(format!("{id}-about-state")),
                cx,
                |_, _| AboutState::new(),
            ),
        };
        let sheet = self.sheet;
        let (slid, sliding, shown, leaving, forward, home_scroll, page_scroll, (home_bar, page_bar), swipe) =
            state.update(cx, |state, _| {
                let rest = if state.page.is_some() { 1. } else { 0. };
                if !animate {
                    state.slide.head_for(rest, false);
                }
                let (slid, sliding) = state.slide.sample(motion::now());
                let tag = state.page.map_or("home", AboutPage::suffix);
                state.swipe.follow(&tag.into());
                (
                    slid,
                    sliding,
                    state.page,
                    state.leaving,
                    state.forward,
                    state.home_scroll.clone(),
                    state.page_scroll.clone(),
                    state.bars.clone(),
                    state.swipe.clone(),
                )
            });
        if sliding {
            motion::next_frame(window);
        }
        // How far in the page is: where it's slid to, less what the fingers
        // have uncovered, or with what they've brought of the one left.
        let swiped = swipe.offset();
        let depth = (slid - swiped).clamp(0., 1.);
        let moving = sliding || swiped != 0.;

        // The body keeps the keyboard focus while a row or Back that had it
        // goes from view with its page, so the dialog's keys (Escape, Tab,
        // Alt+Left) still come to it.
        let body_focus = window
            .use_keyed_state(
                SharedString::from(format!("{id}-about-focus")),
                cx,
                |_, cx| cx.focus_handle(),
            )
            .read(cx)
            .clone();
        // A row or Back shows its page, then tells the app.
        let (keyboard, on_page) = (self.keyboard, self.on_page.clone());
        let go = |page: Option<AboutPage>| -> Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)> {
            let (state, on_page) = (state.clone(), on_page.clone());
            let body_focus = body_focus.clone();
            Rc::new(
                move |event: &ClickEvent, window: &mut Window, cx: &mut App| {
                    if !keyboard && event.is_keyboard() {
                        return;
                    }
                    cx.stop_propagation();
                    if event.is_keyboard() {
                        window.focus(&body_focus);
                    }
                    state.update(cx, |state, _| state.show(page, animate));
                    window.refresh();
                    if let Some(on_page) = &on_page {
                        on_page(&page, window, cx);
                    }
                },
            )
        };

        // A swipe's page is in its place already.
        let arrive = |page: Option<AboutPage>| -> Handler {
            let (state, on_page) = (state.clone(), on_page.clone());
            Rc::new(move |window: &mut Window, cx: &mut App| {
                state.update(cx, |state, _| state.arrive(page));
                window.refresh();
                if let Some(on_page) = &on_page {
                    on_page(&page, window, cx);
                }
            })
        };
        let fingers = swipe.listen(
            shown.is_some().then(|| arrive(None)),
            forward.filter(|_| shown.is_none()).map(|page| arrive(Some(page))),
            true,
        );

        let scroll_area = self.scroll_area.clone();
        let scrolling = |page: Option<AboutPage>,
                         area: Stateful<Div>,
                         handle: &ScrollHandle,
                         window: &mut Window,
                         cx: &mut App| match &scroll_area {
            Some(scroll_area) => scroll_area(page, area, handle, window, cx),
            None => {
                let bar = if page.is_some() { &page_bar } else { &home_bar };
                let name = format!("{id}-{}-scrollbar", page.map_or("home", AboutPage::suffix));
                div()
                    .relative()
                    .size_full()
                    .child(area.overflow_y_scroll().track_scroll(handle))
                    .children(bar.overlay(handle.clone(), name, style))
                    .into_any_element()
            }
        };
        // Each page on a layer of its own, `x` of the width along.
        let layer = |x: f32| {
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(relative(x))
                .w_full()
                .flex()
                .flex_col()
        };
        // Over the page going under, so it takes no presses; the fingers
        // moving it are still heard.
        let shield = || div().absolute().inset_0().block_mouse_except_scroll();
        // The shadow content casts scrolled under the head.
        let shadow = |handle: &ScrollHandle| {
            let selector = format!("{id}-header-shadow");
            div()
                .debug_selector(move || selector)
                .absolute()
                .top_0()
                // From side to side: the dialog's round corners cut it.
                .left_0()
                .right_0()
                .h(px(14.))
                .child(
                    skaera::scroll_shadow_with_gradient(
                        SharedString::from(format!("{id}-header-shadow")),
                        handle.clone(),
                        skaera::ShadowEdge::Top,
                        skaera::ShadowEdge::Top.gradient(crate::window::shadow_colour(style)).dithered_over(style.fill),
                    )
                    .size_full(),
                )
        };
        // Each page's own close button: the one under waits in its place.
        let closes = self.closes.then(|| self.on_close.clone());
        let touch = self.touch;
        let close = |shown: bool| {
            let on_close = closes.clone()?;
            let close_id = format!("{id}-close{}", if shown { "" } else { "-under" });
            let selector = close_id.clone();
            let look = Look {
                touch,
                lit: true,
                still: false,
            };
            // Never focused (`window::round_button`): no ring.
            let button = close_button(SharedString::from(close_id), look, style)
                .debug_selector(move || selector)
                .on_click(move |_, window, cx| {
                    if let Some(close) = &on_close {
                        close(window, cx)
                    }
                });
            Some(
                div()
                    .absolute()
                    .top(px(DIALOG_CLOSE_INSET))
                    .right(px(DIALOG_CLOSE_INSET))
                    .child(button),
            )
        };
        let height = self.height.unwrap_or_else(|| {
            let viewport = window.viewport_size();
            let inset = window.client_inset().map_or(0., f32::from);
            let tall = f32::from(viewport.height) - 2. * inset;
            if sheet {
                sheet_height(tall)
            } else {
                HEIGHT.min(tall - 24.)
            }
        });
        // Cut to the dialog's own corners, so a page's edge is straight, as
        // everywhere.
        let mut stack = div().absolute().inset_0().overflow_hidden().rounded(px(RADIUS));
        if shown.is_none() || moving {
            let main = self.main(height - 2. * space::L, style, &go, &mut wrap, cx);
            let area = div()
                .id(SharedString::from(format!("{id}-home-scroll")))
                .size_full()
                .px(px(space::L))
                .py(px(space::L))
                // The slide and the scroll together put the page between
                // pixels: it's snapped once, as a whole.
                .child(crate::pixels::snapped(main));
            let layer = layer(0.)
                .child(scrolling(None, area, &home_scroll, window, cx))
                .child(shadow(&home_scroll))
                .children(close(shown.is_none()));
            let layer = dimmed(layer, depth, style);
            stack = stack.child(crate::pixels::snapped(
                layer.when(shown.is_some(), |layer| layer.child(shield())),
            ));
        }
        let page = shown
            .or(leaving.filter(|_| sliding))
            .or(forward.filter(|_| swiped < 0.));
        if let Some(page) = page {
            let head = self.head(page, style, go(None), &mut wrap, cx);
            let content = self.page(page, style, &mut wrap, cx);
            let area = div()
                .id(SharedString::from(format!("{id}-page-scroll")))
                .size_full()
                .px(px(space::L))
                .pb(px(space::L))
                .child(crate::pixels::snapped(content));
            stack = stack
                // What hides the page under it, and its shadow there.
                .when(moving, |stack| {
                    stack
                        .child(
                            div()
                                .absolute()
                                .top_0()
                                .bottom_0()
                                .right_0()
                                .left(relative(1. - depth))
                                .bg(style.main),
                        )
                        .child(page_edge(depth, style))
                })
                .child(crate::pixels::snapped(
                    layer(1. - depth)
                        .child(head)
                        .child(
                            div()
                                .relative()
                                .flex_1()
                                .min_h_0()
                                .child(scrolling(Some(page), area, &page_scroll, window, cx))
                                .child(shadow(&page_scroll)),
                        )
                        .children(close(shown.is_some()))
                        .when(shown.is_none(), |layer| layer.child(shield())),
                ));
        }
        // The mouse's back and forward buttons move between the pages.
        let (back_page, forward_page) = (go(None), state.read(cx).forward().map(|page| go(Some(page))));
        let back_key = go(None);
        let forward_key = forward_page.clone();
        div()
            .relative()
            .h(px(height))
            .text_color(style.text)
            .track_focus(&body_focus)
            // Alt+Left goes back from a page, and Alt+Right to the one left.
            .on_key_down(move |event, window, cx| {
                let stroke = &event.keystroke;
                let held = stroke.modifiers;
                if !keyboard || !held.alt || held.control || held.shift {
                    return;
                }
                let to = match stroke.key.as_str() {
                    "left" if shown.is_some() => Some(&back_key),
                    "right" if shown.is_none() => forward_key.as_ref(),
                    _ => None,
                };
                if let Some(to) = to {
                    to(&ClickEvent::Keyboard(skaera::KeyboardClickEvent::default()), window, cx);
                }
            })
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Back),
                move |_, window, cx| {
                    if shown.is_some() {
                        back_page(&ClickEvent::default(), window, cx);
                    }
                },
            )
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Forward),
                move |_, window, cx| {
                    if shown.is_none()
                        && let Some(forward) = &forward_page
                    {
                        forward(&ClickEvent::default(), window, cx);
                    }
                },
            )
            .child(fingers)
            .child(stack)
    }
}

impl RenderOnce for AboutDialog {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = match self.palette.take() {
            Some(style) => style,
            None => cx.global::<Style>().clone(),
        };
        // Frosted over a view that blurs: the glass palette, its fills
        // washes (the dialog's surface rule, `dialog::content_palette`).
        let style = crate::dialog::content_palette(&style);
        let (id, sheet, phase, touch) = (self.id.clone(), self.sheet, self.phase, self.touch);
        let label = self
            .title
            .clone()
            .unwrap_or_else(|| format!("About {}", self.name).into());
        let ring = self.ring.take();
        let on_close = self.on_close.clone();
        // A sheet is swiped down instead.
        self.closes = !sheet;
        let body = self
            .build_body_with(&style, window, cx, |id, element, radius, cx| match &ring {
                Some(ring) => ring.control(
                    element,
                    SharedString::from(id.to_string()).into(),
                    radius,
                    cx,
                ),
                None => element,
            });
        let drag = crate::preferences::dialog::header_drag_area(format!("{id}-header-drag"), touch);
        let mut dialog = Dialog::new(id)
            .label(label)
            .palette(&style)
            .sheet(sheet)
            .phase(phase)
            .p_0()
            .gap_0()
            .when(!sheet, |dialog| dialog.rounded(px(RADIUS)))
            .child(drag)
            .child(body);
        if let Some(close) = on_close {
            dialog = dialog.on_close(move |window, cx| close(window, cx));
        }
        dialog
    }
}

/// What a page's words are on.
fn card(style: &Style) -> Div {
    div()
        .flex()
        .flex_col()
        .p(px(space::L))
        .rounded(px(radius::SURFACE))
        .bg(style.inset)
}

#[cfg(test)]
mod tests;
