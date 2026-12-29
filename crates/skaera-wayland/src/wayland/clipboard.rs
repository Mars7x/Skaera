use std::{
    cell::Cell,
    fs::File,
    io::{ErrorKind, Write},
    os::fd::{AsRawFd, BorrowedFd, OwnedFd},
    sync::{Arc, OnceLock},
    time::Instant,
};

use calloop::{LoopHandle, PostAction};
use skaera_core::platform::ResultExt;
use wayland_client::{Connection, protocol::wl_data_offer::WlDataOffer};
use wayland_protocols::wp::primary_selection::zv1::client::zwp_primary_selection_offer_v1::ZwpPrimarySelectionOfferV1;

use crate::{ReadLimits, WaylandClientStatePtr, read_fd};
use skaera_core::{BackgroundExecutor, ClipboardItem, Image, ImageFormat, Task};

/// Text mime types that we'll offer to other programs.
pub(crate) const TEXT_MIME_TYPES: [&str; 3] =
    ["text/plain;charset=utf-8", "UTF8_STRING", "text/plain"];
pub(crate) const FILE_LIST_MIME_TYPE: &str = "text/uri-list";

pub(crate) const KDE_CUT: &str = "application/x-kde-cutselection";
pub(crate) const PORTAL_FILES: &str = "application/vnd.portal.filetransfer";

/// Only KDE's exact affirmative marker means move. A missing or unreadable
/// marker must leave a file list as a copy.
fn kde_cut(marker: Option<&[u8]>) -> bool {
    marker == Some(b"1")
}

/// Text mime types that we'll accept from other programs.
pub(crate) const ALLOWED_TEXT_MIME_TYPES: [&str; 2] = ["text/plain;charset=utf-8", "UTF8_STRING"];

pub(crate) struct Clipboard {
    connection: Connection,
    loop_handle: LoopHandle<'static, WaylandClientStatePtr>,
    self_mime: String,

    // Internal clipboard
    contents: Option<ClipboardItem>,
    primary_contents: Option<ClipboardItem>,

    // External clipboard
    cached_read: Arc<OnceLock<ClipboardItem>>,
    current_offer: Option<DataOffer<WlDataOffer>>,
    cached_primary_read: Option<ClipboardItem>,
    current_primary_offer: Option<DataOffer<ZwpPrimarySelectionOfferV1>>,
}

pub(crate) trait ReceiveData {
    fn receive_data(&self, mime_type: String, fd: BorrowedFd<'_>);
}

impl ReceiveData for WlDataOffer {
    fn receive_data(&self, mime_type: String, fd: BorrowedFd<'_>) {
        self.receive(mime_type, fd);
    }
}

impl ReceiveData for ZwpPrimarySelectionOfferV1 {
    fn receive_data(&self, mime_type: String, fd: BorrowedFd<'_>) {
        self.receive(mime_type, fd);
    }
}

#[derive(Clone, Debug)]
/// Wrapper for `WlDataOffer` and `ZwpPrimarySelectionOfferV1`, used to help track mime types.
pub(crate) struct DataOffer<T: ReceiveData> {
    pub inner: T,
    mime_types: Vec<String>,
    /// When a paste from it is given up, however many of its types are
    /// tried.
    until: Cell<Option<Instant>>,
}

impl<T: ReceiveData> DataOffer<T> {
    pub fn new(offer: T) -> Self {
        Self {
            inner: offer,
            mime_types: Vec::new(),
            until: Cell::new(None),
        }
    }

    pub fn add_mime_type(&mut self, mime_type: String) {
        self.mime_types.push(mime_type)
    }

    pub(super) fn has_mime_type(&self, mime_type: &str) -> bool {
        self.mime_types.iter().any(|t| t == mime_type)
    }

    /// A paste starts: all it reads has
    /// [`ReadLimits::PASTE`]'s time between it.
    fn start_reading(&self) {
        self.until.set(Some(Instant::now() + ReadLimits::PASTE.total));
    }

    fn read_bytes(&self, connection: &Connection, mime_type: &str) -> Option<Vec<u8>> {
        let limits = ReadLimits::PASTE.until(self.until.get());
        if limits.total.is_zero() {
            return None;
        }
        let (fd, write) = std::io::pipe().log_err()?;
        self.inner.receive_data(mime_type.to_string(), unsafe {
            BorrowedFd::borrow_raw(write.as_raw_fd())
        });
        drop(write);

        // The request must reach the source before there's anything to read.
        if !flush(connection) {
            return None;
        }

        match unsafe { read_fd(fd.into(), limits) } {
            Ok(bytes) => Some(bytes),
            Err(err) => {
                log::error!("error reading clipboard pipe: {err:?}");
                None
            }
        }
    }

    fn read_text(&self, connection: &Connection) -> Option<ClipboardItem> {
        let mime_type = self.mime_types.iter().find(|&mime_type| {
            ALLOWED_TEXT_MIME_TYPES
                .iter()
                .any(|&allowed| allowed == mime_type)
        })?;
        let bytes = self.read_bytes(connection, mime_type)?;
        let text_content = match String::from_utf8(bytes) {
            Ok(content) => content,
            Err(e) => {
                log::error!("Failed to convert clipboard content to UTF-8: {}", e);
                return None;
            }
        };

        // Preserve clipboard text byte-for-byte when saving it as a file.
        let result = text_content;
        Some(ClipboardItem::new_string(result))
    }

    fn read_files(&self, connection: &Connection) -> Option<ClipboardItem> {
        for mime in ["x-special/gnome-copied-files", FILE_LIST_MIME_TYPE] {
            if !self.has_mime_type(mime) {
                continue;
            }
            let text = String::from_utf8(self.read_bytes(connection, mime)?).ok()?;
            if text.len() > 1024 * 1024 {
                return None;
            }
            let (cut, text) = if mime == "x-special/gnome-copied-files" {
                let (action, uris) = text.split_once('\n')?;
                if !matches!(action.trim(), "cut" | "copy") {
                    return None;
                }
                (action.trim() == "cut", uris.to_string())
            } else {
                let cut = self.has_mime_type(KDE_CUT)
                    && kde_cut(self.read_bytes(connection, KDE_CUT).as_deref());
                (cut, text)
            };
            if mime == FILE_LIST_MIME_TYPE && text.lines().filter(|l| !l.is_empty() && !l.starts_with('#')).any(|l| !l.starts_with("file:")) { continue; }
            return Some(ClipboardItem::new_string_with_metadata(
                text,
                if cut {
                    "skaera:files:cut"
                } else {
                    "skaera:files:copy"
                }
                .into(),
            ));
        }
        None
    }

    fn read_item(&self, connection: &Connection) -> Option<ClipboardItem> {
        self.start_reading();
        self.read_files(connection)
            .or_else(|| self.read_image(connection))
            .or_else(|| self.read_text(connection))
            .or_else(|| self.read_html(connection))
            .or_else(|| self.read_uri_text(connection))
    }

    fn read_uri_text(&self, connection: &Connection) -> Option<ClipboardItem> {
        if !self.has_mime_type(FILE_LIST_MIME_TYPE) { return None; }
        Some(ClipboardItem::new_string(String::from_utf8(self.read_bytes(connection, FILE_LIST_MIME_TYPE)?).ok()?))
    }

    fn read_html(&self, connection: &Connection) -> Option<ClipboardItem> {
        if !self.has_mime_type("text/html") { return None; }
        let text = String::from_utf8(self.read_bytes(connection, "text/html")?).ok()?;
        Some(ClipboardItem::new_string_with_metadata(text, "skaera:clipboard:html".into()))
    }

    fn read_image(&self, connection: &Connection) -> Option<ClipboardItem> {
        for format in ImageFormat::ALL {
            let mime_type = format.mime_type();
            if !self.has_mime_type(mime_type) {
                continue;
            }

            if let Some(bytes) = self.read_bytes(connection, mime_type) {
                return Some(Image::from_bytes(format, bytes).into());
            }
        }
        None
    }
}

/// Sends what's queued for the compositor, waiting (in `poll`, briefly)
/// while its socket is full rather than failing.
fn flush(connection: &Connection) -> bool {
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(500);
    loop {
        match connection.flush() {
            Ok(()) => return true,
            Err(wayland_backend::client::WaylandError::Io(error))
                if error.kind() == ErrorKind::WouldBlock
                    && std::time::Instant::now() < deadline =>
            {
                let backend = connection.backend();
                let mut pollfd = libc::pollfd {
                    fd: backend.poll_fd().as_raw_fd(),
                    events: libc::POLLOUT,
                    revents: 0,
                };
                unsafe { libc::poll(&mut pollfd, 1, 50) };
            }
            Err(error) => {
                log::error!("Couldn't send a clipboard request to the compositor: {error}");
                return false;
            }
        }
    }
}

impl Clipboard {
    pub fn new(
        connection: Connection,
        loop_handle: LoopHandle<'static, WaylandClientStatePtr>,
    ) -> Self {
        Self {
            connection,
            loop_handle,
            self_mime: format!("pid/{}", std::process::id()),

            contents: None,
            primary_contents: None,

            cached_read: Arc::default(),
            current_offer: None,
            cached_primary_read: None,
            current_primary_offer: None,
        }
    }

    pub fn set(&mut self, item: ClipboardItem) {
        self.cached_read = Arc::default();
        self.current_offer = None;
        self.contents = Some(item);
    }

    pub fn set_primary(&mut self, item: ClipboardItem) {
        self.primary_contents = Some(item);
    }

    pub(super) fn owns_offer(&self, offer: &WlDataOffer) -> bool {
        self.current_offer.as_ref().is_some_and(|item| item.inner == *offer)
    }

    pub fn set_offer(&mut self, data_offer: Option<DataOffer<WlDataOffer>>) {
        if data_offer.is_none() {
            self.contents = None;
        }
        self.cached_read = Arc::default();
        self.current_offer = data_offer;
    }

    pub fn set_primary_offer(&mut self, data_offer: Option<DataOffer<ZwpPrimarySelectionOfferV1>>) {
        self.cached_primary_read = None;
        self.current_primary_offer = data_offer;
    }

    pub fn self_mime(&self) -> String {
        self.self_mime.clone()
    }

    pub fn send(&self, mime_type: String, fd: OwnedFd) {
        if let Some(contents) = &self.contents
            && let Some(text) = contents.text()
        {
            let cut = contents.metadata().is_some_and(|m| m == "skaera:files:cut");
            let text = if mime_type == KDE_CUT {
                u8::from(cut).to_string()
            } else if mime_type == "x-special/gnome-copied-files" {
                let action = if cut {
                    "cut"
                } else {
                    "copy"
                };
                format!("{action}\n{}", text.replace("\r\n", "\n"))
            } else {
                text
            };
            self.send_internal(fd, text.into_bytes());
        }
    }

    pub fn send_primary(&self, _mime_type: String, fd: OwnedFd) {
        if let Some(text) = self
            .primary_contents
            .as_ref()
            .and_then(|contents| contents.text())
        {
            self.send_internal(fd, text.as_bytes().to_owned());
        }
    }

    pub fn read(&mut self) -> Option<ClipboardItem> {
        let Some(offer) = self.current_offer.as_ref() else {
            return self.contents.clone();
        };
        if let Some(cached) = self.cached_read.get().cloned() {
            return Some(cached);
        }

        if offer.has_mime_type(&self.self_mime) {
            return self.contents.clone();
        }

        let item = offer.read_item(&self.connection)?;
        Some(self.cached_read.get_or_init(|| item).clone())
    }

    /// Snapshot the offer while it is current, then do all pipe I/O
    /// off the UI thread. A later selection owns its own cache.
    pub(super) fn read_async(&self, executor: &BackgroundExecutor) -> Task<Option<ClipboardItem>> {
        let Some(offer) = self.current_offer.as_ref() else {
            return Task::ready(self.contents.clone());
        };
        if let Some(item) = self.cached_read.get().cloned() {
            return Task::ready(Some(item));
        }
        if offer.has_mime_type(&self.self_mime) {
            return Task::ready(self.contents.clone());
        }
        let offer = offer.clone();
        let connection = self.connection.clone();
        let cache = self.cached_read.clone();
        executor.spawn(async move {
            let item = offer.read_item(&connection)?;
            Some(cache.get_or_init(|| item).clone())
        })
    }

    pub fn read_primary(&mut self) -> Option<ClipboardItem> {
        let offer = self.current_primary_offer.as_ref()?;
        if let Some(cached) = self.cached_primary_read.clone() {
            return Some(cached);
        }

        if offer.has_mime_type(&self.self_mime) {
            return self.primary_contents.clone();
        }

        offer.start_reading();
        let item = offer
            .read_text(&self.connection)
            .or_else(|| offer.read_image(&self.connection))?;

        self.cached_primary_read = Some(item.clone());
        Some(item)
    }

    pub(super) fn send_internal(&self, fd: OwnedFd, bytes: Vec<u8>) {
        // A receiver that stops reading must not block the UI event loop.
        let flags = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_GETFL) };
        if flags < 0
            || unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0
        {
            return;
        }
        let mut written = 0;
        self.loop_handle
            .insert_source(
                calloop::generic::Generic::new(
                    File::from(fd),
                    calloop::Interest::WRITE,
                    calloop::Mode::Level,
                ),
                move |_, file, _| {
                    let file = unsafe { file.get_mut() };
                    loop {
                        match file.write(&bytes[written..]) {
                            Ok(n) if written + n == bytes.len() => {
                                written += n;
                                break Ok(PostAction::Remove);
                            }
                            Ok(0) => break Ok(PostAction::Remove),
                            Ok(n) => written += n,
                            Err(err) if err.kind() == ErrorKind::WouldBlock => {
                                break Ok(PostAction::Continue);
                            }
                            Err(_) => break Ok(PostAction::Remove),
                        }
                    }
                },
            )
            .log_err();
    }
}

#[cfg(test)]
mod tests {
    use super::kde_cut;

    #[test]
    fn kde_only_moves_on_an_explicit_cut() {
        assert!(kde_cut(Some(b"1")));
        for marker in [None, Some(&b"0"[..]), Some(b""), Some(b"1x"), Some(b"true")] {
            assert!(!kde_cut(marker));
        }
    }
}
