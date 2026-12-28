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

/// What the picker's for.
enum Asks<'a> {
    /// Files of one of `kinds`. As copies, what's picked is the app's own, and the original is
    /// left alone. A folder can't be copied.
    Open { kinds: &'a [Retained<AnyObject>], copies: bool, many: bool },
    /// Where this file goes.
    Place(&'a Path),
}

/// Shows the picker over `window`.
fn pick(window: &AnyObject, asks: Asks, answer: Answer) -> Result<()> {
    let main = MainThreadMarker::new().context("files are asked for on the main thread")?;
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
        let picker: Retained<AnyObject> = match asks {
            Asks::Open { kinds, copies, many } => {
                let kinds = NSArray::from_retained_slice(kinds);
                let picker: Retained<AnyObject> =
                    msg_send![picker, initForOpeningContentTypes: &*kinds, asCopy: copies];
                let _: () = msg_send![&*picker, setAllowsMultipleSelection: many];
                picker
            }
            Asks::Place(file) => {
                let file = NSString::from_str(&file.to_string_lossy());
                let file: Retained<AnyObject> = msg_send![class!(NSURL), fileURLWithPath: &*file];
                // Moved, as only then may the app write to it where it's put.
                msg_send![picker, initForExportingURLs: &*NSArray::from_retained_slice(&[file]), asCopy: false]
            }
        };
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
    let asks = Asks::Open {
        kinds: &kinds,
        copies: !options.directories,
        many: options.multiple,
    };
    ask(window, asks, sender, Some);
    receiver
}

/// Asks where to save a file called `name`, which can be changed there. iOS asks it of a file
/// that's written already, and an app is told where to write: it's asked of an empty one,
/// for the app to write over where it's put.
pub(crate) fn save(window: Option<&AnyObject>, name: &str) -> oneshot::Receiver<Result<Option<PathBuf>>> {
    let (sender, receiver) = oneshot::channel();
    match empty(name) {
        Ok(file) => ask(window, Asks::Place(&file), sender, |paths| paths.into_iter().next()),
        Err(error) => _ = sender.send(Err(error)),
    }
    receiver
}

/// An empty file called `name`, among the app's temporary ones.
fn empty(name: &str) -> Result<PathBuf> {
    let folder = std::env::temp_dir().join("saving");
    std::fs::create_dir_all(&folder)?;
    let file = folder.join(name.replace('/', "-"));
    std::fs::write(&file, "").with_context(|| format!("couldn't make {}", file.display()))?;
    Ok(file)
}

/// `pick`, with `sender` told what `made` makes of it.
fn ask<T: 'static>(
    window: Option<&AnyObject>,
    asks: Asks,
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
    if let Err(error) = pick(window, asks, answer) {
        log::error!("couldn't show the file picker: {error:#}");
    }
}
