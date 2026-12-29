//! Icons, drawn crisp, and the icons every app built on these widgets has.
//!
//! [`icon`] draws an icon by name from the app's asset source, on whole
//! device pixels so its strokes stay sharp, in the text colour (or another,
//! with `.text_color`). [`Assets`] serves the shared icons, under
//! freedesktop's names; an app's own asset source hands it any name it
//! doesn't know itself.

use skaera::prelude::*;
use skaera::{AssetSource, Bounds, Div, SharedString, TransformationMatrix, canvas, div, point, px};
use std::borrow::Cow;

/// An icon `edge` points square, drawn from the asset called `name` in the
/// colour of the text around it. It's rasterized at a whole number of
/// device pixels about its centre, so its strokes stay crisp at any scale.
pub fn icon(name: impl Into<SharedString>, edge: f32) -> Div {
    let name = name.into();
    div().size(px(edge)).flex_none().child(
        canvas(
            |_, _, _| {},
            move |bounds, _, window, cx| {
                let scale = window.scale_factor();
                let device = (f32::from(bounds.size.width) * scale).round().max(1.);
                let centre = bounds.center();
                // On whole device pixels, so an icon drawn on a pixel grid
                // (its lines whole pixels thick) stays sharp wherever its
                // layout puts it.
                let snap = |v: skaera::Pixels| px((f32::from(v) * scale).round() / scale);
                let drawn = Bounds::new(
                    point(
                        snap(centre.x - px(device / scale / 2.)),
                        snap(centre.y - px(device / scale / 2.)),
                    ),
                    skaera::size(px(device / scale), px(device / scale)),
                );
                let colour = window.text_style().color;
                // An icon that isn't there draws as nothing: the asset
                // source's tests are what catch a missing one.
                let _ = window.paint_svg(drawn, name, TransformationMatrix::unit(), colour, cx);
            },
        )
        .size_full(),
    )
}

/// The shared icons, by freedesktop name, for an app's asset source to fall
/// back on (`skaera::widgets::icons::Assets.load(path)`).
pub struct Assets;

impl Assets {
    /// The icon called `name`, if it's one of the shared ones.
    pub fn icon(name: &str) -> Option<&'static [u8]> {
        macro_rules! icons {
            ($($name:literal),* $(,)?) => {
                match name {
                    $($name => Some(include_bytes!(concat!("../assets/icons/", $name, ".svg")).as_slice()),)*
                    _ => None,
                }
            };
        }
        icons!(
            "alarm",
            "application",
            "arrow-left",
            "arrow-right",
            "bookmark",
            "bsd",
            "calendars",
            "camera",
            "certificate",
            "circle-check",
            "cloud",
            "code",
            "cube",
            "database",
            "dialog-warning",
            "disc",
            "disk-image",
            "document-open-recent",
            "document-open-recent-filled",
            "download",
            "drive",
            "edit-clear",
            "edit-copy",
            "eject",
            "external-link",
            "file",
            "file-archive",
            "file-code",
            "file-font",
            "file-text",
            "flatpak",
            "folder",
            "folder-filled",
            "gauge",
            "globe",
            "go-next",
            "go-previous",
            "grid",
            "grip",
            "heart",
            "heart-filled",
            "help-about",
            "history",
            "house",
            "image",
            "input-gaming",
            "layout-template",
            "library",
            "link",
            "list",
            "list-add",
            "list-remove",
            "location",
            "lock",
            "monitor",
            "music",
            "news",
            "notes",
            "object-select",
            "open-menu",
            "package",
            "pan-down",
            "pan-end",
            "pan-up",
            "pause",
            "pencil",
            "phone",
            "play",
            "presentation",
            "process-working",
            "repeat",
            "rotate",
            "scissors",
            "sd-card",
            "server",
            "settings",
            "sidebar",
            "sliders",
            "sort",
            "ssd",
            "stop",
            "store",
            "subtitles",
            "swap",
            "system-search",
            "system-users",
            "table",
            "terminal",
            "today",
            "trash",
            "trophy",
            "usb-stick",
            "video",
            "view-conceal",
            "view-fullscreen",
            "view-month",
            "view-month-filled",
            "view-more",
            "view-refresh",
            "view-restore",
            "view-reveal",
            "view-week",
            "view-week-filled",
            "volume",
            "volume-off",
            "window-close",
            "window-maximize",
            "window-minimize",
            "window-restore",
        )
    }
}

impl AssetSource for Assets {
    fn load(&self, path: &str) -> skaera::Result<Option<Cow<'static, [u8]>>> {
        Ok(Assets::icon(path).map(Cow::Borrowed))
    }

    fn list(&self, _: &str) -> skaera::Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

/// The interface's typeface: Inter's variable font, as [`register_fonts`]
/// registers it.
pub const FONT_FAMILY: &str = "Inter Variable";

/// Inter's variable font: one file for every weight, each drawn at its own
/// weight rather than the nearest of a few static cuts (or a thin one
/// thickened). Its family is [`FONT_FAMILY`].
static FONT: &[u8] = include_bytes!("../assets/fonts/InterVariable.ttf");

/// Has Inter loaded along with the system's fonts, for an app that hasn't
/// made its `Application` yet: [`register_fonts`] then has nothing to do.
pub(crate) fn expect_fonts() {
    skaera::expect_interface_font(FONT, FONT_FAMILY);
}

/// Registers Inter, the interface's typeface, and returns the family to use:
/// [`FONT_FAMILY`], or the system's interface font if registering fails.
pub fn register_fonts(cx: &skaera::App) -> SharedString {
    match cx.text_system().add_fonts(vec![Cow::Borrowed(FONT)]) {
        Ok(()) => FONT_FAMILY.into(),
        Err(err) => {
            eprintln!("couldn't register Inter: {err}");
            ".SystemUIFont".into()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An icon file that isn't listed draws as nothing, silently.
    #[test]
    fn every_icon_file_is_served() {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/icons");
        let mut checked = 0;
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|ext| ext == "svg") {
                let name = path.file_stem().unwrap().to_str().unwrap();
                assert!(Assets::icon(name).is_some(), "{name}.svg isn't served");
                checked += 1;
            }
        }
        assert_eq!(checked, 109);
        assert!(Assets.load("no-such-icon").unwrap().is_none());
    }

    /// One weight for the whole set, so a toolbar, a sidebar and a menu read
    /// alike. Moved here from Jellyfiche with its icons.
    #[test]
    fn every_icon_has_one_stroke_weight() {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/icons");
        let mut checked = 0;
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|ext| ext == "svg") {
                let svg = std::fs::read_to_string(&path).unwrap();
                for width in svg.split("stroke-width=\"").skip(1) {
                    let width = width.split('"').next().unwrap();
                    assert_eq!(width, "1.5", "{}", path.display());
                    checked += 1;
                }
            }
        }
        assert!(checked > 90, "{checked} strokes");
    }
}
