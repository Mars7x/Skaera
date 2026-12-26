//! The desktop's file picker.

use crate::{Answers, Options, Result, ask, uri};
use std::{
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
};
use zbus::zvariant::Value;

const FILE_CHOOSER: &str = "org.freedesktop.portal.FileChooser";

/// A kind of file to choose from.
#[derive(Clone, Debug, Default)]
pub struct Filter {
    /// What it's called.
    pub name: String,
    /// Which names it takes, as globs.
    pub globs: Vec<String>,
}

/// Asks for files to open.
#[derive(Clone, Debug, Default)]
pub struct OpenFiles {
    /// The window it's in front of, as `wayland:` and its exported handle.
    pub parent: Option<String>,
    pub title: String,
    /// The words on the button that opens them.
    pub accept: Option<String>,
    /// Whether to choose more than one.
    pub multiple: bool,
    /// Whether to choose folders, not files.
    pub folders: bool,
    pub filters: Vec<Filter>,
}

impl OpenFiles {
    fn options(&self) -> Options<'_> {
        let mut options = Options::from([
            ("modal", true.into()),
            ("multiple", self.multiple.into()),
            ("directory", self.folders.into()),
        ]);
        if let Some(accept) = &self.accept {
            options.insert("accept_label", accept.as_str().into());
        }
        if !self.filters.is_empty() {
            // Each glob after a 0; a 1 would be a MIME type.
            let filter = |filter: &Filter| {
                let globs = filter.globs.iter().map(|glob| (0u32, glob.clone()));
                (filter.name.clone(), globs.collect::<Vec<_>>())
            };
            let filters: Vec<_> = self.filters.iter().map(filter).collect();
            options.insert("filters", Value::new(filters));
        }
        options
    }

    /// Asks, and the files chosen.
    pub async fn ask(&self) -> Result<Vec<PathBuf>> {
        let parent = self.parent.as_deref().unwrap_or_default();
        let body = |options| (parent, self.title.as_str(), options);
        let answers = ask(FILE_CHOOSER, "OpenFile", self.options(), body).await?;
        chosen(answers)
    }
}

/// Asks where to save a file.
#[derive(Clone, Debug, Default)]
pub struct SaveFile {
    /// The window it's in front of, as `wayland:` and its exported handle.
    pub parent: Option<String>,
    pub title: String,
    /// The folder it starts in.
    pub folder: Option<PathBuf>,
    /// The name it starts with.
    pub name: Option<String>,
}

impl SaveFile {
    fn options(&self) -> Options<'_> {
        let mut options = Options::from([("modal", true.into())]);
        if let Some(folder) = &self.folder {
            options.insert("current_folder", Value::new(bytes_of(folder)));
        }
        if let Some(name) = &self.name {
            options.insert("current_name", name.as_str().into());
        }
        options
    }

    /// Asks, and the place chosen.
    pub async fn ask(&self) -> Result<Option<PathBuf>> {
        let parent = self.parent.as_deref().unwrap_or_default();
        let body = |options| (parent, self.title.as_str(), options);
        let answers = ask(FILE_CHOOSER, "SaveFile", self.options(), body).await?;
        Ok(chosen(answers)?.into_iter().next())
    }
}

/// A path as the portal takes one: its bytes, with a 0 after them.
fn bytes_of(path: &Path) -> Vec<u8> {
    let bytes = path.as_os_str().as_bytes();
    bytes.iter().copied().chain([0]).collect()
}

/// The files on this computer among those chosen.
fn chosen(mut answers: Answers) -> Result<Vec<PathBuf>> {
    let Some(uris) = answers.remove("uris") else {
        return Ok(Vec::new());
    };
    let uris = Vec::<String>::try_from(uris)?;
    Ok(uris.iter().filter_map(|uri| uri::to_path(uri)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use zbus::zvariant::{DynamicType, OwnedValue};

    #[test]
    fn options_are_the_kinds_the_portal_takes() {
        let open = OpenFiles {
            accept: Some("Add".into()),
            filters: vec![Filter {
                name: "Mods".into(),
                globs: vec!["*.jar".into(), "*.zip".into()],
            }],
            ..OpenFiles::default()
        };
        let options = open.options();
        let kind = |name: &str| options[name].value_signature().to_string();
        assert_eq!(kind("filters"), "a(sa(us))");
        assert_eq!(kind("accept_label"), "s");
        assert_eq!(kind("multiple"), "b");
        assert_eq!((String::new(), String::new(), options).signature(), "(ssa{sv})");
        let save = SaveFile {
            folder: Some("/tmp".into()),
            name: Some("a.zip".into()),
            ..SaveFile::default()
        };
        let options = save.options();
        assert_eq!(options["current_folder"], Value::new(b"/tmp\0".to_vec()));
        // Nothing's said of what wasn't asked for: an empty list of filters
        // leaves nothing to choose.
        assert!(!OpenFiles::default().options().contains_key("filters"));
    }

    #[test]
    fn only_files_on_this_computer_are_chosen() {
        let uris = vec!["file:///a%20b", "https://example.com/c", "file:///d"];
        let uris = OwnedValue::try_from(Value::new(uris)).unwrap();
        let answers = Answers::from([("uris".to_owned(), uris)]);
        let paths = chosen(answers).unwrap();
        assert_eq!(paths, [PathBuf::from("/a b"), PathBuf::from("/d")]);
        assert!(chosen(Answers::new()).unwrap().is_empty());
    }
}
