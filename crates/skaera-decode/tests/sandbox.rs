//! The sandboxed decoders, through real workers: this test binary calls
//! `sandbox::dispatch()` first, as an app's `main` does, so it's its own
//! worker. It runs without the test harness (`harness = false`), which
//! would start threads and read the worker's arguments as test names.
//!
//! `cargo test -p skaera-decode --test sandbox`

use image::{
    Delay, Frame, ImageEncoder, Rgba, RgbaImage,
    codecs::{gif::GifEncoder, jpeg::JpegEncoder, png::PngEncoder},
};
use skaera_decode::{
    DecodeError, DecodeTarget, DecodedImage, decode_image, probe_image,
    sandbox::{
        self, Limits,
        testing::{TestOp, run_in_worker},
    },
};
use std::{
    panic::catch_unwind,
    time::{Duration, Instant},
};

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");
const TIMEOUT: Duration = Duration::from_secs(2);
const MEMORY: u64 = 512 << 20;

fn main() {
    sandbox::dispatch();
    if std::env::args().nth(1).as_deref() == Some("landlock-child") {
        std::process::exit(landlock_child());
    }
    // SAFETY: no other thread has started yet.
    unsafe { std::env::set_var("SKAERA_TEST_SECRET", "1") };
    sandbox::set_limits(Limits {
        workers: 2,
        memory: MEMORY,
        timeout: TIMEOUT,
        ..Limits::default()
    });

    let tests: &[(&str, fn())] = &[
        ("workers_are_used", workers_are_used),
        ("a_worker_cannot_open_a_file", a_worker_cannot_open_a_file),
        (
            "a_worker_cannot_run_a_program",
            a_worker_cannot_run_a_program,
        ),
        (
            "a_worker_cannot_make_a_socket",
            a_worker_cannot_make_a_socket,
        ),
        (
            "a_worker_cannot_start_a_thread",
            a_worker_cannot_start_a_thread,
        ),
        (
            "a_worker_cannot_map_runnable_memory",
            a_worker_cannot_map_runnable_memory,
        ),
        (
            "a_worker_cannot_signal_the_app",
            a_worker_cannot_signal_the_app,
        ),
        (
            "a_worker_is_not_given_the_apps_environment",
            a_worker_is_not_given_the_apps_environment,
        ),
        (
            "a_worker_can_read_its_descriptor_flags",
            a_worker_can_read_its_descriptor_flags,
        ),
        ("landlock_denies_every_file", landlock_denies_every_file),
        (
            "decoding_in_a_worker_matches_in_process",
            decoding_in_a_worker_matches_in_process,
        ),
        (
            "probing_in_a_worker_matches_in_process",
            probing_in_a_worker_matches_in_process,
        ),
        (
            "bad_pictures_fail_and_the_worker_carries_on",
            bad_pictures_fail_and_the_worker_carries_on,
        ),
        ("a_crashed_worker_is_replaced", a_crashed_worker_is_replaced),
        (
            "a_hung_worker_is_killed_and_replaced",
            a_hung_worker_is_killed_and_replaced,
        ),
        (
            "a_worker_with_an_invalid_reply_is_killed",
            a_worker_with_an_invalid_reply_is_killed,
        ),
        (
            "a_worker_out_of_memory_is_replaced",
            a_worker_out_of_memory_is_replaced,
        ),
        (
            "replies_get_through_with_descriptors_in_flight",
            replies_get_through_with_descriptors_in_flight,
        ),
        (
            "many_threads_share_the_workers",
            many_threads_share_the_workers,
        ),
        (
            "idle_workers_give_memory_back",
            idle_workers_give_memory_back,
        ),
        (
            "workers_killed_while_idle_are_replaced_unnoticed",
            workers_killed_while_idle_are_replaced_unnoticed,
        ),
        (
            "a_worker_decodes_for_one_source_only",
            a_worker_decodes_for_one_source_only,
        ),
    ];
    let filter = std::env::args().nth(1).filter(|arg| !arg.starts_with('-'));
    let mut failed = Vec::new();
    let mut passed_count = 0;
    for (name, test) in tests {
        if filter
            .as_ref()
            .is_some_and(|filter| !name.contains(filter.as_str()))
        {
            continue;
        }
        let started = Instant::now();
        let passed = catch_unwind(test).is_ok();
        println!(
            "test {name} ... {} ({} ms)",
            if passed { "ok" } else { "FAILED" },
            started.elapsed().as_millis()
        );
        if passed {
            passed_count += 1;
        } else {
            failed.push(*name);
        }
    }
    if !failed.is_empty() {
        println!("failed: {failed:?}");
        std::process::exit(1);
    }
    println!("test result: ok. {passed_count} passed");
}

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(format!("{FIXTURES}/{name}")).unwrap()
}

fn workers_are_used() {
    assert!(sandbox::is_enabled());
    assert_eq!(sandbox::concurrency(), Some(2));
}

fn denied(op: TestOp) -> u32 {
    run_in_worker(op).expect("the worker answers")
}

fn a_worker_cannot_open_a_file() {
    assert_eq!(denied(TestOp::OpenFile), libc::EPERM as u32);
}

fn a_worker_cannot_run_a_program() {
    assert_eq!(denied(TestOp::Exec), libc::EPERM as u32);
}

fn a_worker_cannot_make_a_socket() {
    assert_eq!(denied(TestOp::Socket), libc::EPERM as u32);
    assert_eq!(denied(TestOp::SocketPair), libc::EPERM as u32);
}

fn a_worker_cannot_start_a_thread() {
    assert_eq!(denied(TestOp::Thread), libc::EPERM as u32);
}

fn a_worker_cannot_map_runnable_memory() {
    assert_eq!(denied(TestOp::ExecutableMemory), libc::EPERM as u32);
}

fn a_worker_cannot_signal_the_app() {
    assert_eq!(denied(TestOp::Signal), libc::EPERM as u32);
}

/// A worker gets none of the app's environment but where fonts are: here
/// not `SKAERA_TEST_SECRET`, which `main` sets.
fn a_worker_is_not_given_the_apps_environment() {
    assert_eq!(std::env::var("SKAERA_TEST_SECRET").as_deref(), Ok("1"));
    assert_eq!(denied(TestOp::ForeignEnvironment), 0);
}

fn a_worker_can_read_its_descriptor_flags() {
    assert_eq!(denied(TestOp::DescriptorFlags), 0);
}

/// Landlock on its own (seccomp, in a worker, stops `open` before Landlock
/// is asked): in a child of this test, after which no file opens.
fn landlock_denies_every_file() {
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .arg("landlock-child")
        .status()
        .unwrap();
    match status.code() {
        Some(0) => {}
        Some(2) => println!("  (this kernel has no Landlock: skipped)"),
        other => panic!("the Landlock child ended with {other:?}"),
    }
}

fn landlock_child() -> i32 {
    let Some(_abi) = sandbox::testing::apply_landlock_only() else {
        return 2;
    };
    let opened = std::fs::File::open("/etc/passwd");
    let listed = std::fs::read_dir("/");
    match (opened, listed) {
        (Err(a), Err(b))
            if a.raw_os_error() == Some(libc::EACCES) && b.raw_os_error() == Some(libc::EACCES) =>
        {
            0
        }
        _ => 1,
    }
}

fn png(pixels: &RgbaImage, icc: Option<Vec<u8>>) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = PngEncoder::new(&mut out);
    if let Some(icc) = icc {
        encoder.set_icc_profile(icc).unwrap();
    }
    let (width, height) = pixels.dimensions();
    encoder
        .write_image(pixels, width, height, image::ExtendedColorType::Rgba8)
        .unwrap();
    out
}

fn jpeg(pixels: &RgbaImage) -> Vec<u8> {
    let rgb = image::DynamicImage::ImageRgba8(pixels.clone()).into_rgb8();
    let mut out = Vec::new();
    let (width, height) = rgb.dimensions();
    JpegEncoder::new_with_quality(&mut out, 90)
        .write_image(&rgb, width, height, image::ExtendedColorType::Rgb8)
        .unwrap();
    out
}

fn gif() -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut encoder = GifEncoder::new(&mut out);
        for shade in [40u8, 140, 240] {
            let frame = Frame::from_parts(
                RgbaImage::from_pixel(12, 8, Rgba([shade, 0, 0, 255])),
                0,
                0,
                Delay::from_numer_denom_ms(70, 1),
            );
            encoder.encode_frame(frame).unwrap();
        }
    }
    out
}

/// A busy picture, so it's big enough to go in a memfd.
fn photo(width: u32, height: u32) -> RgbaImage {
    RgbaImage::from_fn(width, height, |x, y| {
        let v = ((x * 7 + y * 13) % 256) as u8;
        Rgba([v, v.wrapping_mul(3), 255 - v, 255])
    })
}

const SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20">
<rect width="20" height="20" fill="#ff0000"/>
<text x="22" y="15" font-size="12" fill="#0000ff">Ab</text>
</svg>"##;

fn same(a: &DecodedImage, b: &DecodedImage) -> bool {
    a.info == b.info
        && a.color_space == b.color_space
        && a.frames.len() == b.frames.len()
        && a.frames.iter().zip(&b.frames).all(|(a, b)| {
            a.buffer() == b.buffer() && a.delay() == b.delay() && a.left() == b.left()
        })
        && match (&a.hdr, &b.hdr) {
            (None, None) => true,
            (Some(a), Some(b)) => {
                a.peak == b.peak
                    && a.frames.len() == b.frames.len()
                    && a.frames.iter().zip(&b.frames).all(|(a, b)| {
                        (a.width, a.height) == (b.width, b.height) && a.pixels == b.pixels
                    })
            }
            _ => false,
        }
}

fn pictures() -> Vec<(&'static str, Vec<u8>)> {
    let p3 = moxcms::ColorProfile::new_display_p3().encode().unwrap();
    vec![
        ("small png, inline", png(&photo(16, 16), None)),
        (
            "big png with a P3 profile, in a memfd",
            png(&photo(600, 400), Some(p3)),
        ),
        ("jpeg", jpeg(&photo(900, 600))),
        ("animated gif", gif()),
        ("animated webp", fixture("animated.webp")),
        ("lossless jpeg xl", fixture("still.jxl")),
        ("animated jpeg xl", fixture("animated.jxl")),
        ("hdr jpeg xl (pq)", fixture("hdr_pq.jxl")),
        ("hdr jpeg xl (hlg)", fixture("hdr_hlg.jxl")),
        ("svg with text", SVG.to_vec()),
    ]
}

fn decoding_in_a_worker_matches_in_process() {
    let targets = [
        DecodeTarget::ORIGINAL,
        DecodeTarget::Fit {
            width: 64,
            height: 64,
            cover: true,
        },
        DecodeTarget::Fit {
            width: 50,
            height: 30,
            cover: false,
        },
    ];
    for (name, bytes) in pictures() {
        for target in targets {
            let sandboxed = sandbox::decode_image(&bytes, target)
                .unwrap_or_else(|error| panic!("{name} at {target:?}: {error}"));
            let local = decode_image(&bytes, target).unwrap();
            assert!(same(&sandboxed, &local), "{name} at {target:?} differs");
        }
    }
}

fn probing_in_a_worker_matches_in_process() {
    for (name, bytes) in pictures() {
        assert_eq!(
            sandbox::probe_image(&bytes).unwrap(),
            probe_image(&bytes).unwrap(),
            "{name}"
        );
    }
}

fn bad_pictures_fail_and_the_worker_carries_on() {
    let error = sandbox::decode_image(b"not a picture", DecodeTarget::ORIGINAL).unwrap_err();
    // The decoder's own error, not the sandbox's.
    assert!(matches!(error, DecodeError::Invalid(_)), "{error:?}");
    let jxl = fixture("still.jxl");
    assert!(sandbox::decode_image(&jxl[..jxl.len() / 2], DecodeTarget::ORIGINAL).is_err());
    assert!(sandbox::probe_image(b"").is_err());
    let good = png(&photo(8, 8), None);
    assert!(sandbox::decode_image(&good, DecodeTarget::ORIGINAL).is_ok());
}

fn still_decodes() {
    let good = png(&photo(300, 300), None);
    let decoded = sandbox::decode_image(&good, DecodeTarget::Scale(0.5)).unwrap();
    assert_eq!(decoded.size(), (150, 150));
}

fn a_crashed_worker_is_replaced() {
    let started = Instant::now();
    let error = run_in_worker(TestOp::Crash).unwrap_err();
    assert!(matches!(error, DecodeError::Sandbox(_)), "{error:?}");
    // Noticed at once, not at the timeout.
    assert!(started.elapsed() < TIMEOUT / 2, "{:?}", started.elapsed());
    still_decodes();
}

fn a_hung_worker_is_killed_and_replaced() {
    let started = Instant::now();
    let error = run_in_worker(TestOp::Hang).unwrap_err();
    assert!(matches!(error, DecodeError::Sandbox(_)), "{error:?}");
    let took = started.elapsed();
    assert!(took >= TIMEOUT && took < TIMEOUT * 2, "{took:?}");
    still_decodes();
}

/// A worker that answers with the wrong kind of reply is killed, not given
/// the next picture.
fn a_worker_with_an_invalid_reply_is_killed() {
    still_decodes();
    let before = workers();
    let error = run_in_worker(TestOp::WrongReply).unwrap_err();
    assert!(matches!(error, DecodeError::Sandbox(_)), "{error:?}");
    let after = workers();
    assert!(after.len() < before.len(), "{before:?}, then {after:?}");
    still_decodes();
}

fn a_worker_out_of_memory_is_replaced() {
    let started = Instant::now();
    let error = run_in_worker(TestOp::ExhaustMemory).unwrap_err();
    assert!(matches!(error, DecodeError::Sandbox(_)), "{error:?}");
    assert!(started.elapsed() < TIMEOUT / 2, "{:?}", started.elapsed());
    still_decodes();
}

/// Linux holds a process sending descriptors over a Unix socket to its
/// `RLIMIT_NOFILE` in descriptors in flight, counted across all of its
/// user's processes. A desktop always has some in flight (the compositor's
/// buffers, PipeWire), and at a limit of 4 every worker's reply failed
/// with `ETOOMANYREFS`. Here this test puts a hundred in flight itself.
fn replies_get_through_with_descriptors_in_flight() {
    use rustix::{
        fd::AsFd,
        net::{
            AddressFamily, SendAncillaryBuffer, SendAncillaryMessage, SendFlags, SocketFlags,
            SocketType,
        },
    };
    let (ours, theirs) = rustix::net::socketpair(
        AddressFamily::UNIX,
        SocketType::SEQPACKET,
        SocketFlags::CLOEXEC,
        None,
    )
    .unwrap();
    let fds = vec![theirs.as_fd(); 100];
    let mut space = vec![std::mem::MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(100))];
    let mut control = SendAncillaryBuffer::new(&mut space);
    assert!(control.push(SendAncillaryMessage::ScmRights(&fds)));
    rustix::net::sendmsg(&ours, &[std::io::IoSlice::new(b"x")], &mut control, SendFlags::empty())
        .unwrap();
    // Unread: they stay in flight until the pair is closed.
    let big = png(&photo(300, 200), None);
    sandbox::decode_image(&big, DecodeTarget::ORIGINAL).unwrap();
    drop((ours, theirs));
}

fn many_threads_share_the_workers() {
    let bytes = png(&photo(400, 300), None);
    let local = decode_image(&bytes, DecodeTarget::Scale(0.25)).unwrap();
    std::thread::scope(|scope| {
        let threads: Vec<_> = (0..8)
            .map(|_| {
                scope.spawn(|| {
                    for _ in 0..4 {
                        let decoded =
                            sandbox::decode_image(&bytes, DecodeTarget::Scale(0.25)).unwrap();
                        assert!(same(&decoded, &local));
                    }
                })
            })
            .collect();
        for thread in threads {
            thread.join().unwrap();
        }
    });
}

/// The workers' process ids.
fn workers() -> Vec<String> {
    std::fs::read_dir("/proc/self/task")
        .unwrap()
        .flatten()
        .filter_map(|thread| std::fs::read_to_string(thread.path().join("children")).ok())
        .flat_map(|list| {
            list.split_whitespace()
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .collect()
}

/// The workers' resident memory, in kilobytes, all together.
fn workers_resident_kilobytes() -> u64 {
    let children = workers();
    children
        .iter()
        .filter_map(|pid| std::fs::read_to_string(format!("/proc/{pid}/status")).ok())
        .filter_map(|status| {
            let line = status.lines().find(|line| line.starts_with("VmRSS:"))?;
            line.split_whitespace().nth(1)?.parse::<u64>().ok()
        })
        .sum()
}

fn idle_workers_give_memory_back() {
    // A 2000 × 1500 picture takes about 25 MB to decode (unscaled, as
    // scaling is slow in a debug build and the timeout is short here). The
    // allocator maps the first one's biggest buffers on their own and gives
    // them back when they're freed; it keeps the second's for reuse.
    let big = png(&photo(2000, 1500), None);
    for _ in 0..2 {
        sandbox::decode_image(&big, DecodeTarget::ORIGINAL).unwrap();
    }
    let busy = workers_resident_kilobytes();
    std::thread::sleep(Duration::from_millis(1500));
    let idle = workers_resident_kilobytes();
    assert!(idle + 5_000 < busy, "{busy} kB, then {idle} kB idle");
}

fn workers_killed_while_idle_are_replaced_unnoticed() {
    still_decodes();
    let killed = workers();
    assert!(!killed.is_empty());
    for pid in &killed {
        // SAFETY: a plain kill(2) of our own child.
        unsafe { libc::kill(pid.parse().unwrap(), libc::SIGKILL) };
    }
    // The pictures asked for next don't fail: they go to new workers.
    still_decodes();
    still_decodes();
}

fn a_worker_decodes_for_one_source_only() {
    let picture = png(&photo(64, 48), None);
    let decode = |source: &str| {
        sandbox::decode_image_from(source, &picture, DecodeTarget::Scale(1.)).unwrap();
        let mut pids = workers();
        pids.sort();
        pids
    };
    // Two of one folder's pictures go to the same worker...
    let first = decode("/home/a/Pictures");
    assert_eq!(decode("/home/a/Pictures"), first);
    // ...another folder's to a fresh one (here, in place of an idle worker
    // given other pictures before)...
    let other = decode("/home/a/Downloads");
    assert_ne!(other, first, "another source reused a worker");
    // ...and the first folder's still to its own, which made way for
    // neither.
    assert_eq!(decode("/home/a/Pictures"), other);
    assert_eq!(
        sandbox::source_of(std::path::Path::new("/home/a/Pictures/cat.png")),
        "/home/a/Pictures"
    );
}
