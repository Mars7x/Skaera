use super::App;
use crate::{AsyncApp, Task};
use async_io::{Async, Timer};
use futures_lite::{AsyncReadExt, AsyncWriteExt, FutureExt};
use std::{
    fs::{File, TryLockError},
    io::{self, ErrorKind, Read, Write},
    net::Shutdown,
    os::fd::AsRawFd,
    os::unix::net::{UnixListener, UnixStream},
    path::{Path, PathBuf},
    rc::Rc,
    time::{Duration, Instant},
};

/// How long a copy tries to reach one that's opening or closing, before it
/// goes ahead beside it.
const PATIENCE: Duration = Duration::from_secs(5);
/// How long the open copy has to answer. If it's frozen it won't, and another
/// beside it would only write over what it has.
const ANSWER: Duration = Duration::from_secs(2);
/// The longest activation token that's read.
const LONGEST: u64 = 4096;

/// That this is the only copy of an app that's open. Another that's opened has
/// this one's window come forward, and ends.
///
/// It's for an app with one window, that would write over its own files if two
/// of it were open.
///
/// ```no_run
/// # use skaera_core as skaera;
/// # let folder = std::path::Path::new("");
/// # fn application() -> skaera::Application { todo!() }
/// // First of all, before anything is read.
/// let Some(only) = skaera::OnlyCopy::open_in(folder) else {
///     return;
/// };
/// let turn = skaera::SaveTurn::wait_in(folder);
/// let app = application().with_only_copy(only).with_save_turn(turn);
/// app.run(|cx| { /* Open the window. */ });
/// ```
pub struct OnlyCopy(Option<Held>);

struct Held {
    lock: File,
    listener: Rc<Async<UnixListener>>,
    folder: File,
}

/// What came of asking the copy that's open to come forward.
#[derive(Debug, PartialEq)]
enum Asked {
    Came,
    /// It's opening or closing.
    Gone,
    Silent,
}

impl OnlyCopy {
    /// Has this be the only copy that's open in `folder`, which is made if it
    /// isn't there. If one is already, `None`: its window has come forward, and
    /// this copy is to end. `open.lock` and `open.socket` there are for this.
    ///
    /// A copy that's closing doesn't count, though it may still be saving:
    /// [`SaveTurn`](super::SaveTurn) waits for that.
    pub fn open_in(folder: &Path) -> Option<Self> {
        // The desktop only lets a window come forward for the one who was
        // clicked: that's this one, and it hands that over.
        let token = std::env::var("XDG_ACTIVATION_TOKEN").unwrap_or_default();
        Self::open(folder, &token)
    }

    fn open(folder: &Path, token: &str) -> Option<Self> {
        let began = Instant::now();
        loop {
            match Held::take(folder) {
                Ok(Some(held)) => return Some(Self(Some(held))),
                Ok(None) => {}
                Err(error) => {
                    log::warn!("Can’t tell whether another copy is open: {error}");
                    return Some(Self(None));
                }
            }
            match ask(folder, token) {
                Asked::Came => return None,
                // It may have closed by now.
                Asked::Silent => return Held::take(folder).ok()?.map(|held| Self(Some(held))),
                Asked::Gone if began.elapsed() < PATIENCE => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Asked::Gone => {
                    log::warn!("Another copy is open, and can’t be reached");
                    return Some(Self(None));
                }
            }
        }
    }

    /// Has the app's window come forward for as long as the task is kept.
    pub(super) fn hear(&self, cx: &App) -> Option<Task<()>> {
        let listener = self.0.as_ref()?.listener.clone();
        Some(cx.spawn(async move |cx| {
            loop {
                let heard = match listener.accept().await {
                    Ok((other, _)) => answer(other, |token| come_forward(token, cx)).await,
                    Err(error) => Err(error),
                };
                if let Err(error) = heard {
                    log::warn!("Another copy was opened, and couldn’t be heard: {error}");
                    Timer::after(Duration::from_millis(100)).await;
                }
            }
        }))
    }

    /// Lets another be the one that's open. The system does too, should the
    /// app crash.
    pub(super) fn close(self) {
        let Some(held) = self.0 else {
            return;
        };
        // In this order: the next makes a socket of its own once it has the
        // lock. One that has asked already asks again when nobody answers.
        let _ = std::fs::remove_file(socket(&held.folder));
        while held.listener.get_ref().accept().is_ok() {}
        let _ = held.lock.unlock();
    }
}

/// Where the socket is, however long the way to its folder: a socket's own
/// path can only have 107 letters.
fn socket(folder: &File) -> PathBuf {
    PathBuf::from(format!("/proc/self/fd/{}/open.socket", folder.as_raw_fd()))
}

impl Held {
    /// `None` if another has it.
    fn take(folder: &Path) -> io::Result<Option<Self>> {
        std::fs::create_dir_all(folder)?;
        let mut options = File::options();
        let lock = options.create(true).append(true).open(folder.join("open.lock"))?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Ok(None),
            Err(TryLockError::Error(error)) => return Err(error),
        }
        let folder = File::open(folder)?;
        // One that crashed left its own.
        match std::fs::remove_file(socket(&folder)) {
            Err(error) if error.kind() != ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        let listener = Rc::new(Async::new(UnixListener::bind(socket(&folder))?)?);
        Ok(Some(Held { lock, listener, folder }))
    }
}

/// Has the copy that's open in `folder` come forward with `token`.
fn ask(folder: &Path, token: &str) -> Asked {
    let asked = || {
        let mut open = UnixStream::connect(socket(&File::open(folder)?))?;
        open.set_read_timeout(Some(ANSWER))?;
        open.write_all(token.as_bytes())?;
        open.shutdown(Shutdown::Write)?;
        open.read_exact(&mut [0])
    };
    match asked() {
        Ok(()) => Asked::Came,
        Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
            Asked::Silent
        }
        Err(_) => Asked::Gone,
    }
}

/// Hears a copy that was opened out, and tells it once `come` is done.
async fn answer(mut other: Async<UnixStream>, come: impl FnOnce(String)) -> io::Result<()> {
    let mut token = String::new();
    let read = async { (&mut other).take(LONGEST).read_to_string(&mut token).await };
    let late = async {
        Timer::after(ANSWER).await;
        Err(ErrorKind::TimedOut.into())
    };
    read.or(late).await?;
    come(token);
    other.write_all(&[1]).await
}

fn come_forward(token: String, cx: &mut AsyncApp) {
    // An error is that the app has gone.
    let _ = cx.update(|cx| {
        let window = cx.active_window().or_else(|| cx.windows().first().copied());
        let forward = window.map(|window| {
            window.update(cx, |_, window, _| match token.is_empty() {
                true => window.activate_window(),
                false => window.activate_window_with_token(token),
            })
        });
        if let Some(Err(error)) = forward {
            log::warn!("The window didn’t come forward: {error}");
        }
        cx.reopened();
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let name = format!("skaera-only-{}-{name}", std::process::id());
            // Longer than a socket's path can be.
            Self(std::env::temp_dir().join(name).join("a".repeat(120)))
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(self.0.parent().unwrap());
        }
    }

    #[test]
    fn a_second_copy_has_the_first_come_forward() {
        let folder = Folder::new("second");
        let first = OnlyCopy::open(&folder.0, "").unwrap();
        let path = folder.0.clone();
        let second = std::thread::spawn(move || OnlyCopy::open(&path, "a token").is_none());
        let listener = &first.0.as_ref().unwrap().listener;
        let heard = RefCell::new(None);
        futures_lite::future::block_on(async {
            let (other, _) = listener.accept().await.unwrap();
            answer(other, |token| *heard.borrow_mut() = Some(token)).await.unwrap();
        });
        assert_eq!(heard.take().as_deref(), Some("a token"));
        assert!(second.join().unwrap(), "it ends");
    }

    /// Whoever asked as it closed isn't left with no window at all.
    #[test]
    fn one_opened_as_the_first_closes_stays() {
        let folder = Folder::new("closes");
        let first = OnlyCopy::open(&folder.0, "").unwrap();
        let path = folder.0.clone();
        let second = std::thread::spawn(move || {
            OnlyCopy::open(&path, "").is_some_and(|second| second.0.is_some())
        });
        std::thread::sleep(Duration::from_millis(50));
        assert!(!second.is_finished());
        first.close();
        assert!(second.join().unwrap(), "it's the one that's open");
    }

    #[test]
    fn one_that_crashed_is_in_nobodys_way() {
        let folder = Folder::new("crashed");
        let first = OnlyCopy::open(&folder.0, "").unwrap();
        // It ends without a word, and its socket stays.
        drop(first);
        assert!(folder.0.join("open.socket").exists());
        assert!(OnlyCopy::open(&folder.0, "").unwrap().0.is_some());
    }
}
