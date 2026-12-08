//! What the app and its decode workers say to each other, over a
//! `SOCK_SEQPACKET` socket pair (so each message arrives whole), and the
//! sealed memfds pixels travel in.
//!
//! Every message starts with a 32-byte header. A request carries its
//! picture inline after the header when it's small, or in a sealed memfd
//! passed with `SCM_RIGHTS`. A decoded picture comes back in a sealed memfd:
//! a table of frames (16 bytes each: width, height, and the delay's
//! numerator and denominator in milliseconds), then each frame's BGRA
//! pixels. Errors come back as text after the header.
//!
//! The worker isn't trusted: the app checks every number it sends, and
//! that the memfd is sealed against writes and resizing before mapping it,
//! so its pixels can't change while they're read.

use crate::{DecodeError, DecodeTarget, DecodedImage, ImageColorSpace, ImageInfo};
use image::{Delay, Frame, RgbaImage};
use rustix::{
    fd::{AsFd, BorrowedFd, OwnedFd},
    fs::{MemfdFlags, SealFlags},
    io::Errno,
    mm::{MapFlags, ProtFlags},
    net::{
        RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, ReturnFlags, SendAncillaryBuffer,
        SendAncillaryMessage, SendFlags,
    },
};
use smallvec::SmallVec;
use std::{
    io::{IoSlice, IoSliceMut},
    mem::MaybeUninit,
};

pub(super) const HEADER: usize = 32;
/// Pictures up to this size travel inside the request; bigger ones in a
/// memfd. Well under the socket's buffer, which a whole message must fit.
pub(super) const INLINE_MAX: usize = 48 * 1024;
/// The longest error text a worker sends.
pub(super) const MESSAGE_MAX: usize = 1024;
/// The most frames an animation may have.
const MAX_FRAMES: usize = 1 << 16;
const FRAME_ENTRY: usize = 16;
/// The seals a memfd must carry: nothing can change its contents or size.
pub(super) fn required_seals() -> SealFlags {
    SealFlags::WRITE | SealFlags::SHRINK | SealFlags::GROW
}

const REQUEST_MAGIC: [u8; 4] = *b"SKQ1";
const RESPONSE_MAGIC: [u8; 4] = *b"SKR1";

/// What a request asks for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Kind {
    Decode(DecodeTarget),
    Probe,
    /// For the policy tests: try something the sandbox should deny, or
    /// misbehave, and report.
    Test(TestOp),
}

/// What a test request makes a worker do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum TestOp {
    /// Open a file (`/etc/passwd`), returning the error.
    OpenFile = 0x70,
    /// Run a program (`/bin/true`) with `execve`.
    Exec = 0x71,
    /// Make an internet socket.
    Socket = 0x72,
    /// Start a thread.
    Thread = 0x73,
    /// Map memory that can be run as code.
    ExecutableMemory = 0x74,
    /// Crash (a null pointer written to).
    Crash = 0x75,
    /// Spin forever.
    Hang = 0x76,
    /// Allocate more than the worker's memory limit.
    ExhaustMemory = 0x77,
    /// Make a Unix socket pair (its own private channel).
    SocketPair = 0x78,
    /// Send a signal to its parent.
    Signal = 0x79,
}

impl TestOp {
    fn from_u8(value: u8) -> Option<Self> {
        use TestOp::*;
        [
            OpenFile,
            Exec,
            Socket,
            Thread,
            ExecutableMemory,
            Crash,
            Hang,
            ExhaustMemory,
            SocketPair,
            Signal,
        ]
        .into_iter()
        .find(|op| *op as u8 == value)
    }
}

/// A request's header.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Request {
    pub kind: Kind,
    /// The picture's length in bytes.
    pub input_len: u64,
    /// Whether the picture is in a memfd rather than after the header.
    pub in_memfd: bool,
}

impl Request {
    pub fn encode(&self) -> [u8; HEADER] {
        let mut out = [0u8; HEADER];
        out[..4].copy_from_slice(&REQUEST_MAGIC);
        let (kind, target_kind, cover, a, b) = match self.kind {
            Kind::Decode(DecodeTarget::Scale(scale)) => (1, 0, 0, scale.to_bits(), 0),
            Kind::Decode(DecodeTarget::Fit {
                width,
                height,
                cover,
            }) => (1, 1, cover as u8, width, height),
            Kind::Probe => (2, 0, 0, 0, 0),
            Kind::Test(op) => (op as u8, 0, 0, 0, 0),
        };
        out[4] = kind;
        out[5] = target_kind;
        out[6] = cover;
        out[7] = self.in_memfd as u8;
        out[8..12].copy_from_slice(&a.to_le_bytes());
        out[12..16].copy_from_slice(&b.to_le_bytes());
        out[16..24].copy_from_slice(&self.input_len.to_le_bytes());
        out
    }

    pub fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < HEADER || bytes[..4] != REQUEST_MAGIC {
            return None;
        }
        let a = u32_at(bytes, 8);
        let b = u32_at(bytes, 12);
        let kind = match bytes[4] {
            1 => Kind::Decode(match bytes[5] {
                0 => DecodeTarget::Scale(f32::from_bits(a)),
                1 => DecodeTarget::Fit {
                    width: a,
                    height: b,
                    cover: bytes[6] != 0,
                },
                _ => return None,
            }),
            2 => Kind::Probe,
            op => Kind::Test(TestOp::from_u8(op)?),
        };
        Some(Self {
            kind,
            input_len: u64_at(bytes, 16),
            in_memfd: bytes[7] != 0,
        })
    }
}

/// A response's header.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Response {
    /// The worker is ready, confined as it says: the Landlock ABI it used
    /// (0 for none), and why not (an errno) if none.
    Hello {
        landlock_abi: u32,
        landlock_errno: u32,
    },
    /// The worker couldn't confine itself: it decodes nothing. Text follows.
    Refused,
    /// A decoded picture, in the memfd that comes with it.
    Decoded {
        info: ImageInfo,
        frames: u32,
        memfd_len: u64,
    },
    /// A probed size.
    Probed(ImageInfo),
    /// The picture couldn't be decoded. Text follows.
    Failed,
    /// A test request's result: the errno its attempt failed with, or 0
    /// if it was allowed.
    Tested { errno: u32 },
}

impl Response {
    pub fn encode(&self) -> [u8; HEADER] {
        let mut out = [0u8; HEADER];
        out[..4].copy_from_slice(&RESPONSE_MAGIC);
        let (status, info, a, b) = match *self {
            Response::Hello {
                landlock_abi,
                landlock_errno,
            } => (1, None, landlock_abi, landlock_errno as u64),
            Response::Refused => (2, None, 0, 0),
            Response::Decoded {
                info,
                frames,
                memfd_len,
            } => (3, Some(info), frames, memfd_len),
            Response::Probed(info) => (4, Some(info), 0, 0),
            Response::Failed => (5, None, 0, 0),
            Response::Tested { errno } => (6, None, errno, 0),
        };
        out[4] = status;
        if let Some(info) = info {
            out[5] = info.vector as u8;
            out[8..12].copy_from_slice(&info.width.to_le_bytes());
            out[12..16].copy_from_slice(&info.height.to_le_bytes());
        }
        // The colour space (only sRGB today) goes at 6 when there are more.
        out[16..20].copy_from_slice(&a.to_le_bytes());
        out[24..32].copy_from_slice(&b.to_le_bytes());
        out
    }

    pub fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < HEADER || bytes[..4] != RESPONSE_MAGIC {
            return None;
        }
        let info = ImageInfo {
            width: u32_at(bytes, 8),
            height: u32_at(bytes, 12),
            vector: bytes[5] != 0,
        };
        let a = u32_at(bytes, 16);
        let b = u64_at(bytes, 24);
        Some(match bytes[4] {
            1 => Response::Hello {
                landlock_abi: a,
                landlock_errno: b as u32,
            },
            2 => Response::Refused,
            3 => Response::Decoded {
                info,
                frames: a,
                memfd_len: b,
            },
            4 => Response::Probed(info),
            5 => Response::Failed,
            6 => Response::Tested { errno: a },
            _ => return None,
        })
    }
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().expect("four bytes"))
}

fn u64_at(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(bytes[at..at + 8].try_into().expect("eight bytes"))
}

/// Sends `parts` as one message, with `fd` if given.
pub(super) fn send(
    socket: BorrowedFd<'_>,
    parts: &[&[u8]],
    fd: Option<BorrowedFd<'_>>,
) -> rustix::io::Result<()> {
    let iov: SmallVec<[IoSlice<'_>; 2]> = parts.iter().map(|part| IoSlice::new(part)).collect();
    let total: usize = parts.iter().map(|part| part.len()).sum();
    let fds;
    let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
    let mut control = SendAncillaryBuffer::new(&mut space);
    if let Some(fd) = fd {
        fds = [fd];
        control.push(SendAncillaryMessage::ScmRights(&fds));
    }
    let sent = rustix::net::sendmsg(socket, &iov, &mut control, SendFlags::NOSIGNAL)?;
    // A seqpacket message goes whole or not at all.
    if sent != total {
        return Err(Errno::MSGSIZE);
    }
    Ok(())
}

/// A received message: its bytes and the fd that came with it, if one did.
pub(super) struct Received {
    pub len: usize,
    pub fd: Option<OwnedFd>,
}

/// Receives one message into `buffer`. A length of 0 means the other end
/// closed the socket. A message too long for `buffer`, or with more than
/// one fd, is an error (extra fds are closed).
pub(super) fn receive(socket: BorrowedFd<'_>, buffer: &mut [u8]) -> rustix::io::Result<Received> {
    let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(2))];
    let mut control = RecvAncillaryBuffer::new(&mut space);
    let mut iov = [IoSliceMut::new(buffer)];
    let received = loop {
        match rustix::net::recvmsg(socket, &mut iov, &mut control, RecvFlags::CMSG_CLOEXEC) {
            Err(Errno::INTR) => continue,
            other => break other?,
        }
    };
    let mut fds: SmallVec<[OwnedFd; 1]> = SmallVec::new();
    for message in control.drain() {
        if let RecvAncillaryMessage::ScmRights(received) = message {
            fds.extend(received);
        }
    }
    if received
        .flags
        .intersects(ReturnFlags::TRUNC | ReturnFlags::CTRUNC)
        || fds.len() > 1
    {
        return Err(Errno::MSGSIZE);
    }
    Ok(Received {
        len: received.bytes,
        fd: fds.pop(),
    })
}

/// A new memfd holding `bytes`, sealed.
pub(super) fn sealed_memfd(
    len: usize,
    fill: impl FnOnce(&mut [u8]),
) -> rustix::io::Result<OwnedFd> {
    let fd = rustix::fs::memfd_create(
        c"skaero-decode",
        MemfdFlags::CLOEXEC | MemfdFlags::ALLOW_SEALING,
    )?;
    rustix::fs::ftruncate(&fd, len as u64)?;
    {
        let mut map = Mapping::new(fd.as_fd(), len, true)?;
        fill(map.bytes_mut());
    }
    // Write-sealing needs every writable mapping gone, which it is now.
    rustix::fs::fcntl_add_seals(&fd, required_seals() | SealFlags::SEAL)?;
    Ok(fd)
}

/// A memory mapping of (the start of) a memfd, unmapped when dropped.
pub(super) struct Mapping {
    ptr: *mut u8,
    len: usize,
}

impl Mapping {
    /// Maps `len` bytes of `fd`: shared and writable, or private and
    /// read-only.
    pub fn new(fd: BorrowedFd<'_>, len: usize, writable: bool) -> rustix::io::Result<Self> {
        if len == 0 {
            return Ok(Self {
                ptr: std::ptr::NonNull::dangling().as_ptr(),
                len: 0,
            });
        }
        let (prot, flags) = if writable {
            (ProtFlags::READ | ProtFlags::WRITE, MapFlags::SHARED)
        } else {
            (ProtFlags::READ, MapFlags::SHARED)
        };
        // SAFETY: a fresh mapping at an address the kernel picks; the bytes
        // are only reached through `bytes` and `bytes_mut`, while it lives.
        let ptr = unsafe { rustix::mm::mmap(std::ptr::null_mut(), len, prot, flags, fd, 0)? };
        Ok(Self {
            ptr: ptr.cast(),
            len,
        })
    }

    pub fn bytes(&self) -> &[u8] {
        // SAFETY: `len` bytes mapped at `ptr` for as long as `self` lives.
        // A read-only mapping is of a memfd sealed against writes and
        // shrinking (checked before mapping), so the bytes can't change or
        // vanish underneath.
        unsafe { std::slice::from_raw_parts(self.ptr, self.len) }
    }

    fn bytes_mut(&mut self) -> &mut [u8] {
        // SAFETY: as `bytes`; only writable mappings of the caller's own,
        // not yet shared memfd are written through.
        unsafe { std::slice::from_raw_parts_mut(self.ptr, self.len) }
    }
}

impl Drop for Mapping {
    fn drop(&mut self) {
        if self.len > 0 {
            // SAFETY: unmapping exactly what `new` mapped, once.
            unsafe {
                rustix::mm::munmap(self.ptr.cast(), self.len).ok();
            }
        }
    }
}

// SAFETY: a mapping is plain memory, owned by this value.
unsafe impl Send for Mapping {}

/// The number of bytes a decoded picture's memfd takes.
pub(super) fn decoded_len(decoded: &DecodedImage) -> usize {
    decoded.frames.len() * FRAME_ENTRY
        + decoded
            .frames
            .iter()
            .map(|frame| frame.buffer().as_raw().len())
            .sum::<usize>()
}

/// Writes a decoded picture's frames into `out` (of [`decoded_len`] bytes).
pub(super) fn write_frames(decoded: &DecodedImage, out: &mut [u8]) {
    let (table, mut pixels) = out.split_at_mut(decoded.frames.len() * FRAME_ENTRY);
    for (frame, entry) in decoded
        .frames
        .iter()
        .zip(table.chunks_exact_mut(FRAME_ENTRY))
    {
        let (width, height) = frame.buffer().dimensions();
        let (numer, denom) = frame.delay().numer_denom_ms();
        for (at, value) in [width, height, numer, denom].into_iter().enumerate() {
            entry[at * 4..at * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        let raw = frame.buffer().as_raw();
        let (this, rest) = pixels.split_at_mut(raw.len());
        this.copy_from_slice(raw);
        pixels = rest;
    }
}

/// Reads a decoded picture back from a worker's memfd, checking it all:
/// sealed, the size its frames say, every frame the same size, and no
/// bigger than `max_len`.
pub(super) fn read_frames(
    fd: OwnedFd,
    info: ImageInfo,
    frame_count: u32,
    memfd_len: u64,
    max_len: u64,
) -> Result<DecodedImage, DecodeError> {
    let bad = |why: &str| DecodeError::Sandbox(format!("the worker's reply was invalid: {why}"));
    let frame_count = frame_count as usize;
    if frame_count == 0 || frame_count > MAX_FRAMES {
        return Err(bad("frame count"));
    }
    let seals = rustix::fs::fcntl_get_seals(&fd).map_err(|_| bad("not a memfd"))?;
    if !seals.contains(required_seals()) {
        return Err(bad("pixels not sealed"));
    }
    let stat = rustix::fs::fstat(&fd).map_err(|_| bad("no size"))?;
    if stat.st_size as u64 != memfd_len || memfd_len > max_len {
        return Err(bad("size"));
    }
    let len = usize::try_from(memfd_len).map_err(|_| bad("size"))?;
    let table_len = frame_count * FRAME_ENTRY;
    if len < table_len {
        return Err(bad("size"));
    }
    let map = Mapping::new(fd.as_fd(), len, false).map_err(|_| bad("unmappable"))?;
    let bytes = map.bytes();
    let (table, pixels) = bytes.split_at(table_len);

    let mut first = None;
    let mut sizes = Vec::with_capacity(frame_count);
    let mut total = 0usize;
    for entry in table.chunks_exact(FRAME_ENTRY) {
        let width = u32_at(entry, 0);
        let height = u32_at(entry, 4);
        let delay = Delay::from_numer_denom_ms(u32_at(entry, 8), u32_at(entry, 12).max(1));
        if width == 0 || height == 0 || *first.get_or_insert((width, height)) != (width, height) {
            return Err(bad("frame size"));
        }
        let frame_len = (width as usize)
            .checked_mul(height as usize)
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or_else(|| bad("frame size"))?;
        total = total.checked_add(frame_len).ok_or_else(|| bad("size"))?;
        sizes.push((width, height, frame_len, delay));
    }
    if total != pixels.len() {
        return Err(bad("size"));
    }

    // Workaround: the renderer keeps each frame in its own `Vec` (an
    // `image::Frame`, which `RenderImage` exposes to apps), so the pixels
    // are copied out of the mapping once, here: about a millisecond for a
    // 4K photo, far less for a cover. It can go when `RenderImage` can hold
    // a mapping and upload straight from it.
    let mut frames = SmallVec::with_capacity(frame_count);
    let mut rest = pixels;
    for (width, height, frame_len, delay) in sizes {
        let (this, after) = rest.split_at(frame_len);
        rest = after;
        let buffer = RgbaImage::from_raw(width, height, this.to_vec()).expect("sized above");
        frames.push(Frame::from_parts(buffer, 0, 0, delay));
    }
    Ok(DecodedImage {
        frames,
        info,
        color_space: ImageColorSpace::Srgb,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn requests_round_trip() {
        for kind in [
            Kind::Decode(DecodeTarget::Scale(0.5)),
            Kind::Decode(DecodeTarget::Fit {
                width: 320,
                height: 480,
                cover: true,
            }),
            Kind::Probe,
            Kind::Test(TestOp::Thread),
        ] {
            let request = Request {
                kind,
                input_len: 123_456,
                in_memfd: true,
            };
            assert_eq!(Request::decode(&request.encode()), Some(request));
        }
        assert_eq!(Request::decode(b"nonsense, and not even 32 bytes"), None);
    }

    #[test]
    fn responses_round_trip() {
        let info = ImageInfo {
            width: 4000,
            height: 3000,
            vector: false,
        };
        for response in [
            Response::Hello {
                landlock_abi: 6,
                landlock_errno: 0,
            },
            Response::Refused,
            Response::Decoded {
                info,
                frames: 3,
                memfd_len: 1 << 33,
            },
            Response::Probed(info),
            Response::Failed,
            Response::Tested { errno: 1 },
        ] {
            assert_eq!(Response::decode(&response.encode()), Some(response));
        }
    }

    fn animation() -> DecodedImage {
        let frame = |shade: u8, ms: u64| {
            Frame::from_parts(
                RgbaImage::from_pixel(3, 2, image::Rgba([shade, 2, 3, 4])),
                0,
                0,
                Delay::from_saturating_duration(Duration::from_millis(ms)),
            )
        };
        DecodedImage {
            frames: SmallVec::from_vec(vec![frame(10, 100), frame(20, 250)]),
            info: ImageInfo {
                width: 30,
                height: 20,
                vector: false,
            },
            color_space: ImageColorSpace::Srgb,
        }
    }

    #[test]
    fn frames_round_trip_through_a_sealed_memfd() {
        let decoded = animation();
        let len = decoded_len(&decoded);
        let fd = sealed_memfd(len, |out| write_frames(&decoded, out)).unwrap();
        let seals = rustix::fs::fcntl_get_seals(&fd).unwrap();
        assert!(seals.contains(required_seals() | SealFlags::SEAL));
        // Sealed: it can't be grown, shrunk or written.
        assert!(rustix::fs::ftruncate(&fd, 1).is_err());
        assert!(Mapping::new(fd.as_fd(), len, true).is_err());

        let back = read_frames(fd, decoded.info, 2, len as u64, u64::MAX).unwrap();
        assert_eq!(back.info, decoded.info);
        assert_eq!(back.frames.len(), 2);
        for (a, b) in back.frames.iter().zip(&decoded.frames) {
            assert_eq!(a.buffer(), b.buffer());
            assert_eq!(a.delay(), b.delay());
        }
    }

    #[test]
    fn unsealed_or_inconsistent_replies_are_refused() {
        let decoded = animation();
        let len = decoded_len(&decoded);
        let info = decoded.info;
        // Not sealed: the worker could change the pixels as they're read.
        let unsealed = rustix::fs::memfd_create(c"test", MemfdFlags::CLOEXEC).unwrap();
        rustix::fs::ftruncate(&unsealed, len as u64).unwrap();
        assert!(read_frames(unsealed, info, 2, len as u64, u64::MAX).is_err());
        // Sealed, but saying more frames than it holds, a different size,
        // or more than the limit.
        let sealed = || sealed_memfd(len, |out| write_frames(&decoded, out)).unwrap();
        assert!(read_frames(sealed(), info, 3, len as u64, u64::MAX).is_err());
        assert!(read_frames(sealed(), info, 2, len as u64 + 1, u64::MAX).is_err());
        assert!(read_frames(sealed(), info, 2, len as u64, 10).is_err());
        assert!(read_frames(sealed(), info, 0, len as u64, u64::MAX).is_err());
    }
}
