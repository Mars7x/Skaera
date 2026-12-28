//! Where iOS keeps the system's fonts. There's no configuration: an app is
//! meant to ask Core Text for a font, but it may read the files.

use cosmic_text::fontdb::Database;
use std::path::PathBuf;

/// The folder of the system's fonts. The families the generic names stand for
/// are set in `db`.
pub(super) fn folders(db: &mut Database) -> Vec<PathBuf> {
    db.set_serif_family("Times New Roman");
    db.set_sans_serif_family("Helvetica Neue");
    db.set_monospace_family("Menlo");
    db.set_cursive_family("Snell Roundhand");
    db.set_fantasy_family("Papyrus");
    vec![PathBuf::from("/System/Library/Fonts")]
}
