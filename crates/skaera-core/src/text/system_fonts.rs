//! The system's fonts, found through fontconfig's configuration as `fontdb`
//! finds them, but looked into on several threads: with 450 of them, one after
//! another took an app's start longer than anything else.

use cosmic_text::{
    WeightAxis,
    fontdb::{Database, FaceInfo, ID, Source},
    weight_axis,
};
use fontconfig_parser::{Alias, FontConfig};
use std::{
    collections::HashSet,
    env,
    fs::{self, File},
    io,
    path::{Path, PathBuf},
    sync::Arc,
    thread,
};

/// How many threads look into them. More only wait for each other: each maps
/// its files into the one address space.
const THREADS: usize = 4;

/// The weights each face can be drawn at.
type WeightAxes = Vec<(ID, Option<WeightAxis>)>;

/// A database of the system's fonts, with the families its configuration
/// names for serif, sans-serif and the rest.
pub(crate) fn load() -> (Database, WeightAxes) {
    let home = env::var_os("HOME").map(PathBuf::from);
    let config = configuration(home.as_deref());
    let mut db = Database::new();
    name_families(&mut db, config.aliases);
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
    let axes = look_into(&mut db, &files(&folders), THREADS);
    (db, axes)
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

/// The font files in `folders` and the folders in those, each once, however
/// many links lead to it. In the order they're come to, which settles which of
/// two fonts that would both do is used.
fn files(folders: &[PathBuf]) -> Vec<PathBuf> {
    let mut found = Found::default();
    for folder in folders {
        found.look_in(folder);
    }
    found.files
}

#[derive(Default)]
struct Found {
    files: Vec<PathBuf>,
    /// Those and the folders, by where they really are.
    seen: HashSet<PathBuf>,
}

impl Found {
    fn look_in(&mut self, folder: &Path) {
        // One folder is often in another that's named too.
        let Ok(folder) = fs::canonicalize(folder) else {
            return;
        };
        let Ok(entries) = fs::read_dir(&folder) else {
            return;
        };
        if !self.seen.insert(folder) {
            return;
        }
        for entry in entries.flatten() {
            let mut path = entry.path();
            let Ok(mut kind) = entry.file_type() else {
                continue;
            };
            if kind.is_symlink() {
                let Ok(real) = fs::canonicalize(&path) else {
                    continue;
                };
                let Ok(of_it) = fs::metadata(&real) else {
                    continue;
                };
                (path, kind) = (real, of_it.file_type());
            }
            if kind.is_dir() {
                self.look_in(&path);
            } else if kind.is_file() && is_font(&path) && self.seen.insert(path.clone()) {
                self.files.push(path);
            }
        }
    }
}

fn is_font(path: &Path) -> bool {
    let kind = path.extension().and_then(|kind| kind.to_str());
    kind.is_some_and(|kind| {
        ["ttf", "ttc", "otf", "otc"]
            .iter()
            .any(|font| kind.eq_ignore_ascii_case(font))
    })
}

/// The faces in a font file, and the weights each can be drawn at.
fn faces(file: &Path) -> io::Result<Vec<(FaceInfo, Option<WeightAxis>)>> {
    // Mapped, as only a few of its pages are looked at.
    // SAFETY: only read, and let go of before this returns. As with any font
    // that's drawn, one cut short meanwhile would end the app; a package
    // manager puts a new file in the old one's place instead.
    let data = Arc::new(unsafe { memmap2::Mmap::map(&File::open(file)?)? });
    let mut found = Database::new();
    found.load_font_source(Source::SharedFile(file.to_owned(), data.clone()));
    let own = |face: &FaceInfo| {
        let mut face = face.clone();
        // Opened again if it's drawn with.
        face.source = Source::File(file.to_owned());
        let weights = weight_axis(&data, face.index);
        (face, weights)
    };
    Ok(found.faces().map(own).collect())
}

/// Adds the faces in `files` to `db`, in order.
fn look_into(db: &mut Database, files: &[PathBuf], threads: usize) -> WeightAxes {
    let share = files.len().div_ceil(threads).max(1);
    let found = thread::scope(|scope| {
        let looking: Vec<_> = files
            .chunks(share)
            .map(|files| {
                scope.spawn(move || {
                    let looked_into = |file| match faces(file) {
                        Ok(faces) => faces,
                        Err(error) => {
                            log::warn!("Couldn't read the font {}: {error}", file.display());
                            Vec::new()
                        }
                    };
                    files.iter().map(PathBuf::as_path).flat_map(looked_into).collect::<Vec<_>>()
                })
            })
            .collect();
        looking
            .into_iter()
            .filter_map(|found| found.join().ok())
            .collect::<Vec<_>>()
    });
    let mut add = |(face, weights)| (db.push_face_info(face), weights);
    found.into_iter().flatten().map(&mut add).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn places(db: &Database) -> Vec<(PathBuf, u32)> {
        let place = |face: &FaceInfo| match &face.source {
            Source::File(path) => (path.clone(), face.index),
            _ => panic!("a system font is a file"),
        };
        db.faces().map(place).collect()
    }

    /// Whatever fonts this system has, as `fontdb` finds them.
    #[test]
    fn the_fonts_and_families_are_the_ones_fontdb_finds() {
        use cosmic_text::Family;
        let mut one_by_one = Database::new();
        one_by_one.load_system_fonts();
        let (db, axes) = load();
        assert_eq!(places(&db), places(&one_by_one));
        for family in [Family::SansSerif, Family::Serif, Family::Monospace] {
            assert_eq!(db.family_name(&family), one_by_one.family_name(&family));
        }
        // Each face's weights are told with the ID it has here.
        assert_eq!(axes.len(), db.len());
        for (face, (id, weights)) in db.faces().zip(axes) {
            assert_eq!(face.id, id);
            assert_eq!(db.with_face_data(id, weight_axis).flatten(), weights);
        }
    }

    #[test]
    fn a_font_with_links_to_it_is_found_once() {
        let folder = env::temp_dir().join(format!("skaera-fonts-{}", std::process::id()));
        let inner = folder.join("inner");
        fs::create_dir_all(&inner).unwrap();
        for name in ["a.ttf", "b.OTF", "notes.txt"] {
            fs::write(inner.join(name), "").unwrap();
        }
        let link = |to: PathBuf, at: PathBuf| std::os::unix::fs::symlink(to, at).unwrap();
        link(inner.join("a.ttf"), folder.join("linked.ttf"));
        // Round in a circle, and nowhere.
        link(folder.clone(), inner.join("round"));
        link(folder.join("gone"), folder.join("gone.ttf"));
        let mut found = files(&[inner.clone(), folder.clone(), folder.join("missing")]);
        found.sort();
        let real = fs::canonicalize(&inner).unwrap();
        fs::remove_dir_all(&folder).unwrap();
        assert_eq!(found, [real.join("a.ttf"), real.join("b.OTF")]);
    }

    #[test]
    fn a_file_that_is_no_font_is_passed_over() {
        let file = env::temp_dir().join(format!("skaera-no-font-{}.ttf", std::process::id()));
        fs::write(&file, "nothing of the kind").unwrap();
        let mut db = Database::new();
        let axes = look_into(&mut db, &[file.clone(), file.with_extension("gone")], THREADS);
        fs::remove_file(file).unwrap();
        assert!(db.is_empty() && axes.is_empty());
    }
}
