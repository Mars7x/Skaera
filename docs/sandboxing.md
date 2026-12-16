# Sandboxing

Skaera decodes every picture that doesn't come from inside the app in a
locked-down worker process. This page covers why, how, what a worker may
do, what the toolkit needs from Flatpak, and how to test it. The code is
`crates/skaera-decode/src/sandbox/`; the decoders themselves are described
in `docs/images.md`.

## Threat model

**What's attacked.** Image decoders parse whatever bytes they're handed,
and are where most memory-safety bugs in image handling have been found.
Skaera's are pure Rust (`png`, `zune-jpeg`, `image-webp`, `gif`, jxl-rs,
resvg and usvg, moxcms for ICC profiles, `fast_image_resize`), which rules
out most of those bugs, but not all: several use `unsafe` SIMD, and any can
be made to allocate without bound, loop for a long time, or panic. An SVG
can also name local files (`<image href="/home/...">`), which usvg reads
by default.

**Who attacks.** Anyone who can put a picture in front of an app: cover
art from a store's servers (Skiff), a file in a folder being browsed
(Aera), an image on the clipboard, an SVG from the web.

**What's at stake.** The user's files, the session (Wayland, D-Bus, the
keyring), credentials the app holds (Skiff's store sign-ins), and the
ability to run programs (Skiff starts games).

**What a taken-over worker can do.** Read the pictures the app sends it
(including later ones: workers are shared, see the gaps), send back any
pixels it likes for them, use up to its memory limit and one CPU core until
the app's timeout, and make the system calls in the table below. It can't
open, list or create any file; make a network or Unix socket; start a
program or a thread; map memory it can run; signal or trace another
process; or reach a descriptor of the app's (they're all closed). It can
still run code already mapped into it (return-oriented programming), but
with nothing worth calling.

**What the app trusts from a worker.** Nothing. Replies are fixed 32-byte
headers whose numbers are all checked; pixels come back in a memfd the app
checks is sealed against writes and resizing before mapping it, so they
can't change while being read (or vanish, which would crash the app with
`SIGBUS`), and whose size must match the frames it claims and stay under
the memory limit. The app never parses anything else a worker sends; the
pixels go to the GPU as they are.

**Out of scope.** Kernel bugs reachable through the allowed system calls
(a small surface: no file, socket, `ioctl` or `bpf` calls), CPU side
channels, and an app that's already compromised.

## How it works

1. **`skaera::sandbox::dispatch()`** is the first call in each app's `main`
   (Skiff, Aera, the `image_grid` example, the sandbox test). In a worker it
   runs the worker and exits; in the app it returns at once and lets
   workers start.
2. **Workers are the app itself**, started again from `/proc/self/exe` with
   `--skaera-decode-worker-v1 <memory limit> <app's pid>`. That's always the
   running executable, even after an update replaced it on disk, so a
   worker speaks the same protocol as its app. Its standard input is its end
   of a `SOCK_SEQPACKET` socket pair; standard output and error are
   `/dev/null`. Their environment is cleared but for where fonts are
   found (`HOME`, `FONTCONFIG_FILE`, `FONTCONFIG_PATH`, `XDG_CONFIG_HOME`,
   `XDG_DATA_HOME`, `XDG_DATA_DIRS`), so a worker sees none of the app's
   tokens or session addresses. They're started by one long-lived thread, so
   `PR_SET_PDEATHSIG` kills them with the app (the signal follows the thread
   that started a process, and the threads decodes are asked from come and
   go).
3. **A pool** of at most `min(cores - 1, 4)` workers, started on demand and
   kept: about 18 ms to start one in a release build, then each request costs
   a round trip of microseconds. Each does one picture at a time; the image
   loader runs as many decodes at once as there are workers.
4. **Locking down**, in the worker, before it reads anything:
   - a panic hook that prints nothing, and the default actions for `SIGSEGV`
     and `SIGBUS` (Rust's own handler needs `sigaction`, which is forbidden,
     so a crash would otherwise spin until the timeout);
   - the system's fonts loaded and mapped (SVG text needs them, and they
     can't be opened later);
   - a check that it's the only thread: every step below applies to the
     calling thread alone;
   - every descriptor but 0 closed (`close_range`);
   - `PR_SET_NO_NEW_PRIVS`;
   - Landlock with every right it knows handled and none granted (below);
   - rlimits: `RLIMIT_AS` at what's mapped now (the program, its libraries
     and fonts) plus the memory limit, `RLIMIT_FSIZE` at the memory limit
     (memfds count), `RLIMIT_NOFILE` 4096 (or the hard limit, if lower;
     not 4, see Testing), `RLIMIT_CORE` and `RLIMIT_MEMLOCK` 0;
   - the seccomp allowlist (below), installed for all threads.

   If any step but Landlock fails, the worker sends the reason and exits;
   it never decodes unconfined.
5. **The protocol** (`protocol.rs`): a request is a header (decode at a
   target, probe, or a test hook) with the picture after it when it's up to
   48 KiB, else in a sealed memfd passed with `SCM_RIGHTS`. A decoded
   picture comes back as a header and a sealed memfd holding a frame table
   (width, height and delay of each frame) and the BGRA pixels. Errors come
   back as text (at most 1 KiB). The app maps the memfd read-only and copies
   each frame into the `Vec` its `RenderImage` keeps (see the gaps). An HDR
   picture's reply also says its colour space and peak, and its frames
   follow the BGRA ones again in 16-bit float; the app checks the peak and
   turns any NaN, infinity or negative sample into 0 as it copies them
   (`docs/hdr.md`).
6. **Failure.** A worker that crashes or runs out of memory closes its
   socket: the app sees it at once, reaps it, and fails that request with
   `DecodeError::Sandbox`. One that takes longer than the timeout (10 s) is
   killed. The next request starts a new worker; after more than one loss in
   a row, new workers wait 0.1 s, doubling up to 10 s, until a request is
   answered. While none can start, requests fail at once rather than wait.
   A picture the decoder rejects is an ordinary `DecodeError::Invalid` and
   the worker carries on. The loader treats any of these as a failed
   picture, which it tries again when it next comes into view.
7. **Idle workers give memory back**: a worker that's had no request for a
   second calls `malloc_trim`. Not after every picture: the allocator
   reusing a photo's buffers makes a run of pictures about 40% faster.

### What decodes where

| Source | Where |
| --- | --- |
| `img(path)`, `ImageSource::Image` (in-memory bytes, the clipboard) | worker |
| `image_cache(...)`'s loading (`ImageAssetLoader`) for paths | worker |
| `Image::to_image_data` (clipboard images) | worker |
| `skaera::decode_image`, `skaera::probe_image` (apps' own calls) | worker |
| Embedded assets (`Resource::Embedded`, compiled into the app) | in-process |
| `skaera::decode_trusted_image` | in-process |
| SVG icons (`svg()`), which come from the app's asset source | in-process |

SVG and ICC handling go with the picture: both are parsed in the worker.

### When there are no workers

- **`dispatch()` wasn't called** (a tool, or an app that hasn't added it):
  in a release build, pictures from outside the app fail
  (`DecodeError::Sandbox`) rather than decode unconfined, and an error
  says why once; embedded assets still decode. In a debug build they
  decode in-process, with a warning. `skaera::Application::new` warns at
  the start too (`sandbox::warn_unless_dispatched`).
- **`SKAERA_NO_SANDBOX=1`**: pictures decode in-process (logged at info),
  in any build. For debugging a decoder, and for comparing speed.
- **Tests**: test binaries don't call `dispatch()`; they're debug builds,
  so they decode in-process, as do Skiff's and Aera's UI tests (a
  `cargo test --release` of them needs `SKAERA_NO_SANDBOX=1`). The
  sandbox's own test (`tests/sandbox.rs`) runs its own `main` that does.

In-process, a decoder's biggest buffers (a JPEG XL's or an HDR PNG's
full-size frame, an SVG's canvas) are held to the workers' memory limit
(`Limits::memory`) before they're allocated, from the sizes the file
claims; in a worker `RLIMIT_AS` stops anything else that goes over.
- **The kernel refuses seccomp** (none built in): workers refuse to start
  and pictures from outside the app fail, rather than decode unconfined.
  `SKAERA_NO_SANDBOX=1` is the way out.

Limits are set with `skaera::sandbox::set_limits(Limits { .. })` before the
first picture:

| Limit | Default |
| --- | --- |
| `workers` | `min(cores - 1, 4)`, at least 1 |
| `memory` | 2 GiB per worker (a 100-megapixel photo takes about 1.2 GiB to decode and scale) |
| `timeout` | 10 s per picture |
| `max_input` | 256 MiB of encoded picture |

There's no `RLIMIT_CPU`: a worker lives for many pictures, so its total
would only grow. The app's timeout stands in for it.

## System calls

Everything not listed fails with `EPERM`. `EPERM` rather than killing the
worker, so a decoder that probes for something optional (the CPU count,
say) carries on without it; a taken-over worker learns nothing from the
error that it couldn't from the policy itself, which is public.

| Calls | Allowed |
| --- | --- |
| `read`, `write`, `close` | any descriptor (it only has its socket and memfds) |
| `recvmsg`, `sendmsg` | descriptor 0, its socket, only |
| `memfd_create`, `ftruncate` | (making the memfd pixels go back in) |
| `fcntl` | `F_ADD_SEALS`, `F_GET_SEALS` and `F_GETFD` only |
| `mmap`, `mprotect` | never with `PROT_EXEC` |
| `brk`, `munmap`, `mremap`, `madvise` | |
| `ppoll` | (waiting a second for the next request before trimming memory) |
| `futex`, `clock_gettime`, `clock_nanosleep`, `sched_yield`, `getrandom` | |
| `rt_sigreturn`, `sigaltstack`, `restart_syscall`, `exit`, `exit_group` | |

Not there, among others: `open`/`openat`, `execve`, `socket`,
`socketpair`, `connect`, `clone`/`clone3` (no threads), `kill`/`tgkill`,
`ptrace`, `ioctl`, `prctl`, `rt_sigaction`, `mount`, `bpf`, `io_uring_*`,
`userfaultfd`, `pkey_mprotect`. The filter is built with seccompiler 0.5
for the machine's architecture (x86_64 and aarch64 are what the apps ship
for).

## Landlock

Landlock is a second wall behind seccomp (which already forbids opening
anything), so it's best effort: a kernel without it still gets a fully
confined worker, and the app logs once that it's missing. With it, the
worker's ruleset handles every right its ABI knows and grants none:

| ABI | Denied |
| --- | --- |
| 1 | executing, reading, writing and listing any file or folder; making or removing files, folders, sockets, FIFOs, devices and links |
| 2 | linking or renaming across folders |
| 3 | truncating |
| 4 | binding and connecting TCP |
| 5 | device `ioctl`s |
| 6 | connecting to abstract Unix sockets outside the sandbox, and signalling processes outside it |

Only the fields of the kernel's ABI are passed, as older kernels refuse
fields they don't know. On this machine (Linux 7.3) the ABI is 11, so all
of the above apply. `RUST_LOG=skaera_decode=info` shows which is in force:
`Image decoders are sandboxed (seccomp, and Landlock ABI 11)`.

## Flatpak

Skiff ships only as a Flatpak, so the workers must run inside bubblewrap.
Nothing in them needs a host path or a permission:

- re-executing `/proc/self/exe` is allowed in the sandbox (it's
  `/app/bin/skiff` there) and needs no `--allow` flag;
- `memfd_create`, `socketpair(AF_UNIX)`, `close_range` and `prctl` are
  allowed by Flatpak's own seccomp filter, and seccomp filters stack: the
  worker's is added under Flatpak's (bubblewrap already sets
  `no_new_privs`);
- Landlock works unprivileged under `no_new_privs`, inside the sandbox's
  namespaces, and isn't blocked by Flatpak;
- `/proc/self/task` and `/proc/self/statm` are there (`/proc` is mounted);
- fonts are read from the runtime's `/usr/share/fonts` and the host's
  `/run/host/fonts`, before locking down, as the app reads them.

**Still to check against the Flatpak build** (not done yet): build and
install it, run it with `RUST_LOG=skaera_decode=info`, and see the line
above; `ps -ef | grep skaera-decode-worker` inside
`flatpak enter io.github.Mars7x.Skiff` shows the workers, and
`/proc/<pid>/status` shows `Seccomp: 2`, `NoNewPrivs: 1`.

### What the toolkit needs from `finish-args`

Skaera itself needs only:

| Permission | Why |
| --- | --- |
| `--socket=wayland` | the only display it draws on |
| `--device=dri` | Vulkan (Blade); Skiff's `--device=all` covers it |

Everything else it uses goes through portals or needs nothing:

| What | How |
| --- | --- |
| Open and save dialogs | the FileChooser portal (`ashpd`) |
| Opening links and files in other apps | the OpenURI portal |
| Dark style, accent colour, cursor blink, contrast | the Settings portal |
| Dragging files out | the FileTransfer portal (document portal) |
| Screen readers | the accessibility bus, which Flatpak proxies by default |
| The clipboard, cursors, IME | Wayland (cursor shapes by name, with `wp_cursor_shape_v1`) |
| Fonts, keyboard layouts | the runtime (and `/run/host/fonts`) |

Skiff's long list (network, X11 for Valve's client, `--device=all` for
controllers, `--allow=devel` for pressure-vessel, the removable-media
folders) is its own: none of it is the toolkit's.

**What could move to portals.** `open_with_system` runs `xdg-open` with a
path (inside a Flatpak that's `flatpak-xdg-open`, which goes to the
portal anyway); it could call the OpenURI portal's `OpenFile` with a
descriptor directly, as `open_uri` does. `reveal_path` falls back to
`open::that_detached` when the portal fails; inside a Flatpak that fallback
can't work and could be dropped there. Pictures shown from paths are read
by the app, so an app sees only what its own permissions (or files the
user picked through the FileChooser portal, which come back as document
portal paths `img()` reads as any other) let it: the toolkit asks for no
file access of its own.

## Testing

- `cargo test -p skaera-decode` runs:
  - `tests/sandbox.rs`, through real workers (this test binary is its own
    worker, built with the `test-ops` feature, which the crate turns on for
    its own tests through a dev-dependency on itself; an app's workers have
    no test requests at all): a worker can't open a file, run a program (`execve`), make an
    internet socket or a socket pair, start a thread, map runnable memory or
    signal the app (each must fail with `EPERM`); Landlock alone, in a
    child, denies opening a file and listing `/` (`EACCES`; skipped on
    kernels without it); decoding and probing in a worker give exactly the
    bytes, sizes and delays decoding in-process does, for PNG (inline and
    in a memfd, with a P3 profile), JPEG, GIF, animated WebP, JPEG XL still
    and animated, HDR JPEG XLs (PQ and HLG, with their 16-bit frames), and
    SVG with text, at three targets; bad pictures fail
    and the worker carries on; a crashed worker and one out of memory are
    noticed at once and replaced; a hung one is killed at the timeout and
    replaced; workers killed while idle are replaced without a picture
    failing; eight threads share two workers; idle workers give memory
    back; a reply gets through with a hundred descriptors in flight (see
    below).
  - **Descriptors in flight.** Linux refuses a process sending descriptors
    over a Unix socket (`ETOOMANYREFS`) once its user has more in flight,
    across all their processes, than the sender's `RLIMIT_NOFILE`. A
    desktop always has some (about 280 on the machine above, from the
    compositor, PipeWire and the like), so with `RLIMIT_NOFILE` at 4, or
    even 256, every worker's reply failed and every picture with it. The
    limit is 4096, and `replies_get_through_with_descriptors_in_flight`
    puts a hundred in flight itself, so a limit under that fails on any
    machine. A worker whose reply can't be sent says why instead
    (`DecodeError::Invalid`, "couldn't send the reply") and carries on.
    To see a machine's count: the lowest `RLIMIT_NOFILE` under which one
    `sendmsg` with `SCM_RIGHTS` succeeds, less one.
  - unit tests: requests and replies round-trip; frames (and an HDR
    picture's 16-bit frames) round-trip through a sealed memfd, which then can't be resized or mapped writable; unsealed
    or inconsistent replies are refused; the filter compiles for the
    machine; Landlock's rights per ABI; the restart delays.
- The workers' state by hand: run an app or
  `cargo run --release -p skaera-examples --example image_grid`, then
  `grep -E 'Seccomp|NoNewPrivs' /proc/$(pgrep -f skaera-decode-worker | head -1)/status`.
- `SKAERA_NO_SANDBOX=1` runs the same app in-process, to compare.

### Benchmark

`image_grid` (400 pictures, `docs/images.md`), Ryzen desktop with 16
threads, radv, December 2026, release build, median of three runs:

| | First screen | Scrolled to the end | App's resident memory | Workers' |
| --- | --- | --- | --- | --- |
| In-process (before; 8 decoder threads) | 487 ms | 875 ms | 576 MB, then 886 MB | |
| Sandboxed, 4 workers (the default) | 578 ms | 1047 ms | 111 MB, then 132 MB | 265 MB |
| Sandboxed, 8 workers (`--workers 8`) | 507 ms | 913 ms | 121 MB, then 152 MB | 520 MB |

With as many workers as there were threads, the sandbox costs about 4% here
(the extra copies of the encoded and decoded pictures, and the round trips).
The default pool is half that size, which costs about 19% on this many-core
machine and leaves cores for the app. The app's own memory falls by 450 to
750 MB: the decoders' full-size buffers now live in the workers, where the
allocator keeps them for reuse until they've been idle for a second. The
workers' figure counts pages they share (the program and fonts) in each.

## Gaps and workarounds

- **Workers are shared.** A taken-over worker sees the pictures decoded
  after it, from any source, and can return wrong pixels for them. Separate
  pools per source (the network apart from the user's files, say) would
  close that, at the cost of more processes.
- **One copy on the way back.** `RenderImage` keeps `image::Frame`s, each a
  `Vec`, and apps build them too, so pixels are copied out of the worker's
  memfd once (`protocol.rs`). Goes when `RenderImage` can hold a mapping.
- **Every worker maps the system's fonts** before locking down, for SVG
  text (`worker.rs`): about 350 MB of address space here, mostly untouched,
  counted on top of the memory limit. Goes if fonts are passed to workers
  as memfds when an SVG needs them, or SVG text is laid out in the app.
- **`dispatch()` must run before any thread.** A library constructor that
  starts one would make every worker refuse to start (the reason is logged).
- **Memfds aren't in `RLIMIT_AS`.** Each is held to the memory limit by
  `RLIMIT_FSIZE`, but a taken-over worker could make as many as
  `RLIMIT_NOFILE` allows and fill them all, wasting memory (though reaching
  nothing). Goes if pixels come back in a memfd the app makes and passes
  to the worker, so it sends none and its limit can be small again.
- **Not verified in the Flatpak yet** (above).
- **Outside the toolkit, still in-process:** Skiff's game page art
  (`crates/skiff/src/view/key_art.rs`) opens cover files with the `image`
  crate directly, and `skiffd`'s `exe_icon.rs` decodes icons from Windows
  executables in the daemon. Both should go through `skaera::decode_image`
  (the daemon would need `dispatch()` too).
- **Aera keeps its own sandbox** (one process per file, seccomp, stdin to
  stdout) for its previews. It uses `skaera-decode`'s decoders inside it for
  PNG, JPEG, WebP, GIF and JPEG XL; HEIC, AVIF, video, camera raws,
  executables' icons and its own SVG previews stay its own.

## One source to a worker

Each worker decodes for one source only: the source of the first picture
it's given, and never another's. The image loader names a file's folder as
its source (`sandbox::source_of`), and apps can name their own
(`decode_image_from`, `probe_image_from`). A picture that took its worker
over then reaches only other pictures from the same place: a bad file in
Downloads never sees the photos decoded from Pictures. A picture from a
source no idle worker is for gets a fresh worker, started if there's room
or in place of the idle worker left longest. Browsing one folder costs
nothing; moving between folders starts a worker (about 18 ms) when all are
taken. Pictures given no source (`decode_image`) share workers, as before.
