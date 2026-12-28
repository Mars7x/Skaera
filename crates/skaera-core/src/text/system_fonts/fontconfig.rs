//! Where fontconfig's configuration says the system's fonts are.

use cosmic_text::fontdb::Database;
use fontconfig_parser::{Alias, FontConfig};
use std::{
    env,
    path::{Path, PathBuf},
};

/// The folders of fonts it names. Its families for serif, sans-serif and the
/// rest are set in `db`.
pub(super) fn folders(db: &mut Database) -> Vec<PathBuf> {
    let home = env::var_os("HOME").map(PathBuf::from);
    let config = configuration(home.as_deref());
    name_families(db, config.aliases);
    let mut folders: Vec<PathBuf> = config
        .dirs
        .into_iter()
        .filter_map(|dir| match dir.path.strip_prefix("~") {
            Ok(rest) => Some(home.as_ref()?.join(rest)),
            Err(_) => Some(dir.path),
        })
        .collect();
    if folders.is_empty() {
        log::warn!("fontconfig names no folders of fonts: looking in the usual ones");
        folders = ["/usr/share/fonts", "/usr/local/share/fonts"]
            .map(PathBuf::from)
            .to_vec();
        let own = [".fonts", ".local/share/fonts"];
        folders.extend(own.iter().filter_map(|own| Some(home.as_ref()?.join(own))));
    }
    folders
}

/// The person's own configuration, then the system's.
fn configuration(home: Option<&Path>) -> FontConfig {
    let mut config = FontConfig::default();
    if let Some(file) = env::var_os("FONTCONFIG_FILE") {
        let _ = config.merge_config(&PathBuf::from(file));
        return config;
    }
    let own = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| Some(home?.join(".config")));
    let own = own.map(|own| own.join("fontconfig/fonts.conf"));
    let read = own.is_some_and(|own| config.merge_config(&own).is_ok());
    if !read {
        let _ = config.merge_config(Path::new("/etc/fonts/local.conf"));
    }
    let _ = config.merge_config(Path::new("/etc/fonts/fonts.conf"));
    config
}

/// Sets the families the generic names stand for.
fn name_families(db: &mut Database, aliases: Vec<Alias>) {
    for alias in aliases {
        let family = [alias.prefer, alias.accept, alias.default]
            .into_iter()
            .find_map(|families| families.into_iter().next());
        let Some(family) = family else {
            continue;
        };
        match alias.alias.to_lowercase().as_str() {
            "serif" => db.set_serif_family(family),
            "sans-serif" | "sans serif" => db.set_sans_serif_family(family),
            "monospace" => db.set_monospace_family(family),
            "cursive" => db.set_cursive_family(family),
            "fantasy" => db.set_fantasy_family(family),
            _ => {}
        }
    }
}
