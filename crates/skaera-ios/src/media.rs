//! User-selected Photos items and the system's document preview.
use crate::uikit::UIResponder;
use anyhow::{Context, Result, ensure};
use futures::channel::oneshot;
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, class, define_class, msg_send};
use objc2_foundation::{NSArray, NSError, NSItemProvider, NSString, NSURL};
use std::{cell::RefCell, path::Path};

#[link(name = "PhotosUI", kind = "framework")]
unsafe extern "C" {}

fn presenter() -> Result<Retained<AnyObject>> {
    let window = crate::platform::picker_window().context("No active window")?;
    // SAFETY: the platform owns a UIWindow. We present only on its root, on the main thread.
    unsafe {
        let root: Option<Retained<AnyObject>> = msg_send![&*window, rootViewController];
        let root = root.context("No root view controller")?;
        let current: Option<Retained<AnyObject>> = msg_send![&*root, presentedViewController];
        ensure!(current.is_none(), "Close the current sheet first");
        Ok(root)
    }
}

type Results = oneshot::Sender<Vec<Retained<NSItemProvider>>>;

define_class!(
    // SAFETY: UIKit retains neither delegate. All delegate state lives on the main thread.
    #[unsafe(super(UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SkaeraMediaDelegate"]
    #[ivars = RefCell<Option<Results>>]
    struct Delegate;
    impl Delegate {
        #[unsafe(method(picker:didFinishPicking:))]
        fn selected(&self, picker: &AnyObject, results: &NSArray<AnyObject>) {
            // SAFETY: PHPickerResult has a nonnull itemProvider. No completion requested.
            let providers = unsafe {
                let _: () = msg_send![picker, dismissViewControllerAnimated: true, completion: std::ptr::null::<AnyObject>()];
                results.to_vec().iter().map(|item| {
                    let provider: Retained<NSItemProvider> = msg_send![item, itemProvider];
                    provider
                }).collect()
            };
            if let Some(sender) = self.ivars().borrow_mut().take() {
                let _ = sender.send(providers);
            }
        }

        #[unsafe(method(documentInteractionControllerViewControllerForPreview:))]
        fn preview_controller(&self, _: &AnyObject) -> *mut AnyObject {
            let Some(window) = crate::platform::picker_window() else {return std::ptr::null_mut()};
            // SAFETY: UIWindow keeps the root view controller alive.
            unsafe { msg_send![&*window, rootViewController] }
        }
    }
);

thread_local! {
    static DELEGATE: Retained<Delegate> = {
        let main = MainThreadMarker::new().expect("UIKit main thread");
        let object = Delegate::alloc(main).set_ivars(RefCell::new(None));
        // SAFETY: this is a newly allocated delegate, initialized once.
        unsafe { msg_send![super(object), init] }
    };
    static PREVIEW: RefCell<Option<Retained<AnyObject>>> = const {RefCell::new(None)};
}

/// Open a local document with Quick Look. Its file must remain available while presented.
pub fn preview(path: &Path) -> Result<()> {
    let _root = presenter()?;
    let url = NSURL::fileURLWithPath(&NSString::from_str(path.to_str().context("Invalid path")?));
    // SAFETY: UIKit's document interaction controller uses a weak delegate.
    unsafe {
        let controller: Retained<AnyObject> =
            msg_send![class!(UIDocumentInteractionController), interactionControllerWithURL: &*url];
        DELEGATE.with(|delegate| {
            let _: () = msg_send![&*controller, setDelegate: &**delegate];
        });
        let shown: bool = msg_send![&*controller, presentPreviewAnimated: true];
        ensure!(shown, "No preview available for this file");
        PREVIEW.set(Some(controller));
    }
    Ok(())
}

/// A Photos selection. Its temporary URL must be consumed inside the callback.
pub struct Photo(Retained<NSItemProvider>);

/// The system Photos browser. No permission to index the user's whole library is needed.
pub async fn pick_photos() -> Result<Vec<Photo>> {
    let root = presenter()?;
    let (tx, rx) = oneshot::channel();
    // SAFETY: PHPickerConfiguration and PHPickerViewController are UIKit objects on the main thread.
    unsafe {
        let config: Retained<AnyObject> = msg_send![class!(PHPickerConfiguration), new];
        let _: () = msg_send![&*config, setSelectionLimit: 0usize];
        let picker: Allocated<AnyObject> = msg_send![class!(PHPickerViewController), alloc];
        let picker: Retained<AnyObject> = msg_send![picker, initWithConfiguration: &*config];
        DELEGATE.with(|delegate| {
            delegate.ivars().replace(Some(tx));
            let _: () = msg_send![&*picker, setDelegate: &**delegate];
        });
        let _: () = msg_send![&*root, presentViewController: &*picker, animated: true, completion: std::ptr::null::<AnyObject>()];
    }
    Ok(rx.await?.into_iter().map(Photo).collect())
}

impl Photo {
    /// Load one representation at a time. The provider deletes the temporary file on return.
    pub async fn read<T: Send + 'static>(
        &self,
        use_file: impl FnOnce(&Path) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let identifier = self
            .0
            .registeredTypeIdentifiers()
            .firstObject()
            .context("No file representation")?;
        let (tx, rx) = oneshot::channel();
        let pending = std::sync::Mutex::new(Some((tx, use_file)));
        let completion = block2::RcBlock::new(move |url: *mut NSURL, error: *mut NSError| {
            let Some((sender, read)) = pending.lock().unwrap().take() else {
                return;
            };
            // SAFETY: both optional callback parameters are valid during the callback.
            let result = unsafe {
                if let Some(e) = error.as_ref() {
                    Err(anyhow::anyhow!("{e}"))
                } else if let Some(path) = url.as_ref().and_then(|u| u.path()) {
                    read(Path::new(&path.to_string()))
                } else {
                    Err(anyhow::anyhow!("Photo unavailable"))
                }
            };
            let _ = sender.send(result);
        });
        // SAFETY: the callback owns only Send values behind a mutex.
        let _progress = unsafe {
            self.0
                .loadFileRepresentationForTypeIdentifier_completionHandler(&identifier, &completion)
        };
        rx.await?
    }
}
