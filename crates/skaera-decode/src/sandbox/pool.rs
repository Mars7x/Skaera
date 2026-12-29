//! The app's side: a pool of persistent decode workers, started on demand
//! up to its size, each doing one request at a time.
//!
//! A worker that crashes, runs out of memory or takes longer than the
//! timeout over one picture is killed and forgotten; that request fails and
//! the next one starts a new worker. Workers that keep dying are started
//! again after a growing delay, so a broken setup doesn't spin.
//!
//! A worker decodes for one source only (a folder, a host: the caller
//! names it), the one of the first picture it's given. A picture that took
//! a worker over could otherwise see and alter the pictures it decodes
//! after, from anywhere. A picture from a source no idle worker is for
//! takes a fresh one: started if there's room, or in place of the idle
//! worker left longest.

use super::{
    Limits, WORKER_ARG,
    protocol::{self, HEADER, INLINE_MAX, Kind, MESSAGE_MAX, Request, Response},
};
use crate::{DecodeError, DecodeTarget, DecodedImage, ImageInfo};
use rustix::{
    event::{PollFd, PollFlags, Timespec},
    fd::{AsFd, OwnedFd},
    net::{AddressFamily, SocketFlags, SocketType},
};
use std::{
    os::unix::process::ExitStatusExt,
    process::{Child, Command, Stdio},
    sync::{
        Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

/// How long a new worker has to say hello: it loads the system's fonts
/// first.
const START_TIMEOUT: Duration = Duration::from_secs(10);

pub(super) struct Pool {
    limits: Limits,
    state: Mutex<State>,
    /// Signalled when a worker goes back idle or is lost.
    changed: Condvar,
    spawner: Mutex<mpsc::Sender<Spawn>>,
}

#[derive(Default)]
struct State {
    idle: Vec<Worker>,
    /// Workers idle, busy or starting.
    live: usize,
    /// Workers lost in a row (crashed, timed out or failed to start)
    /// without a request answered in between.
    failures: u32,
    /// No new worker before this.
    retry_at: Option<Instant>,
}

struct Worker {
    child: Child,
    socket: OwnedFd,
    /// The source it decodes for (hashed), once it has been given a picture.
    source: Option<u64>,
}

/// A source's key: its name hashed.
fn source_key(source: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    source.hash(&mut hasher);
    hasher.finish()
}

/// Why a request didn't get an answer from its worker.
enum Lost {
    /// The worker is fine; the picture isn't.
    Picture(DecodeError),
    /// The worker had gone before it read the picture (killed while
    /// idle, say): why. The picture is tried on another.
    Idle(String),
    /// The worker is gone or unusable: why.
    Worker(String),
}

/// A request to start a worker with this memory limit, and where to send it.
type Spawn = (u64, mpsc::Sender<std::io::Result<(Child, OwnedFd)>>);

/// The delay before starting a worker after `failures` lost in a row: none
/// after one (a bad picture), then from a tenth of a second doubling up to
/// ten seconds.
fn backoff(failures: u32) -> Duration {
    match failures {
        0 | 1 => Duration::ZERO,
        n => Duration::from_millis(100u64 << (n - 2).min(7)).min(Duration::from_secs(10)),
    }
}

impl Pool {
    pub(super) fn new(limits: Limits) -> Self {
        Self {
            limits,
            state: Mutex::new(State::default()),
            changed: Condvar::new(),
            spawner: Mutex::new(spawner()),
        }
    }

    pub(super) fn size(&self) -> usize {
        self.limits.workers
    }

    pub(super) fn decode(
        &self,
        source: &str,
        bytes: &[u8],
        target: DecodeTarget,
    ) -> Result<DecodedImage, DecodeError> {
        let memory = self.limits.memory;
        self.request(source, Kind::Decode(target), bytes, |response, fd| {
            match (response, fd) {
                (
                    Response::Decoded {
                        info,
                        frames,
                        memfd_len,
                        color_space,
                        peak,
                    },
                    Some(fd),
                ) => protocol::read_frames(
                    fd,
                    protocol::DecodedHeader {
                        info,
                        frames,
                        memfd_len,
                        color_space,
                        peak,
                    },
                    target,
                    memory,
                )
                .map_err(|error| error.to_string()),
                _ => Err("not a decoded picture".into()),
            }
        })
    }

    pub(super) fn probe(&self, source: &str, bytes: &[u8]) -> Result<ImageInfo, DecodeError> {
        self.request(source, Kind::Probe, bytes, |response, fd| {
            match (response, fd) {
                (Response::Probed(info), None) => Ok(info),
                _ => Err("not a probed size".into()),
            }
        })
    }

    #[cfg(any(test, feature = "test-ops"))]
    pub(super) fn test(&self, op: protocol::TestOp) -> Result<u32, DecodeError> {
        self.request("", Kind::Test(op), &[], |response, fd| match (response, fd) {
            (Response::Tested { errno }, None) => Ok(errno),
            _ => Err("not a test's result".into()),
        })
    }

    /// Sends a request to a worker for `source`, waits for its answer, and
    /// has `accept` check and read it. A worker whose answer `accept`
    /// refuses (the wrong kind, pixels that don't add up) is killed rather
    /// than given another picture: it's misbehaving, or been taken over.
    fn request<T>(
        &self,
        source: &str,
        kind: Kind,
        input: &[u8],
        accept: impl FnOnce(Response, Option<OwnedFd>) -> Result<T, String>,
    ) -> Result<T, DecodeError> {
        let source = source_key(source);
        if input.len() as u64 > self.limits.max_input {
            return Err(DecodeError::Invalid(format!(
                "the picture is bigger than {} MiB",
                self.limits.max_input >> 20
            )));
        }
        // Another try only if the worker had gone before it got the picture
        // (it wasn't this picture's doing), until every idle one is tried.
        let mut tries = self.limits.workers + 1;
        loop {
            tries -= 1;
            let mut worker = self.take(source)?;
            // It has this source's picture now, whatever comes of it.
            worker.source = Some(source);
            let why = match worker.exchange(kind, input, self.limits.timeout) {
                Ok((Response::Failed, message, None)) => {
                    self.give_back(worker, true);
                    return Err(DecodeError::Invalid(
                        String::from_utf8_lossy(&message).into_owned(),
                    ));
                }
                Ok((response, _, fd)) => match accept(response, fd) {
                    Ok(answer) => {
                        self.give_back(worker, true);
                        return Ok(answer);
                    }
                    Err(why) => format!("its reply was invalid: {why}"),
                },
                Err(Lost::Picture(error)) => {
                    self.give_back(worker, false);
                    return Err(error);
                }
                Err(Lost::Idle(why)) if tries > 0 => {
                    let status = worker.kill();
                    self.lost();
                    log::warn!("A sandboxed image decoder had stopped: {why}{status}");
                    continue;
                }
                Err(Lost::Worker(why) | Lost::Idle(why)) => why,
            };
            let status = worker.kill();
            self.lost();
            let error = format!("{why}{status}");
            log::warn!("A sandboxed image decoder stopped: {error}");
            return Err(DecodeError::Sandbox(error));
        }
    }

    /// An idle worker for `source` (or one not yet given a picture), a new
    /// one if there's room, or a new one in place of the idle worker left
    /// longest; waiting for one to come free if none is idle.
    fn take(&self, source: u64) -> Result<Worker, DecodeError> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            let ours = (state.idle.iter().rposition(|w| w.source == Some(source)))
                .or_else(|| state.idle.iter().rposition(|w| w.source.is_none()));
            if let Some(at) = ours {
                return Ok(state.idle.remove(at));
            }
            // Every idle worker is another source's, and there's no room
            // for another: the one left longest makes way for a fresh one.
            if state.live >= self.limits.workers && !state.idle.is_empty() {
                let mut retired = state.idle.remove(0);
                drop(state);
                retired.kill();
                return self.start().map_err(|error| {
                    log::error!("A sandboxed image decoder couldn't start: {error}");
                    self.lost();
                    DecodeError::Sandbox(error)
                });
            }
            if state.live < self.limits.workers {
                let wait = state.retry_at.map_or(Duration::ZERO, |at| {
                    at.saturating_duration_since(Instant::now())
                });
                if wait.is_zero() {
                    state.live += 1;
                    drop(state);
                    return self.start().map_err(|error| {
                        log::error!("A sandboxed image decoder couldn't start: {error}");
                        self.lost();
                        DecodeError::Sandbox(error)
                    });
                }
                if state.live == 0 && wait > Duration::from_secs(2) {
                    return Err(DecodeError::Sandbox(
                        "the decoders keep failing; trying again shortly".into(),
                    ));
                }
                state = self
                    .changed
                    .wait_timeout(state, wait)
                    .unwrap_or_else(|e| e.into_inner())
                    .0;
                continue;
            }
            state = self.changed.wait(state).unwrap_or_else(|e| e.into_inner());
        }
    }

    fn give_back(&self, worker: Worker, answered: bool) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if answered {
            state.failures = 0;
            state.retry_at = None;
        }
        state.idle.push(worker);
        drop(state);
        self.changed.notify_one();
    }

    /// A worker is gone (or never started).
    fn lost(&self) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.live -= 1;
        state.failures += 1;
        let delay = backoff(state.failures);
        state.retry_at = (!delay.is_zero()).then(|| Instant::now() + delay);
        drop(state);
        self.changed.notify_all();
    }

    /// Starts a worker and waits for its hello.
    fn start(&self) -> Result<Worker, String> {
        let (reply, answer) = mpsc::channel();
        self.spawner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .send((self.limits.memory, reply))
            .map_err(|_| "the thread that starts decoders has stopped".to_string())?;
        let (child, socket) = answer
            .recv()
            .map_err(|_| "the thread that starts decoders has stopped".to_string())?
            .map_err(|error| format!("couldn't run {}: {error}", WORKER_EXE))?;
        let mut worker = Worker {
            child,
            socket,
            source: None,
        };
        let mut buffer = [0u8; HEADER + MESSAGE_MAX];
        let hello = match worker.receive(&mut buffer, START_TIMEOUT) {
            Ok((
                Response::Hello {
                    landlock_abi,
                    landlock_errno,
                },
                _,
                None,
            )) => {
                landlock_once(landlock_abi, landlock_errno);
                return Ok(worker);
            }
            Ok((Response::Refused, len, _)) => format!(
                "it couldn't lock itself down: {}",
                String::from_utf8_lossy(&buffer[HEADER..len])
            ),
            Ok(_) => "it said something else than hello".to_string(),
            Err(Lost::Worker(why) | Lost::Idle(why) | Lost::Picture(DecodeError::Sandbox(why))) => {
                why
            }
            Err(Lost::Picture(error)) => error.to_string(),
        };
        let status = worker.kill();
        Err(format!("{hello}{status}"))
    }
}

/// Says once whether workers have Landlock (they always have seccomp).
fn landlock_once(abi: u32, errno: u32) {
    static SAID: AtomicBool = AtomicBool::new(false);
    if SAID.swap(true, Ordering::Relaxed) {
        return;
    }
    if abi > 0 {
        log::info!("Image decoders are sandboxed (seccomp, and Landlock ABI {abi})");
    } else {
        log::warn!(
            "Image decoders are sandboxed with seccomp, but without Landlock ({}): \
             the kernel lacks it or has it turned off",
            std::io::Error::from_raw_os_error(errno as i32)
        );
    }
}

/// The program workers run: this one, whatever it's called and even if
/// it's been replaced on disk since (an update), so the worker always
/// speaks this version's protocol.
const WORKER_EXE: &str = "/proc/self/exe";

/// Starts a long-lived thread that starts workers, and returns how to ask
/// it to. Workers are told to die with the thread that started them
/// (`PR_SET_PDEATHSIG`), so it must outlive them: the threads decodes are
/// asked from may come and go.
fn spawner() -> mpsc::Sender<Spawn> {
    let (requests, incoming) = mpsc::channel::<Spawn>();
    std::thread::Builder::new()
        .name("skaera-decode-spawner".into())
        .spawn(move || {
            for (memory, reply) in incoming {
                reply.send(spawn(memory)).ok();
            }
        })
        .expect("couldn't start a thread");
    requests
}

/// The environment variables a worker is given, if the app has them: where
/// fontdb looks for fontconfig's settings and the fonts they name (the
/// worker loads the system's fonts for SVG text before locking down).
pub(super) const WORKER_ENV: &[&str] = &[
    "HOME",
    "FONTCONFIG_FILE",
    "FONTCONFIG_PATH",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "XDG_DATA_DIRS",
];

fn spawn(memory: u64) -> std::io::Result<(Child, OwnedFd)> {
    let (ours, theirs) = rustix::net::socketpair(
        AddressFamily::UNIX,
        SocketType::SEQPACKET,
        SocketFlags::CLOEXEC,
        None,
    )?;
    let mut command = Command::new(WORKER_EXE);
    // None of the app's environment (its tokens, its session's addresses)
    // but what finding the system's fonts needs.
    command.env_clear();
    for name in WORKER_ENV {
        if let Some(value) = std::env::var_os(name) {
            command.env(name, value);
        }
    }
    let child = command
        .arg(WORKER_ARG)
        .arg(memory.to_string())
        .arg(std::process::id().to_string())
        // Its socket is its standard input, the one descriptor it keeps.
        .stdin(Stdio::from(theirs))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    Ok((child, ours))
}

impl Worker {
    fn exchange(
        &mut self,
        kind: Kind,
        input: &[u8],
        timeout: Duration,
    ) -> Result<(Response, Vec<u8>, Option<OwnedFd>), Lost> {
        let in_memfd = input.len() > INLINE_MAX;
        let header = Request {
            kind,
            input_len: input.len() as u64,
            in_memfd,
        }
        .encode();
        let sent = if in_memfd {
            let memfd = protocol::sealed_memfd(input.len(), |out| out.copy_from_slice(input))
                .map_err(|error| {
                    Lost::Picture(DecodeError::Sandbox(format!(
                        "no memory to pass the picture: {error}"
                    )))
                })?;
            protocol::send(self.socket.as_fd(), &[&header], Some(memfd.as_fd()))
        } else {
            protocol::send(self.socket.as_fd(), &[&header, input], None)
        };
        sent.map_err(|error| {
            use rustix::io::Errno;
            let why = format!("couldn't send it a picture: {error}");
            match error {
                Errno::PIPE | Errno::CONNRESET | Errno::NOTCONN => Lost::Idle(why),
                _ => Lost::Picture(DecodeError::Sandbox(why)),
            }
        })?;

        let mut buffer = vec![0u8; HEADER + MESSAGE_MAX];
        let (response, len, fd) = self.receive(&mut buffer, timeout)?;
        buffer.truncate(len);
        let message = buffer.split_off(HEADER.min(len));
        Ok((response, message, fd))
    }

    /// Waits up to `timeout` for a message.
    fn receive(
        &mut self,
        buffer: &mut [u8],
        timeout: Duration,
    ) -> Result<(Response, usize, Option<OwnedFd>), Lost> {
        let deadline = Instant::now() + timeout;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(Lost::Worker(format!(
                    "it took longer than {} s",
                    timeout.as_secs_f32()
                )));
            }
            let left = Timespec::try_from(left).unwrap_or(Timespec {
                tv_sec: i64::MAX,
                tv_nsec: 0,
            });
            let mut fds = [PollFd::new(&self.socket, PollFlags::IN)];
            match rustix::event::poll(&mut fds, Some(&left)) {
                Ok(0) | Err(rustix::io::Errno::INTR) => continue,
                Ok(_) => break,
                Err(error) => return Err(Lost::Worker(format!("poll: {error}"))),
            }
        }
        let received = protocol::receive(self.socket.as_fd(), buffer).map_err(|error| {
            let why = format!("its reply was unreadable: {error}");
            match error {
                // It went with the picture still unread, so it's not the
                // picture's doing.
                rustix::io::Errno::CONNRESET => Lost::Idle(why),
                _ => Lost::Worker(why),
            }
        })?;
        if received.len == 0 {
            return Err(Lost::Worker("it stopped".into()));
        }
        let response = Response::decode(&buffer[..received.len])
            .ok_or_else(|| Lost::Worker("its reply was unreadable".into()))?;
        Ok((response, received.len, received.fd))
    }

    /// Kills the worker and waits for it; returns how it ended, for the log.
    fn kill(&mut self) -> String {
        self.child.kill().ok();
        match self.child.wait() {
            Ok(status) => match (status.signal(), status.code()) {
                (Some(signal), _) => format!(" (signal {signal})"),
                (None, Some(code)) => format!(" (exit code {code})"),
                _ => String::new(),
            },
            Err(_) => String::new(),
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        // Closing the socket tells an idle worker to exit; it's reaped so it
        // doesn't linger as a zombie.
        let _ = rustix::net::shutdown(&self.socket, rustix::net::Shutdown::Both);
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            self.child.kill().ok();
            self.child.wait().ok();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workers_that_keep_failing_are_started_again_more_slowly() {
        assert_eq!(backoff(1), Duration::ZERO);
        assert_eq!(backoff(2), Duration::from_millis(100));
        assert_eq!(backoff(3), Duration::from_millis(200));
        assert_eq!(backoff(9), Duration::from_secs(10));
        assert_eq!(backoff(100), Duration::from_secs(10));
    }

    /// A worker that dies as it's sent a picture. Whether another gets the
    /// picture depends on whether this one had read it.
    #[test]
    fn a_picture_the_worker_never_read_goes_to_another() {
        let lost = |reads: bool| {
            let (socket, theirs) = rustix::net::socketpair(
                AddressFamily::UNIX,
                SocketType::SEQPACKET,
                SocketFlags::CLOEXEC,
                None,
            )
            .unwrap();
            let mut worker = Worker {
                child: Command::new("true").spawn().unwrap(),
                socket,
                source: None,
            };
            let dies = std::thread::spawn(move || {
                let mut fds = [PollFd::new(&theirs, PollFlags::IN)];
                rustix::event::poll(&mut fds, None).unwrap();
                if reads {
                    protocol::receive(theirs.as_fd(), &mut [0; HEADER + MESSAGE_MAX]).unwrap();
                }
            });
            let lost = worker.exchange(Kind::Probe, b"picture", START_TIMEOUT);
            dies.join().unwrap();
            lost.err().unwrap()
        };
        assert!(matches!(lost(false), Lost::Idle(_)));
        assert!(matches!(lost(true), Lost::Worker(_)));
    }
}
