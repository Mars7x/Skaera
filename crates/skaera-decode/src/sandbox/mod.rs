//! Decoding pictures in sandboxed worker processes.
//!
//! Image decoders parse whatever bytes they're given, and are where most
//! memory-safety bugs in image handling have been found. A picture from a
//! file, the web or the clipboard is decoded in a worker: the app's own
//! executable, started again (`/proc/self/exe`), that before reading
//! anything gives up every file, every descriptor but its socket, any way
//! to start a program, thread or connection, and runnable memory, and has
//! its memory capped. If a decoder is exploited, the attacker has a process
//! that can only read pictures from the app and send pixels back.
//!
//! - Call [`dispatch`] first thing in `main`. In a worker it never returns;
//!   in the app it returns at once and lets workers start.
//! - [`decode_image`] and [`probe_image`] decode in a worker. Skaera's image
//!   loader uses them for everything but pictures compiled into the app.
//! - With `SKAERA_NO_SANDBOX=1` they decode in-process. Without `dispatch`
//!   they fail with [`DecodeError::Sandbox`] in a release build, rather
//!   than decode unconfined; in a test or debug build they decode
//!   in-process, and a warning says so once.
//!
//! `docs/sandboxing.md` has the threat model, the system calls allowed, and
//! how to test it.

mod policy;
mod pool;
mod protocol;
mod worker;

use crate::{DecodeError, DecodeTarget, DecodedImage, ImageInfo};
use parking_lot::Mutex;
use pool::Pool;
use std::{
    ffi::OsStr,
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

/// The argument a worker is started with. It's versioned, though a worker
/// is always the same executable as its app (see `WORKER_EXE`).
pub(crate) const WORKER_ARG: &str = "--skaera-decode-worker-v1";

static DISPATCHED: AtomicBool = AtomicBool::new(false);
static LIMITS: Mutex<Option<Limits>> = Mutex::new(None);
static POOL: OnceLock<Mode> = OnceLock::new();
/// [`Limits::memory`] by default.
pub(crate) const DEFAULT_MEMORY: u64 = 2 << 30;

/// Runs this process as a decode worker if it was started as one, and
/// otherwise returns at once, letting [`decode_image`] start workers.
///
/// Call it first in `main`, before anything else: before a thread is
/// started, a window opened or an argument read. A worker locks itself
/// down only if it's still the process's only thread.
pub fn dispatch() {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() == Some(OsStr::new(WORKER_ARG)) {
        std::process::exit(worker::run(args));
    }
    DISPATCHED.store(true, Ordering::Release);
}

/// How many workers, and what each may take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// The most workers at once. By default one fewer than the CPU's cores,
    /// at most four.
    pub workers: usize,
    /// The bytes each worker's decoders may map (`RLIMIT_AS`, on top of the
    /// program and fonts already mapped), and the most a picture's pixels
    /// may take. 2 GiB by default: a 100-megapixel photo decodes in about
    /// 1.2 GiB.
    pub memory: u64,
    /// How long a worker has for one picture before it's killed. 10 s by
    /// default.
    pub timeout: Duration,
    /// The biggest encoded picture sent to a worker. 256 MiB by default.
    pub max_input: u64,
}

impl Default for Limits {
    fn default() -> Self {
        let cores = std::thread::available_parallelism().map_or(2, |n| n.get());
        Self {
            workers: cores.saturating_sub(1).clamp(1, 4),
            memory: DEFAULT_MEMORY,
            timeout: Duration::from_secs(10),
            max_input: 256 << 20,
        }
    }
}

/// Sets the workers' limits. Only before the first picture is decoded:
/// later it's ignored, with a warning.
pub fn set_limits(limits: Limits) {
    if POOL.get().is_some() {
        log::warn!("sandbox::set_limits came after the first picture was decoded: ignored");
        return;
    }
    crate::set_memory_limit(limits.memory);
    *LIMITS.lock() = Some(limits);
}

fn limits() -> Limits {
    LIMITS.lock().unwrap_or_default()
}

/// Whether [`dispatch`] has run in this process (as an app, not a worker).
pub fn dispatched() -> bool {
    DISPATCHED.load(Ordering::Acquire)
}

/// Warns if [`dispatch`] hasn't run, for an app's start
/// (`skaera::Application::new`) to call: its pictures from outside it would
/// fail in a release build, or decode unconfined in a debug one.
pub fn warn_unless_dispatched() {
    if !dispatched() && !std::env::var_os("SKAERA_NO_SANDBOX").is_some_and(|value| value == "1") {
        log::warn!(
            "skaera::sandbox::dispatch() wasn't called first in main: pictures from \
             outside the app {}",
            if cfg!(debug_assertions) {
                "will be decoded in-process, without a sandbox (debug builds only)"
            } else {
                "won't be decoded"
            }
        );
    }
}

/// Where pictures from outside the app are decoded.
enum Mode {
    Workers(Pool),
    /// In-process: `SKAERA_NO_SANDBOX=1`, or a test or debug build without
    /// [`dispatch`].
    InProcess,
    /// Nowhere: a release build without [`dispatch`]. Every picture fails,
    /// rather than be decoded unconfined.
    Refused,
}

/// Where pictures are decoded, decided at the first one.
fn mode() -> &'static Mode {
    POOL.get_or_init(|| {
        if std::env::var_os("SKAERA_NO_SANDBOX").is_some_and(|value| value == "1") {
            log::info!("SKAERA_NO_SANDBOX=1: pictures are decoded in-process");
            return Mode::InProcess;
        }
        if dispatched() {
            return Mode::Workers(Pool::new(limits()));
        }
        // Tests (and Skiff's and Jellyfiche's UI tests) don't call `dispatch`;
        // in a debug build an app that doesn't is told so by
        // `skaera::Application::new`.
        if cfg!(any(test, debug_assertions)) {
            log::warn!(
                "skaera::sandbox::dispatch() wasn't called at the start of main: \
                 pictures are decoded in-process, without a sandbox (debug builds only)"
            );
            Mode::InProcess
        } else {
            log::error!(
                "skaera::sandbox::dispatch() wasn't called at the start of main: \
                 pictures from outside the app won't be decoded \
                 (SKAERA_NO_SANDBOX=1 decodes them in-process)"
            );
            Mode::Refused
        }
    })
}

/// The pool, `Ok(None)` to decode in-process, or why there's neither.
fn pool() -> Result<Option<&'static Pool>, DecodeError> {
    match mode() {
        Mode::Workers(pool) => Ok(Some(pool)),
        Mode::InProcess => Ok(None),
        Mode::Refused => Err(DecodeError::Sandbox(
            "sandbox::dispatch() wasn't called at the start of main".into(),
        )),
    }
}

/// Whether pictures are decoded in workers (`false`: in-process, or not at
/// all).
pub fn is_enabled() -> bool {
    matches!(mode(), Mode::Workers(_))
}

/// How many pictures can be decoded at once: the workers, or (in-process)
/// `None`, for the caller to decide.
pub fn concurrency() -> Option<usize> {
    match mode() {
        Mode::Workers(pool) => Some(pool.size()),
        Mode::InProcess | Mode::Refused => None,
    }
}

/// Decodes a picture at `target` in a worker (or in-process, see the
/// module's docs). Blocks until it's done: call it from a background task.
/// Pictures given no source share workers; [`decode_image_from`] keeps
/// each source's to its own.
pub fn decode_image(bytes: &[u8], target: DecodeTarget) -> Result<DecodedImage, DecodeError> {
    decode_image_from("", bytes, target)
}

/// Decodes a picture from `source` at `target` in a worker that decodes
/// for that source only (or in-process, see the module's docs).
///
/// `source` names where the picture came from: its folder, its host. A
/// picture that took its worker over then reaches no picture from anywhere
/// else, only others from the same place. [`source_of`] names a file's.
pub fn decode_image_from(
    source: &str,
    bytes: &[u8],
    target: DecodeTarget,
) -> Result<DecodedImage, DecodeError> {
    match pool()? {
        Some(pool) => pool.decode(source, bytes, target),
        None => crate::decode_image(bytes, target),
    }
}

/// Reads a picture's size in a worker (or in-process, see the module's
/// docs), as [`decode_image`] decodes it.
pub fn probe_image(bytes: &[u8]) -> Result<ImageInfo, DecodeError> {
    probe_image_from("", bytes)
}

/// Reads a picture's size in a worker for `source` only, as
/// [`decode_image_from`] decodes it.
pub fn probe_image_from(source: &str, bytes: &[u8]) -> Result<ImageInfo, DecodeError> {
    match pool()? {
        Some(pool) => pool.probe(source, bytes),
        None => crate::probe_image(bytes),
    }
}

/// The source a file's pictures belong to: its folder.
pub fn source_of(path: &std::path::Path) -> String {
    path.parent()
        .map(|folder| folder.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Hooks for the sandbox's own tests: make a worker try what it mustn't,
/// or misbehave. Not for apps: only built with the `test-ops` feature,
/// which this crate's tests turn on.
#[cfg(any(test, feature = "test-ops"))]
#[doc(hidden)]
pub mod testing {
    pub use super::protocol::TestOp;
    use crate::DecodeError;

    /// Has a worker try `op`; the errno it failed with, or 0 if it was
    /// allowed. An error if there are no workers, or the worker died.
    pub fn run_in_worker(op: TestOp) -> Result<u32, DecodeError> {
        match super::pool()? {
            Some(pool) => pool.test(op),
            None => Err(DecodeError::Sandbox("not sandboxed".into())),
        }
    }

    /// Applies only the Landlock step to this process; whether it applied
    /// and with which ABI.
    pub fn apply_landlock_only() -> Option<u32> {
        // SAFETY: prctl with integer arguments only; Landlock needs it.
        unsafe { libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) };
        match super::policy::landlock() {
            super::policy::Landlock::Applied(abi) => Some(abi),
            super::policy::Landlock::Unavailable(_) => None,
        }
    }
}
