use futures::Future;
use std::{
    env,
    ops::AddAssign,
    panic::Location,
    pin::Pin,
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Poll},
    time::Instant,
};

macro_rules! debug_panic {
    ( $($fmt_arg:tt)* ) => {
        if cfg!(debug_assertions) {
            panic!( $($fmt_arg)* );
        } else {
            let backtrace = std::backtrace::Backtrace::capture();
            log::error!("{}\n{:?}", format_args!($($fmt_arg)*), backtrace);
        }
    };
}
pub(crate) use debug_panic;

pub fn post_inc<T: From<u8> + AddAssign<T> + Copy>(value: &mut T) -> T {
    let prev = *value;
    *value += T::from(1);
    prev
}

/// Whether `SKAERA_MEASUREMENTS` is set (`1` or `true`): frame times and
/// startup steps are then printed to standard error.
pub fn measurements_enabled() -> bool {
    static SKAERA_MEASUREMENTS: OnceLock<bool> = OnceLock::new();
    *SKAERA_MEASUREMENTS.get_or_init(|| {
        env::var("SKAERA_MEASUREMENTS")
            .map(|measurements| measurements == "1" || measurements == "true")
            .unwrap_or(false)
    })
}

/// What the last step of starting is called: later ones aren't said.
pub const FIRST_FRAME: &str = "first frame drawn";

/// With `SKAERA_MEASUREMENTS` set, prints how long after the first mark
/// (the app being made) a startup step finished: `startup: <step> at 12.3 ms`.
pub fn mark_startup(step: &str) {
    static FIRST: OnceLock<Instant> = OnceLock::new();
    static DONE: AtomicBool = AtomicBool::new(false);
    let first = *FIRST.get_or_init(Instant::now);
    if measurements_enabled() && !DONE.load(Ordering::Relaxed) {
        let at = first.elapsed().as_secs_f64() * 1000.;
        eprintln!("startup: {step} at {at:.1} ms");
        DONE.store(step == FIRST_FRAME, Ordering::Relaxed);
    }
}

pub fn measure<R>(label: &str, f: impl FnOnce() -> R) -> R {
    if measurements_enabled() {
        let start = Instant::now();
        let result = f();
        let elapsed = start.elapsed();
        eprintln!("{}: {:?}", label, elapsed);
        result
    } else {
        f()
    }
}

/// Logs an error and carries on, for failures nothing can be handed back
/// to (in the core and in platform backends).
pub trait ResultExt<E> {
    /// The success type.
    type Ok;

    /// The value, or `None` with the error logged, under the target of the
    /// crate and module it happened in.
    fn log_err(self) -> Option<Self::Ok>;
}

impl<T, E> ResultExt<E> for Result<T, E>
where
    E: std::fmt::Debug,
{
    type Ok = T;

    #[track_caller]
    fn log_err(self) -> Option<T> {
        match self {
            Ok(value) => Some(value),
            Err(error) => {
                log_error_with_caller(*Location::caller(), error, log::Level::Error);
                None
            }
        }
    }
}

fn log_error_with_caller<E>(caller: core::panic::Location<'_>, error: E, level: log::Level)
where
    E: std::fmt::Debug,
{
    let file = caller.file();
    // In this codebase all crates reside in a `crates` directory,
    // so discard the prefix up to that segment to find the crate name
    let target = file
        .split_once("crates/")
        .and_then(|(_, s)| s.split_once("/src/"));

    let module_path = target.map(|(krate, module)| {
        krate.to_owned() + "::" + &module.trim_end_matches(".rs").replace('/', "::")
    });
    log::logger().log(
        &log::Record::builder()
            .target(target.map_or("", |(krate, _)| krate))
            .module_path(module_path.as_deref())
            .args(format_args!("{:?}", error))
            .file(Some(caller.file()))
            .line(Some(caller.line()))
            .level(level)
            .build(),
    );
}

pub trait TryFutureExt {
    fn log_tracked_err(self, location: core::panic::Location<'static>) -> LogErrorFuture<Self>
    where
        Self: Sized;
}

impl<F, T, E> TryFutureExt for F
where
    F: Future<Output = Result<T, E>>,
    E: std::fmt::Debug,
{
    fn log_tracked_err(self, location: core::panic::Location<'static>) -> LogErrorFuture<Self>
    where
        Self: Sized,
    {
        LogErrorFuture(self, log::Level::Error, location)
    }
}

#[must_use]
pub struct LogErrorFuture<F>(F, log::Level, core::panic::Location<'static>);

impl<F, T, E> Future for LogErrorFuture<F>
where
    F: Future<Output = Result<T, E>>,
    E: std::fmt::Debug,
{
    type Output = Option<T>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context) -> Poll<Self::Output> {
        let level = self.1;
        let location = self.2;
        let inner = unsafe { Pin::new_unchecked(&mut self.get_unchecked_mut().0) };
        match inner.poll(cx) {
            Poll::Ready(output) => Poll::Ready(match output {
                Ok(output) => Some(output),
                Err(error) => {
                    log_error_with_caller(location, error, level);
                    None
                }
            }),
            Poll::Pending => Poll::Pending,
        }
    }
}

pub struct Deferred<F: FnOnce()>(Option<F>);

impl<F: FnOnce()> Drop for Deferred<F> {
    fn drop(&mut self) {
        if let Some(f) = self.0.take() {
            f()
        }
    }
}

/// Run the given function when the returned value is dropped.
#[must_use]
pub fn defer<F: FnOnce()>(f: F) -> Deferred<F> {
    Deferred(Some(f))
}
