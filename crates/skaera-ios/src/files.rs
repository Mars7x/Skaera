//! Files from outside the app, by the picker that iOS's Files app has. An app's own files
//! are its own to read and write, and need none of this.

use crate::uikit::UIResponder;
use anyhow::{Context as _, Result};
use futures::channel::oneshot;
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, class, define_class, msg_send};
use objc2_foundation::{NSArray, NSString};
use skaera_core::{FileType, PathPromptOptions};
use std::cell::RefCell;
use std::path::{Path, PathBuf};

#[link(name = "UniformTypeIdentifiers", kind = "framework")]
unsafe extern "C" {}

/// What's done with what was picked: nothing, if it was thought better of.
type Answer = Box<dyn FnOnce(Option<Vec<PathBuf>>)>;

define_class!(
    // SAFETY: `UIResponder` asks nothing of its subclasses, and there's no `Drop`.
    #[unsafe(super(UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SkaeraPicked"]
    #[ivars = RefCell<Option<Answer>>]
    struct Picked;

    impl Picked {
        #[unsafe(method(documentPicker:didPickDocumentsAtURLs:))]
        fn picked(&self, _: &AnyObject, urls: &NSArray<AnyObject>) {
            self.answer(Some(urls.to_vec().iter().filter_map(|url| reach(url)).collect()));
        }

        #[unsafe(method(documentPickerWasCancelled:))]
        fn cancelled(&self, _: &AnyObject) {
            self.answer(None);
        }
    }
);

impl Picked {
    fn answer(&self, paths: Option<Vec<PathBuf>>) {
        let answer = self.ivars().take();
        if let Some(answer) = answer {
            answer(paths);
        }
    }
}

thread_local! {
    /// The picker doesn't keep it.
    static PICKED: RefCell<Option<Retained<Picked>>> = const { RefCell::new(None) };
}

/// Where a file or folder from outside the app is, once iOS lets the app at it. That's for
/// as long as the app runs, as nothing says when it's done with one. People pick few.
fn reach(url: &AnyObject) -> Option<PathBuf> {
    // SAFETY: the methods' own types. A copy is the app's own already, and answers no.
    unsafe {
        let _: bool = msg_send![url, startAccessingSecurityScopedResource];
        let path: Option<Retained<NSString>> = msg_send![url, path];
        path.map(|path| PathBuf::from(path.to_string()))
    }
}

/// A type of file by the name iOS has for it.
fn kind(name: &str) -> Option<Retained<AnyObject>> {
    // SAFETY: the method's own types.
    unsafe { msg_send![class!(UTType), typeWithIdentifier: &*NSString::from_str(name)] }
}

/// Shows the picker over `window`, for files of one of `kinds`. As copies, what's picked is
/// the app's own, and the original is left alone. A folder can't be copied.
fn pick(
    window: &AnyObject,
    kinds: &[Retained<AnyObject>],
    copies: bool,
    many: bool,
    answer: Answer,
) -> Result<()> {
    let main = MainThreadMarker::new().context("files are asked for on the main thread")?;
    let kinds = NSArray::from_retained_slice(kinds);
    // SAFETY: the methods' own types.
    unsafe {
        let root: Option<Retained<AnyObject>> = msg_send![window, rootViewController];
        let mut over = root.context("the window has nothing to show it over")?;
        while let Some(next) = msg_send![&*over, presentedViewController] {
            over = next;
        }
        let picked = Picked::alloc(main).set_ivars(RefCell::new(Some(answer)));
        let picked: Retained<Picked> = msg_send![super(picked), init];
        let picker: Allocated<AnyObject> = msg_send![class!(UIDocumentPickerViewController), alloc];
        let picker: Retained<AnyObject> =
            msg_send![picker, initForOpeningContentTypes: &*kinds, asCopy: copies];
        let _: () = msg_send![&*picker, setAllowsMultipleSelection: many];
        let _: () = msg_send![&*picker, setDelegate: &*picked];
        PICKED.set(Some(picked));
        let done: Option<&AnyObject> = None;
        let _: () = msg_send![&*over, presentViewController: &*picker, animated: true, completion: done];
    }
    Ok(())
}

type Paths = oneshot::Receiver<Result<Option<Vec<PathBuf>>>>;

/// Asks for files or folders to open.
pub(crate) fn open(window: Option<&AnyObject>, options: &PathPromptOptions, types: &[FileType]) -> Paths {
    let (sender, receiver) = oneshot::channel();
    let mut kinds: Vec<_> = types
        .iter()
        .flat_map(|kind| &kind.extensions)
        .filter_map(|extension| {
            let extension = NSString::from_str(extension);
            // SAFETY: the method's own types.
            unsafe { msg_send![class!(UTType), typeWithFilenameExtension: &*extension] }
        })
        .collect();
    if options.files && kinds.is_empty() {
        kinds.extend(kind("public.item"));
    }
    if options.directories {
        kinds.extend(kind("public.folder"));
    }
    ask(window, &kinds, !options.directories, options.multiple, sender, Some);
    receiver
}

/// Asks for a folder to save `name` in. iOS's own way to save takes a file that's written
/// already, and an app is told where to write. One that's there isn't written over, as the
/// person sees only the folder: it's given a number.
pub(crate) fn save(window: Option<&AnyObject>, name: &str) -> oneshot::Receiver<Result<Option<PathBuf>>> {
    let (sender, receiver) = oneshot::channel();
    let name = name.to_owned();
    let folder = kind("public.folder");
    ask(window, folder.as_slice(), false, false, sender, move |folders| {
        folders.first().map(|folder| free(folder, &name))
    });
    receiver
}

/// `pick`, with `sender` told what `made` makes of it.
fn ask<T: 'static>(
    window: Option<&AnyObject>,
    kinds: &[Retained<AnyObject>],
    copies: bool,
    many: bool,
    sender: oneshot::Sender<Result<Option<T>>>,
    made: impl FnOnce(Vec<PathBuf>) -> Option<T> + 'static,
) {
    let Some(window) = window else {
        sender.send(Err(anyhow::anyhow!("there's no window to show it over"))).ok();
        return;
    };
    let answer = Box::new(move |paths: Option<Vec<PathBuf>>| {
        let paths = paths.filter(|paths| !paths.is_empty());
        sender.send(Ok(paths.and_then(made))).ok();
    });
    // Left unanswered, whoever asked hears that nothing was picked.
    if let Err(error) = pick(window, kinds, copies, many, answer) {
        log::error!("couldn't show the file picker: {error:#}");
    }
}

/// `name` in `folder`, or with a number after it where that's taken: "Home 2.ics".
fn free(folder: &Path, name: &str) -> PathBuf {
    let whole = Path::new(name);
    let stem = whole.file_stem().unwrap_or_default().to_string_lossy();
    let end = whole.extension().map(|end| format!(".{}", end.to_string_lossy())).unwrap_or_default();
    let numbered = (2..).map(|number| folder.join(format!("{stem} {number}{end}")));
    std::iter::once(folder.join(name))
        .chain(numbered)
        .find(|path| !path.exists())
        .expect("numbers go on")
}
