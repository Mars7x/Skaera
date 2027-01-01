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
type Answer = Box<dyn FnOnce(Option<Vec<Retained<NSURL>>>)>;

define_class!(
    // SAFETY: `UIResponder` asks nothing of its subclasses, and there's no `Drop`.
    #[unsafe(super(UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SkaeraPicked"]
    #[ivars = RefCell<Option<Answer>>]
    struct Picked;

    impl Picked {
        #[unsafe(method(documentPicker:didPickDocumentsAtURLs:))]
        fn picked(&self, _: &AnyObject, urls: &NSArray<NSURL>) {
            self.answer(Some(urls.to_vec()));
        }

        #[unsafe(method(documentPickerWasCancelled:))]
        fn cancelled(&self, _: &AnyObject) {
            self.answer(None);
        }
    }
);

impl Picked {
    fn answer(&self, paths: Option<Vec<Retained<NSURL>>>) {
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
fn reach(url: &NSURL) -> Option<PathBuf> {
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
    Open {
        kinds: &'a [Retained<AnyObject>],
        copies: bool,
        many: bool,
    },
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
            Asks::Open {
                kinds,
                copies,
                many,
            } => {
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
        let _: () =
            msg_send![&*over, presentViewController: &*picker, animated: true, completion: done];
    }
    Ok(())
}

type Paths = oneshot::Receiver<Result<Option<Vec<PathBuf>>>>;

/// Asks for files or folders to open.
pub(crate) fn open(
    window: Option<&AnyObject>,
    options: &PathPromptOptions,
    types: &[FileType],
) -> Paths {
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
pub(crate) fn save(
    window: Option<&AnyObject>,
    name: &str,
) -> oneshot::Receiver<Result<Option<PathBuf>>> {
    let (sender, receiver) = oneshot::channel();
    match empty(name) {
        Ok(file) => ask(window, Asks::Place(&file), sender, |paths| {
            paths.into_iter().next()
        }),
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
        sender
            .send(Err(anyhow::anyhow!("there's no window to show it over")))
            .ok();
        return;
    };
    let answer = Box::new(move |urls: Option<Vec<Retained<NSURL>>>| {
        let paths: Option<Vec<_>> =
            urls.map(|urls| urls.iter().filter_map(|url| reach(url)).collect());
        let paths = paths.filter(|paths| !paths.is_empty());
        sender.send(Ok(paths.and_then(made))).ok();
    });
    // Left unanswered, whoever asked hears that nothing was picked.
    if let Err(error) = pick(window, asks, answer) {
        log::error!("couldn't show the file picker: {error:#}");
    }
}

use objc2_foundation::{
    NSData, NSFileCoordinator, NSFileCoordinatorReadingOptions, NSFileCoordinatorWritingOptions,
    NSFileManager, NSSearchPathDirectory, NSSearchPathDomainMask, NSURL,
};
use std::{cell::Cell, ptr::NonNull};

fn directory(kind: NSSearchPathDirectory) -> Result<PathBuf> {
    let url = NSFileManager::defaultManager()
        .URLsForDirectory_inDomains(kind, NSSearchPathDomainMask::UserDomainMask)
        .firstObject()
        .context("No app container")?;
    path(&url)
}

/// User documents inside the current app container.
pub fn documents() -> Result<PathBuf> {
    directory(NSSearchPathDirectory::DocumentDirectory)
}

/// Private application data. The caller creates any missing directory.
pub fn application_support() -> Result<PathBuf> {
    directory(NSSearchPathDirectory::ApplicationSupportDirectory)
}

fn path(url: &NSURL) -> Result<PathBuf> {
    Ok(PathBuf::from(
        url.path().context("No file path")?.to_string(),
    ))
}

/// An active grant. Keep it alive until the last file operation finishes.
#[derive(Debug)]
pub struct Folder {
    url: Retained<NSURL>,
    scoped: bool,
}

impl Folder {
    fn access(url: Retained<NSURL>) -> Self {
        // SAFETY: the matching stop is made exactly once in Drop, only on success.
        let scoped = unsafe { url.startAccessingSecurityScopedResource() };
        Self { url, scoped }
    }

    /// Resolve on a worker. Replace the saved bookmark if it has gone stale.
    pub fn resolve(bytes: &[u8]) -> Result<(Self, bool)> {
        let mut stale = objc2::runtime::Bool::NO;
        // SAFETY: stale is writable until the synchronous call returns.
        let url = unsafe {
            NSURL::URLByResolvingBookmarkData_options_relativeToURL_bookmarkDataIsStale_error(
                &NSData::with_bytes(bytes),
                objc2_foundation::NSURLBookmarkResolutionOptions::empty(),
                None,
                &mut stale,
            )
        }
        .map_err(|e| anyhow::anyhow!("{e}"))?;
        Ok((Self::access(url), stale.as_bool()))
    }

    /// Bookmark the original URL, including the picker grant, before converting to a path.
    pub fn bookmark(&self) -> Result<Vec<u8>> {
        self.url
            .bookmarkDataWithOptions_includingResourceValuesForKeys_relativeToURL_error(
                objc2_foundation::NSURLBookmarkCreationOptions::empty(),
                None,
                None,
            )
            .map(|data| data.to_vec())
            .map_err(|e| anyhow::anyhow!("{e}"))
    }

    /// The path is valid only for this access, and can change between launches.
    pub fn path(&self) -> Result<PathBuf> {
        path(&self.url)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        if self.scoped {
            // SAFETY: one successful start on this retained URL.
            unsafe { self.url.stopAccessingSecurityScopedResource() };
        }
    }
}

/// Present the folder picker on the main thread. Cancel returns None.
pub async fn choose_folder() -> Result<Option<Folder>> {
    Ok(pick_folders(false).await?.into_iter().next())
}

/// Ask once for all the folders the user selects. Cancel returns an empty list.
pub async fn choose_folders() -> Result<Vec<Folder>> {
    pick_folders(true).await
}

async fn pick_folders(many: bool) -> Result<Vec<Folder>> {
    let window = crate::platform::picker_window().context("No active window")?;
    let kinds = [kind("public.folder").context("No folder type")?];
    let (tx, rx) = oneshot::channel();
    pick(
        &window,
        Asks::Open {
            kinds: &kinds,
            copies: false,
            many,
        },
        Box::new(move |urls| {
            let _ = tx.send(urls.unwrap_or_default().into_iter().map(Folder::access).collect::<Vec<_>>());
        }),
    )?;
    Ok(rx.await?)
}

/// The intended operation on a file provider item.
#[derive(Clone, Copy)]
pub enum Access {
    /// Read the item without changing it.
    Read,
    /// Update the item or create a child of this directory.
    Write,
    /// Remove this item.
    Delete,
}

/// Coordinate one synchronous operation with Files and other apps. Run on a worker.
/// The accessor must use the URL supplied by the coordinator.
pub fn coordinate<T>(
    item: &Path,
    access: Access,
    run: impl FnOnce(&Path) -> Result<T>,
) -> Result<T> {
    let url = file_url(item)?;
    let result = Cell::new(None);
    let run = Cell::new(Some(run));
    let accessor = block2::StackBlock::new(|ptr: NonNull<NSURL>| {
        // SAFETY: Foundation supplies a valid URL for this synchronous accessor.
        let url = unsafe { ptr.as_ref() };
        if let Some(f) = run.take() {
            result.set(Some(path(url).and_then(|p| f(&p))));
        }
    });
    let coordinator = NSFileCoordinator::new();
    let mut error = None;
    match access {
        Access::Read => coordinator.coordinateReadingItemAtURL_options_error_byAccessor(
            &url,
            NSFileCoordinatorReadingOptions::WithoutChanges,
            Some(&mut error),
            &accessor,
        ),
        Access::Write | Access::Delete => coordinator
            .coordinateWritingItemAtURL_options_error_byAccessor(
                &url,
                if matches!(access, Access::Delete) {
                    NSFileCoordinatorWritingOptions::ForDeleting
                } else {
                    NSFileCoordinatorWritingOptions::empty()
                },
                Some(&mut error),
                &accessor,
            ),
    }
    if let Some(e) = error {
        anyhow::bail!("{e}")
    }
    result.take().context("No access to this file")?
}

/// A coordinated transfer. The destination must not already exist.
#[derive(Clone, Copy)]
pub enum Transfer {
    /// Retain the source.
    Copy,
    /// Move or rename the original.
    Move,
}

/// Coordinate both URLs together so two providers can agree on the transfer.
pub fn transfer(from: &Path, to: &Path, operation: Transfer) -> Result<()> {
    use NSFileCoordinatorWritingOptions as Write;
    let source = file_url(from)?;
    let target = file_url(to)?;
    let coordinator = NSFileCoordinator::new();
    let result = Cell::new(None);
    let accessor = block2::StackBlock::new(|src: NonNull<NSURL>, dst: NonNull<NSURL>| {
        // SAFETY: the coordinator guarantees both URLs live for this callback.
        let (src, dst) = unsafe { (src.as_ref(), dst.as_ref()) };
        let manager = NSFileManager::defaultManager();
        let done = match operation {
            Transfer::Copy => manager.copyItemAtURL_toURL_error(src, dst),
            Transfer::Move => {
                coordinator.itemAtURL_willMoveToURL(src, dst);
                let moved = manager.moveItemAtURL_toURL_error(src, dst);
                if moved.is_ok() {
                    coordinator.itemAtURL_didMoveToURL(src, dst);
                }
                moved
            }
        };
        result.set(Some(done.map_err(|e| anyhow::anyhow!("{e}"))));
    });
    let mut error = None;
    match operation {
        Transfer::Copy => coordinator
            .coordinateReadingItemAtURL_options_writingItemAtURL_options_error_byAccessor(
                &source,
                NSFileCoordinatorReadingOptions::WithoutChanges,
                &target,
                Write::empty(),
                Some(&mut error),
                &accessor,
            ),
        Transfer::Move => coordinator
            .coordinateWritingItemAtURL_options_writingItemAtURL_options_error_byAccessor(
                &source,
                Write::ForMoving,
                &target,
                Write::empty(),
                Some(&mut error),
                &accessor,
            ),
    }
    if let Some(e) = error {
        anyhow::bail!("{e}")
    }
    result.take().context("The transfer was not performed")?
}

fn file_url(item: &Path) -> Result<Retained<NSURL>> {
    Ok(NSURL::fileURLWithPath(&NSString::from_str(
        item.to_str().context("Invalid file name")?,
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_bookmarks_reopen_and_transfers_never_replace_an_item() {
        let base = std::env::temp_dir().join(format!("skaera-test-{}", std::process::id()));
        std::fs::create_dir(&base).unwrap();
        let original = Folder::access(file_url(&base).unwrap());
        let bytes = original.bookmark().unwrap();
        drop(original);
        let (folder, _) = Folder::resolve(&bytes).unwrap();
        let dir = folder.path().unwrap();
        let a = dir.join("a");
        let b = dir.join("b");
        let c = dir.join("c");
        coordinate(&dir, Access::Write, |p| {
            Ok(std::fs::write(p.join("a"), "one")?)
        })
        .unwrap();
        transfer(&a, &b, Transfer::Copy).unwrap();
        std::fs::write(&a, "two").unwrap();
        assert!(transfer(&a, &b, Transfer::Move).is_err());
        transfer(&b, &c, Transfer::Move).unwrap();
        assert_eq!(
            coordinate(&c, Access::Read, |p| Ok(std::fs::read_to_string(p)?)).unwrap(),
            "one"
        );
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "two");
        std::fs::remove_dir_all(&base).unwrap();
    }
}
