//! What SVG pictures are parsed with: the system's fonts, for their text,
//! and no access to files they name.

use std::sync::LazyLock;
#[cfg(feature = "svg-text")]
use std::sync::{Arc, OnceLock};
#[cfg(feature = "svg-text")]
use usvg::fontdb::Database;

#[cfg(feature = "svg-text")]
static FONTS: OnceLock<Arc<Database>> = OnceLock::new();

/// The system's fonts, loaded on first use and shared by everything that
/// draws SVG text.
#[cfg(feature = "svg-text")]
fn system_fonts() -> Arc<Database> {
    FONTS
        .get_or_init(|| {
            let mut db = Database::new();
            db.load_system_fonts();
            Arc::new(db)
        })
        .clone()
}

/// Loads the system's fonts and maps every font file into memory now, for a
/// worker about to lose access to files: fontdb otherwise opens a font's
/// file again each time it draws with it.
#[cfg(feature = "svg-text")]
#[cfg(target_os = "linux")]
pub(crate) fn preload_fonts() {
    let mut db = Database::new();
    db.load_system_fonts();
    let ids: Vec<_> = db.faces().map(|face| face.id).collect();
    for id in ids {
        // SAFETY: the mapping is of a font file, which could change under
        // it; fontdb's own `memmap-fonts` loading (which Skaera uses
        // in-process too) takes the same risk. In a worker the worst case
        // is a crash, which only fails that picture.
        unsafe {
            db.make_shared_face_data(id);
        }
    }
    FONTS.set(Arc::new(db)).ok();
}

/// The options every SVG is parsed with: pictures, and an app's own icons.
pub fn options() -> &'static usvg::Options<'static> {
    static OPTIONS: LazyLock<usvg::Options<'static>> = LazyLock::new(|| {
        #[cfg(feature = "svg-text")]
        let default_font_resolver = usvg::FontResolver::default_font_selector();
        usvg::Options {
            #[cfg(feature = "svg-text")]
            font_resolver: usvg::FontResolver {
                // The fonts are loaded only when a picture has text.
                select_font: Box::new(move |font, db| {
                    if db.is_empty() {
                        *db = system_fonts();
                    }
                    default_font_resolver(font, db)
                }),
                select_fallback: usvg::FontResolver::default_fallback_selector(),
            },
            image_href_resolver: usvg::ImageHrefResolver {
                resolve_data: usvg::ImageHrefResolver::default_data_resolver(),
                // usvg's default reads any file an `<image>` names, relative
                // to the current folder, so a picture from the web could
                // draw a local file into itself. Pictures are self-contained;
                // only `data:` URLs are drawn.
                resolve_string: Box::new(|_, _| None),
            },
            ..Default::default()
        }
    });
    &OPTIONS
}
