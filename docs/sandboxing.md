# Sandboxing

A picture from the web or a downloaded file can be built to attack the program
that opens it. Skaera decodes such pictures in separate, locked-down helper
processes called workers, so a bad one can't reach the app or your files.

That's on Linux. iOS doesn't let an app start processes, so there pictures are decoded in
the app, which iOS keeps apart from other apps and their files.

- [What an app needs to do](#what-an-app-needs-to-do)
- [Flatpak](#flatpak)
- [What it protects against](#what-it-protects-against)
- [What runs in a worker](#what-runs-in-a-worker)
- [How it works](#how-it-works)
- [Locking a worker down](#locking-a-worker-down)
- [Testing](#testing)
- [Known limits](#known-limits)

The code is in `crates/skaera-decode/src/sandbox/`.

## What an app needs to do

Call `skaera::sandbox::dispatch()` first in `main`, before starting a thread or
reading an argument:

```rust
fn main() {
    skaera::sandbox::dispatch();
    // The rest of the app.
}
```

Workers are the app's own program, started again. In a worker this call does
the decoding and never returns. In the app it returns at once.

| If | Then |
| --- | --- |
| `dispatch()` isn't called, in a release build | Pictures from outside the app fail, and the log says why |
| `dispatch()` isn't called, in a debug build or a test | Pictures are decoded in the app, with a warning |
| `SKAERA_NO_SANDBOX=1` is set | Pictures are decoded in the app, in any build. Only for debugging |
| A worker can't lock itself down | It decodes nothing, and pictures from outside the app fail |

A release build never decodes an outside picture without protection unless
`SKAERA_NO_SANDBOX=1` is set. Tests run with `cargo test --release` need that
variable, as they don't call `dispatch()`.

### Setting limits

Call `skaera::sandbox::set_limits(Limits { .. })` before the first picture.

| Limit | Default |
| --- | --- |
| `workers` | One fewer than the CPU's cores, from 1 to 4 |
| `memory` | 2 GiB for each worker. A 100-megapixel photo takes about 1.2 GiB |
| `timeout` | 10 seconds for each picture |
| `max_input` | 256 MiB for each picture file |

The memory limit also covers the largest buffers of pictures decoded in the app
itself.

## Flatpak

Skaera needs two permissions in `finish-args`:

| Permission | For |
| --- | --- |
| `--socket=wayland` | Showing windows |
| `--device=dri` | Drawing with the GPU |

The workers need no permission of their own. Everything else goes through
portals, which are the desktop's own dialogs and services, or needs nothing:

| What | How |
| --- | --- |
| Open and save dialogs | FileChooser portal |
| Opening links, files and folders in other apps | OpenURI portal |
| Dark style, accent colour, contrast and caret blink | Settings portal |
| Dragging files to other apps | FileTransfer portal |
| Screen readers | The accessibility bus, which Flatpak allows |
| Clipboard, cursors and input methods | Wayland |
| Fonts and keyboard layouts | The runtime, and the system's fonts at `/run/host/fonts` |

Skaera asks for no file access. An app can show only the files its own
permissions allow, or ones the user picked in a file dialog. Skaera never
starts a browser, a file manager or `xdg-open` itself.

## What it protects against

Picture decoders read whatever bytes they're given, which makes them a common
way into a program. Skaera's are written in Rust, which rules out most of the
bugs behind such attacks, but not all.

If a picture does take over a worker, this is what it can and can't do.

It can:

- read the pictures sent to that worker, and send back wrong pixels for them
- use memory and one CPU core until the app stops it
- run code that is already in the worker, with nothing useful to call

It can't:

- open, list, create or change any file
- connect to the network or to another program
- start a program or a thread
- run new code from memory it has written
- signal or inspect another process
- see the app's open files, or its environment variables, such as tokens and
  session addresses

The app doesn't trust a worker's answer. It checks every number, and checks
that the pixels can no longer be changed and are the size they should be. A
worker that sends a wrong answer is stopped.

Not covered: bugs in the kernel itself, attacks that watch the CPU's timing,
and an app that has already been taken over.

### One source to a worker

A worker only decodes pictures from one place, such as one folder. A bad file
in Downloads never sees the photos in Pictures. A picture from a new place gets
a fresh worker, replacing the one idle longest if there's no room.

The image loader uses a file's folder as its source. An app can name its own
with `decode_image_from` and `probe_image_from`. Pictures with no source, which
includes bytes in memory shown with `img()`, share workers with each other.

## What runs in a worker

| Picture | Decoded in |
| --- | --- |
| A file path, or bytes in memory, shown with `img()` | A worker |
| A path loaded through `image_cache` | A worker |
| A picture on the clipboard (`Image::to_image_data`) | A worker |
| `skaera::decode_image`, `probe_image` and their `_from` forms | A worker |
| An asset compiled into the app | The app |
| `skaera::decode_trusted_image`, `probe_trusted_image` | The app |
| Icons (`svg()`), from the app's assets | The app |

SVG and colour-profile parsing happen in the same place as the picture. An SVG
can't show other files, wherever it's decoded.

## How it works

1. The app starts a worker when a picture needs one, from `/proc/self/exe`. That
   is always the running program, even after an update replaces it on disk.
2. The worker keeps one connection to the app, a private socket. It gets no
   environment variables except the six that say where fonts are: `HOME`,
   `FONTCONFIG_FILE`, `FONTCONFIG_PATH`, `XDG_CONFIG_HOME`, `XDG_DATA_HOME` and
   `XDG_DATA_DIRS`.
3. It loads the system's fonts, which SVG text needs, locks itself down, and
   only then reads a picture.
4. The app sends one picture at a time. Pixels come back in shared memory,
   sealed so it can't change, which the app checks and copies.
5. Workers are kept for the next picture. An idle one gives unused memory back
   after a second. They stop when the app does.

If a worker crashes, runs out of memory or takes too long, that picture fails
with `DecodeError::Sandbox` and the next one gets a new worker. After several
losses in a row, new workers wait longer each time, up to 10 seconds. A picture
that is only broken fails with an ordinary error, and the worker carries on.

## Locking a worker down

The steps are in `policy.rs`, and happen in this order:

1. Check that there is only one thread, as the steps below cover one thread.
2. Close everything but the socket.
3. Give up any way to gain privileges (`no_new_privs`).
4. Give up all file access with Landlock, a Linux feature for this.
5. Set limits on memory and file size. Core dumps are off.
6. Allow only a short list of system calls, with seccomp.

If any step but Landlock fails, the worker says why and stops. Landlock is a
second wall: seccomp already forbids opening files, so a worker without it is
still confined. The app logs once when the kernel lacks it.

There is no limit on total CPU time, as a worker lives for many pictures. The
app's timeout does that job.

### System calls allowed

Everything not listed fails with `EPERM`. A decoder that tries something
optional then carries on without it.

| Calls | Allowed |
| --- | --- |
| `read`, `write`, `close` | On anything it holds, which is only its socket and shared memory |
| `recvmsg`, `sendmsg` | On its socket only |
| `memfd_create`, `ftruncate` | To make the shared memory for pixels |
| `fcntl` | Only `F_ADD_SEALS`, `F_GET_SEALS` and `F_GETFD` |
| `mmap`, `mprotect` | Never for memory that can run as code |
| `brk`, `munmap`, `mremap`, `madvise` | Yes |
| `ppoll`, `futex`, `clock_gettime`, `clock_nanosleep`, `sched_yield`, `getrandom` | Yes |
| `rt_sigreturn`, `sigaltstack`, `restart_syscall`, `exit`, `exit_group` | Yes |

### What Landlock denies

Each version of Landlock in the kernel can deny more. Skaera denies all it can,
up to version 6:

| Version | Denies |
| --- | --- |
| 1 | Reading, writing, running, listing, making and removing files and folders |
| 2 | Moving or linking files between folders |
| 3 | Cutting files short |
| 4 | TCP connections |
| 5 | Device controls |
| 6 | Reaching abstract Unix sockets and signalling processes outside the sandbox |

## Testing

`cargo test -p skaera-decode` runs `tests/sandbox.rs` through real workers. It
checks that:

- a worker can't open a file, run a program, make a socket, start a thread, run
  memory as code or signal the app, and gets none of the app's environment
- Landlock alone denies files, on kernels that have it
- pictures come out the same as when decoded in the app
- a worker that crashes, hangs, runs out of memory or sends a wrong answer is
  replaced
- each worker keeps to one source

To check a running app's worker:

```sh
grep -E 'Seccomp|NoNewPrivs' /proc/$(pgrep -f skaera-decode-worker | head -1)/status
```

It should show `NoNewPrivs: 1` and `Seccomp: 2`. With
`RUST_LOG=skaera_decode=info`, the app also logs which protections are in force.

## Known limits

- The workers haven't been checked inside an installed Flatpak. To check, run
  the app with the log setting above, then run the `grep` command inside
  `flatpak enter`.
- Pictures with no source share workers, so one that takes a worker over can
  see and change the ones after it. Name a source to keep them apart.
- `dispatch()` must run before any thread starts. A library that starts one as
  it loads would stop every worker from starting. The log gives the reason.
- Each worker maps the system's fonts, which adds to its address space. This can
  go when fonts are handed to a worker only when an SVG needs them.
- A worker may hold up to 4,096 open descriptors, though it needs three. Linux
  counts those being sent by all of the user's programs against this limit, so
  a low one makes replies fail (`ETOOMANYREFS`). Don't lower it.
- Shared memory isn't counted in a worker's memory limit. Each piece is held to
  the limit, but a taken-over worker could make many and waste memory. This can
  go when the app makes the shared memory itself.
- Pixels are copied once on their way back. This can go when `RenderImage` can
  hold shared memory.
