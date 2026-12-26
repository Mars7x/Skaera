//! The decode worker: what the app's own executable runs when started with
//! [`super::WORKER_ARG`]. It locks itself down (`policy.rs`), says hello,
//! then decodes one request at a time from its socket, descriptor 0, until
//! the app closes it.

use super::{
    policy::{self, Landlock},
    protocol::{self, HEADER, INLINE_MAX, Kind, MESSAGE_MAX, Request, Response},
};
use crate::{DecodeError, decode_image, probe_image};
use rustix::fd::{AsFd, BorrowedFd};
use std::{
    ffi::OsString,
    panic::{AssertUnwindSafe, catch_unwind},
};

/// Exit codes, for the app's log.
const CONFINEMENT_FAILED: i32 = 70;
const NOT_A_WORKER: i32 = 71;
/// A reply couldn't be sent, nor an error saying why.
const SEND_FAILED: i32 = 72;

/// Runs a worker; returns its exit code.
pub(super) fn run(mut args: impl Iterator<Item = OsString>) -> i32 {
    let memory: Option<u64> = args.next().and_then(|arg| arg.to_str()?.parse().ok());
    let parent: Option<i32> = args.next().and_then(|arg| arg.to_str()?.parse().ok());
    let (Some(memory), Some(parent)) = (memory, parent) else {
        return NOT_A_WORKER;
    };
    crate::set_memory_limit(memory);
    // SAFETY: fd 0 is only borrowed while this function runs, and nothing
    // else in the process closes it.
    let socket = unsafe { BorrowedFd::borrow_raw(0) };
    // Started by hand, from a terminal, rather than by the app.
    if !is_socket(socket) {
        return NOT_A_WORKER;
    }
    // Killed with the app's thread that started it (a long-lived one),
    // rather than left decoding for nobody. If the app had already gone
    // before this was set, the worker's parent has changed: stop.
    // SAFETY: prctl and getppid with integer arguments only.
    unsafe {
        libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL, 0, 0, 0);
        if libc::getppid() != parent {
            return NOT_A_WORKER;
        }
    }
    // A panic is reported over the socket; the default hook would print it
    // to a descriptor that's about to be closed.
    std::panic::set_hook(Box::new(|_| {}));
    // Rust's handler for SIGSEGV and SIGBUS (which tells a stack overflow
    // from other faults) needs system calls the sandbox forbids (sigaction
    // among them), and without them it returns to the faulting instruction
    // forever, so a crash would look like a hang until the app's timeout.
    // With the default action, a crash ends the worker at once. Needed for
    // as long as the allowlist leaves out sigaction.
    // SAFETY: restoring the default action has no preconditions.
    unsafe {
        libc::signal(libc::SIGSEGV, libc::SIG_DFL);
        libc::signal(libc::SIGBUS, libc::SIG_DFL);
    }
    // Workaround: SVG text needs the system's fonts, and a worker can't open
    // them once locked down, so every worker maps them all now (pages shared
    // with the app's, but counted in its address space). It can go if fonts
    // are handed to workers as memfds when an SVG needs them, or SVG text is
    // laid out in the app.
    #[cfg(feature = "svg-text")]
    crate::svg::preload_fonts();

    let landlock = match policy::confine(memory) {
        Ok(landlock) => landlock,
        Err(error) => {
            let mut message = error.into_bytes();
            message.truncate(MESSAGE_MAX);
            protocol::send(socket, &[&Response::Refused.encode(), &message], None).ok();
            return CONFINEMENT_FAILED;
        }
    };
    let hello = match landlock {
        Landlock::Applied(abi) => Response::Hello {
            landlock_abi: abi,
            landlock_errno: 0,
        },
        Landlock::Unavailable(errno) => Response::Hello {
            landlock_abi: 0,
            landlock_errno: errno as u32,
        },
    };
    if protocol::send(socket, &[&hello.encode()], None).is_err() {
        return 0;
    }

    let mut buffer = vec![0u8; HEADER + INLINE_MAX];
    loop {
        let received = match protocol::receive(socket, &mut buffer) {
            Ok(received) if received.len > 0 => received,
            // The app closed the socket (it's quitting, or done with this
            // worker), or sent something unreadable.
            _ => return 0,
        };
        let Some(request) = Request::decode(&buffer[..received.len]) else {
            return 0;
        };
        // The picture: after the header, or in the memfd that came with it.
        let mapping;
        let input: &[u8] = match (request.in_memfd, &received.fd) {
            (true, Some(fd)) => {
                let Ok(len) = usize::try_from(request.input_len) else {
                    return 0;
                };
                mapping = match protocol::Mapping::new(fd.as_fd(), len, false) {
                    Ok(mapping) => mapping,
                    Err(_) => return 0,
                };
                mapping.bytes()
            }
            (false, None) => {
                let end = usize::try_from(request.input_len)
                    .ok()
                    .and_then(|len| len.checked_add(HEADER));
                if end != Some(received.len) {
                    return 0;
                }
                &buffer[HEADER..received.len]
            }
            _ => return 0,
        };
        let sent = match request.kind {
            Kind::Decode(target) => respond_decoded(socket, decode(|| decode_image(input, target))),
            Kind::Probe => match decode(|| probe_image(input)) {
                Ok(info) => protocol::send(socket, &[&Response::Probed(info).encode()], None),
                Err(error) => respond_failed(socket, &error),
            },
            #[cfg(any(test, feature = "test-ops"))]
            Kind::Test(op) => respond_test(socket, op, memory),
        };
        match sent {
            Ok(()) => {}
            // The app has gone, or is done with this worker.
            Err(rustix::io::Errno::PIPE | rustix::io::Errno::CONNRESET) => return 0,
            // Anything else (`ETOOMANYREFS`, with too many descriptors in
            // flight) is told to the app, so the request fails saying why
            // rather than the worker vanishing; it carries on.
            Err(error) => {
                let error = DecodeError::Sandbox(format!("couldn't send the reply: {error}"));
                if respond_failed(socket, &error).is_err() {
                    return SEND_FAILED;
                }
            }
        }
        // Once no picture has come for a second, hand the decoders' freed
        // buffers (a full-size photo, and its 16-bit copy for scaling) back
        // to the system, rather than keeping each worker at its biggest
        // picture's size. Not after every picture: the allocator reusing
        // them makes a run of pictures about 40% faster.
        #[cfg(target_env = "gnu")]
        if !request_within(socket, 1000) {
            // SAFETY: malloc_trim has no preconditions.
            unsafe {
                libc::malloc_trim(0);
            }
        }
    }
}

/// Whether a request arrives on `socket` within `milliseconds`.
#[cfg(target_env = "gnu")]
fn request_within(socket: BorrowedFd<'_>, milliseconds: i64) -> bool {
    let mut fd = libc::pollfd {
        fd: std::os::fd::AsRawFd::as_raw_fd(&socket),
        events: libc::POLLIN,
        revents: 0,
    };
    let timeout = libc::timespec {
        tv_sec: milliseconds / 1000,
        tv_nsec: (milliseconds % 1000) * 1_000_000,
    };
    // SAFETY: one valid pollfd and timespec, for the call's duration.
    unsafe { libc::ppoll(&mut fd, 1, &timeout, std::ptr::null()) != 0 }
}

fn is_socket(fd: BorrowedFd<'_>) -> bool {
    rustix::fs::fstat(fd).is_ok_and(|stat| {
        rustix::fs::FileType::from_raw_mode(stat.st_mode) == rustix::fs::FileType::Socket
    })
}

/// Runs a decoder, turning a panic into an error.
fn decode<T>(run: impl FnOnce() -> Result<T, DecodeError>) -> Result<T, DecodeError> {
    catch_unwind(AssertUnwindSafe(run)).unwrap_or_else(|panic| {
        let message = panic
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| panic.downcast_ref::<String>().cloned())
            .unwrap_or_default();
        Err(DecodeError::Invalid(format!(
            "the decoder failed: {message}"
        )))
    })
}

fn respond_decoded(
    socket: BorrowedFd<'_>,
    decoded: Result<crate::DecodedImage, DecodeError>,
) -> rustix::io::Result<()> {
    let decoded = match decoded {
        Ok(decoded) => decoded,
        Err(error) => return respond_failed(socket, &error),
    };
    let len = protocol::decoded_len(&decoded);
    let memfd = match protocol::sealed_memfd(len, |out| protocol::write_frames(&decoded, out)) {
        Ok(memfd) => memfd,
        Err(error) => {
            let error = DecodeError::Invalid(format!("no memory for the pixels: {error}"));
            return respond_failed(socket, &error);
        }
    };
    let response = Response::Decoded {
        info: decoded.info,
        frames: decoded.frames.len() as u32,
        memfd_len: len as u64,
        color_space: decoded.color_space,
        peak: decoded.hdr.as_ref().map_or(1.0, |hdr| hdr.peak),
    };
    drop(decoded);
    let sent = protocol::send(socket, &[&response.encode()], Some(memfd.as_fd()));
    // The app has its own descriptor now (or the send failed): this one
    // goes, so the worker never holds more than its limit.
    drop(memfd);
    sent
}

fn respond_failed(socket: BorrowedFd<'_>, error: &DecodeError) -> rustix::io::Result<()> {
    let mut message = error.to_string().into_bytes();
    message.truncate(MESSAGE_MAX);
    protocol::send(socket, &[&Response::Failed.encode(), &message], None)
}

/// Answers a test request (only built for tests).
#[cfg(any(test, feature = "test-ops"))]
fn respond_test(socket: BorrowedFd<'_>, op: protocol::TestOp, memory: u64) -> rustix::io::Result<()> {
    if op == protocol::TestOp::WrongReply {
        let info = crate::ImageInfo {
            width: 1,
            height: 1,
            vector: false,
        };
        return protocol::send(socket, &[&Response::Probed(info).encode()], None);
    }
    let errno = test(op, memory);
    protocol::send(socket, &[&Response::Tested { errno }.encode()], None)
}

/// Runs a test request; returns the errno the attempt failed with, or 0 if
/// it was allowed.
#[cfg(any(test, feature = "test-ops"))]
fn test(op: protocol::TestOp, memory: u64) -> u32 {
    use protocol::TestOp;
    let errno = || std::io::Error::last_os_error().raw_os_error().unwrap_or(0) as u32;
    // SAFETY: each call below is made with valid arguments; the ones that
    // succeed (which the policy should prevent) only report that they did.
    unsafe {
        match op {
            TestOp::OpenFile => {
                let fd = libc::open(c"/etc/passwd".as_ptr(), libc::O_RDONLY | libc::O_CLOEXEC);
                if fd >= 0 {
                    libc::close(fd);
                    0
                } else {
                    errno()
                }
            }
            TestOp::Exec => {
                let program = c"/bin/true";
                let argv = [program.as_ptr(), std::ptr::null()];
                let envp = [std::ptr::null()];
                libc::execve(program.as_ptr(), argv.as_ptr(), envp.as_ptr());
                errno()
            }
            TestOp::Socket => {
                let fd = libc::socket(libc::AF_INET, libc::SOCK_STREAM | libc::SOCK_CLOEXEC, 0);
                if fd >= 0 {
                    libc::close(fd);
                    0
                } else {
                    errno()
                }
            }
            TestOp::SocketPair => {
                let mut fds = [0; 2];
                if libc::socketpair(libc::AF_UNIX, libc::SOCK_STREAM, 0, fds.as_mut_ptr()) == 0 {
                    libc::close(fds[0]);
                    libc::close(fds[1]);
                    0
                } else {
                    errno()
                }
            }
            TestOp::Thread => match std::thread::Builder::new().spawn(|| {}) {
                Ok(thread) => {
                    thread.join().ok();
                    0
                }
                Err(error) => error.raw_os_error().unwrap_or(-1) as u32,
            },
            TestOp::ExecutableMemory => {
                let ptr = libc::mmap(
                    std::ptr::null_mut(),
                    4096,
                    libc::PROT_READ | libc::PROT_EXEC,
                    libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
                    -1,
                    0,
                );
                if ptr == libc::MAP_FAILED {
                    errno()
                } else {
                    libc::munmap(ptr, 4096);
                    0
                }
            }
            TestOp::Signal => {
                if libc::kill(libc::getppid(), 0) == 0 {
                    0
                } else {
                    errno()
                }
            }
            TestOp::DescriptorFlags => {
                if libc::fcntl(0, libc::F_GETFD) >= 0 {
                    0
                } else {
                    errno()
                }
            }
            TestOp::ForeignEnvironment => std::env::vars_os()
                .filter(|(name, _)| {
                    !super::pool::WORKER_ENV
                        .iter()
                        .any(|allowed| name == std::ffi::OsStr::new(allowed))
                })
                .count() as u32,
            TestOp::Crash => {
                std::ptr::write_volatile(std::ptr::null_mut::<u8>(), 1);
                0
            }
            TestOp::Hang => loop {
                std::hint::spin_loop();
            },
            TestOp::ExhaustMemory => {
                let too_much = vec![1u8; memory as usize + (1 << 30)];
                std::hint::black_box(&too_much);
                0
            }
            // Answered in `run`.
            TestOp::WrongReply => 0,
        }
    }
}
