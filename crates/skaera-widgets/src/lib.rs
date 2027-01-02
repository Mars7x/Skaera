//! Ready-made pieces for apps built on skaera-core, shared by Cubby, Jellyfiche
//! and Luma so they look and move alike. Apps reach this crate as
//! `skaera::widgets`; call [`init`] before the first window.
//!
//! This first part is the foundations every component stands on:
//!
//! - [`style`]: the design tokens, and the [`Style`] global holding the
//!   palette for the desktop's colour scheme and accent.
//! - [`desktop`]: the accent, the animations setting, High Contrast and
//!   Large Text, from the XDG portal.
//! - [`motion`]: durations, the easing curve, the clock, fades and springs.
//! - [`press`]: how a button's fill answers hover and a press.
//! - [`focus`]: the keyboard focus ring.
//! - [`icons`]: crisp icons, the icons every app has, and the typeface.
//! - [`pixels`]: placing things on whole device pixels.
//!
//! Then the components, (`docs/widgets.md` lists each with what screen readers
//! hear and its keys):
//!
//! - [`window`]: the window's frame, its buttons and the area that moves it.
//! - [`HeaderBar`]: the bar across the top of a window or pane.
//! - [`Fitting`]: controls in a row that drops the least important as it narrows.
//! - [`Button`]: buttons, by role and size.
//! - [`Switch`]: on/off switches.
//! - [`TextInput`]: a one-line text field, drawing only its line.
//! - [`progress`]: the [`Spinner`] and [`ProgressBar`]; [`level_bar`], the
//!   [`LevelBar`] of parts (a drive's used space and a game's share).
//! - [`ToggleGroup`]: a few [`Toggle`]s side by side, one active.
//! - [`toast`]: [`Toast`]s at the window's foot ([`Toasts`],
//!   [`ToastOverlay`]).
//! - [`dialog`]: the [`Dialog`], the [`AlertDialog`] built on it, and the
//!   [`ShortcutsDialog`].
//! - [`Scrim`]: the dimmed layer under a dialog.
//! - [`preferences`]: headed groups of rows on cards ([`PreferencesGroup`],
//!   [`ActionRow`], [`SwitchRow`], [`ComboRow`], [`EntryRow`],
//!   [`PasswordEntryRow`], [`ButtonRow`], [`ColourRow`], [`Footnote`]), a
//!   page of them ([`PreferencesPage`]),
//!   and a dialog of pages ([`PreferencesDialog`]).
//! - [`about`]: an app's [`AboutDialog`], with what's new, the system's
//!   details to copy, and credits.
//! - [`navigation`]: structure and navigation: [`ToolbarView`], the split
//!   views ([`NavigationSplitView`], [`OverlaySplitView`]),
//!   [`NavigationView`], the view switchers ([`ViewSwitcher`],
//!   [`ViewSwitcherBar`], [`InlineViewSwitcher`]), [`Sidebar`], [`Clamp`],
//!   [`PathBar`], [`ActionBar`], and the breakpoints a window adapts at.
//! - [`menu`]: menus and popovers: [`MenuButton`], [`PopoverMenu`] (in the
//!   window, or a native popup for a context menu) built from a [`Menu`]
//!   of [`MenuItem`]s, [`SplitButton`], [`Popover`] (a card opened from a
//!   widget), [`ContextMenuArea`], and the [`placement`](menu::placement)
//!   they share.
//! - [`ShortcutLabel`]: a keyboard shortcut as key caps.
//! - [`input`]: inputs: [`Entry`], [`PasswordEntry`], [`SearchEntry`] and
//!   [`SearchBar`], [`CheckButton`], [`CheckRow`] and [`RadioRow`],
//!   [`LinkButton`], [`SpinButton`] and [`SpinRow`] on an [`Adjustment`],
//!   [`Scale`] and [`ExpanderRow`].
//! - [`feedback`]: feedback and identity: [`StatusPage`], [`Banner`],
//!   [`Tooltip`], [`Avatar`] (with its [`Presence`] dot), [`Badge`] and
//!   [`Tag`], [`StatusIndicator`] (a coloured dot before words), and
//!   [`ProgressRow`].
//! - [`collections`]: [`ScrolledWindow`] and its [`ScrollBar`],
//!   [`ListView`], [`GridView`] and [`ColumnView`] with their
//!   [`Selection`], [`LazyRows`] for long lists in a page, and drag and
//!   drop's [`DragIcon`], [`drop_highlight`] and [`DropZone`].
//! - [`picture::PictureView`]: fitting, zooming and swiping between pictures.
//! - [`filmstrip::Filmstrip`]: a row of thumbnails for browsing pictures and videos.
//! - [`scrub::Scrub`]: seeking through video or sound, with fine control.
//! - [`surface_view`]: [`SurfaceView`], another process's live frame.
//!
//! Widgets keep no app state: they take plain data and callbacks, and keep
//! their own state (hover, press, springs, fades) in Skaera's element state.
//!
//! Every widget is reachable by screen readers (its AccessKit role, name,
//! value and states) and from the keyboard. The focus ring is the window's
//! ([`focus::Ring`]): each widget's focusable parts take one from the app
//! (through `build_with`, a `wrap`, or `focus_ring`), and the app shows it
//! while the keyboard is in use. Arrow keys a widget doesn't take move the
//! focus to the nearest control on screen, in the core.

// The macros generate `skaera::...` paths, as apps see them through the
// `skaera` crate; here they reach the core directly.
extern crate skaera_core as skaera;

#[cfg(test)]
mod a11y_tests;
pub mod about;
pub mod button;
pub mod calendar;
pub mod collections;
pub mod desktop;
pub mod dialog;
pub mod feedback;
pub mod filmstrip;
pub mod fitting;
pub mod focus;
pub mod header_bar;
pub mod icons;
pub mod input;
mod island;
pub mod level_bar;
pub mod menu;
pub mod motion;
pub mod navigation;
pub mod pixels;
pub mod preferences;
pub mod press;
pub mod picture;
pub mod progress;
pub mod scrim;
pub mod scrub;
pub mod shortcut_label;
mod slide;
pub mod style;
pub mod surface_view;
pub mod switch;
pub mod text_input;
pub mod toast;
pub mod toggle_group;
pub mod window;

pub use about::AboutDialog;
pub use button::{Button, ButtonRole, ButtonSize};
pub use calendar::{
    Calendar, CalendarClock, CalendarColour, CalendarCursor, CalendarEvent, CalendarOpened,
    CalendarPlace, CalendarSlot, CalendarWheels, EventTime, MonthView, TimeWheel,
    TimeWheelState, WeekView,
};
pub use collections::{
    CardPart, Column, ColumnView, ColumnViewHeader, DragCard, DragIcon, DropTarget, DropZone,
    GridLayout, GridView,
    Item, LazyLayout, LazyRows, ListView, PictureCard, ScrollBar, Scrolled, ScrolledWindow, Selection,
    SelectionChange, SelectionMode, SortOrder, Windowing, drop_highlight,
};
pub use desktop::Desktop;
pub use dialog::{
    AlertDialog, ComparedFile, Dialog, ResponseAppearance, ShortcutsDialog, ShortcutsItem,
    ShortcutsSection,
};
pub use feedback::{
    Avatar, Badge, Banner, BannerKind, ItemStatus, Presence, ProgressRow, ProgressState,
    StatusIndicator, StatusPage, Tag, TagTone, Tooltip,
};
pub use fitting::Fitting;
pub use header_bar::HeaderBar;
pub use icons::{FONT_FAMILY, icon};
pub use input::{
    inline_error,
    Adjustment, CheckButton, CheckRow, CheckState, Entry, ExpanderRow, LinkButton, PasswordEntry,
    RadioRow, Scale, SearchBar, SearchDelay, SearchEntry, SearchSlide, SpinButton, SpinRow,
};
pub use menu::{
    ContextMenuArea, ItemKind, Lift, Menu, MenuButton, MenuItem, MenuPopup, Popover, PopoverMenu,
    SplitButton,
};
pub use navigation::{
    ActionBar, ButtonPill, Clamp, EdgeShadow, InlineViewSwitcher, NavigationPage, NavigationSplitView,
    NavigationView, OverlaySplitView, Pager, PagerState, PathBar, PathSegment, Sidebar, SidebarItem, SidebarSection,
    ToolbarView, ViewSwitcher, ViewSwitcherBar, ViewSwitcherItem,
};
pub use preferences::{
    ActionRow, ButtonRow, ColourRow, ComboRow, EntryRow, Footnote, OrderedRows, PasswordEntryRow,
    PreferencesDialog, PreferencesGroup, PreferencesPage, SwitchRow,
};
pub use level_bar::{LevelBar, LevelSegment, LevelTone};
pub use progress::{ProgressBar, Spinner};
pub use scrim::Scrim;
pub use shortcut_label::ShortcutLabel;
pub use style::{Style, text};
pub use surface_view::{Fit, SurfaceView};
pub use switch::Switch;
pub use text_input::{TEXT_INPUT_CONTEXT, TextInput, TextInputEvent, TextInputStyle};
pub use toast::{Toast, ToastOverlay, Toasts};
pub use toggle_group::{Toggle, ToggleGroup};

/// Sets the widgets up in an app, before its first window: registers the
/// typeface, sets the [`Style`] global for the desktop's colour scheme,
/// accent and contrast, scales text for Large Text, turns motion on or off
/// with the desktop, sets where the window buttons go and what a double
/// click on a header does, and follows all of those from then on.
///
/// The colour scheme is followed per window, as Skaera reports it: call
/// [`Style::follow_window`] from `cx.observe_window_appearance`.
pub fn init(cx: &mut skaera::App, desktop: Desktop) {
    let font = icons::register_fonts(cx);
    Style::new(font, cx.window_appearance(), desktop.accent)
        .with_high_contrast(desktop.high_contrast)
        .install(cx);
    style::text::set_scale(desktop.text_scale);
    cx.set_animations_enabled(desktop.animations);
    cx.set_global(desktop.buttons);
    cx.set_global(desktop.titlebar);
    desktop::follow(cx);
}
