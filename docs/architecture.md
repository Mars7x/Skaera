# Architecture

How to build, test and change Skaera, and how its parts fit together.

- [Building and testing](#building-and-testing)
- [Contributing](#contributing)
- [How the code is organised](#how-the-code-is-organised)
- [The platform and the renderer](#the-platform-and-the-renderer)
- [A frame](#a-frame)
- [Views and caching](#views-and-caching)
- [Contexts](#contexts)
- [Keys and focus](#keys-and-focus)
- [Accessibility](#accessibility)
- [Dependencies](#dependencies)
- [Known limits and workarounds](#known-limits-and-workarounds)

## Building and testing

Skaera is worked on from Linux. You need Rust, `pkg-config` and the XKB keyboard data. The
tests also need a system font. On Ubuntu:

```sh
sudo apt-get install pkg-config xkb-data fonts-dejavu-core
```

`rust-toolchain.toml` pins Rust 1.100 for work here. The crates themselves build
with 1.98 or later, the version the apps' Flatpaks use.

```sh
cargo test --workspace
```

No test needs a GPU or a running desktop. On a machine short of memory, test one
crate at a time with fewer jobs: `cargo test -p skaera-core -j2`.

Clippy must give no warnings. This is the check CI runs:

```sh
cargo clippy --workspace --exclude blade-graphics --exclude blade-util \
  --exclude blade-macros --all-targets --locked --no-deps -- -D warnings
```

The examples are one window each, listed in `examples/lib.rs`:

```sh
cargo run -p skaera-examples --example hello
```

CI (`.github/workflows/ci.yml`) runs clippy and the tests on every push and
pull request. It doesn't check formatting.

### Testing interactions

For a gesture that depends on timing, replay the same input at known times.
Pass explicit instants to the interaction logic where it accepts them. For
widgets that read the motion clock, pin it with `motion::freeze_clock(Some(start))`,
step it with `motion::advance(duration)` and unpin it with
`motion::freeze_clock(None)` when the test ends. The clock is local to the
thread. For scheduled tasks, advance the test executor separately with
`cx.executor().advance_clock(duration)`.

Keep mutually exclusive gestures in one state, as the
[scrubber](../crates/skaera-widgets/src/scrub.rs) does for a drag and a
touchpad gesture. Test what happens when a second gesture interrupts the
first. For example, the [filmstrip](../crates/skaera-widgets/src/filmstrip.rs)
lets a finger catch a moving strip and reverse it without opening a file.

Check cancellation as well as release. Dismiss the view mid-gesture, advance
time and check that no late callback commits the selection. Keep tasks and
subscriptions with the entity that owns them so dropping their handles
cancels them. Detach only work meant to outlive its handle.

### Environment variables

These help when looking into a problem:

| Variable | Does |
| --- | --- |
| `SKAERA_WINDOW_SIZE=360x720` | Opens windows at this size |
| `SKAERA_DUMP_FRAMES=<folder>` | Saves each window's newest frame there as a PNG |
| `SKAERA_MEASUREMENTS=1` | Prints startup steps and frame times |
| `SKAERA_HDR=on` or `off` | Allows or stops HDR ([HDR](hdr.md#turning-hdr-on-or-off)) |
| `SKAERA_NO_SANDBOX=1` | Decodes pictures in the app itself ([Sandboxing](sandboxing.md#what-an-app-needs-to-do)) |
| `SKAERA_HEADLESS=1` | Runs without opening windows |
| `SKAERA_SHM_FRAMES=1` | Sends frames through shared memory instead of GPU buffers |
| `SKAERA_LINEAR_FRAMES=1` | Uses the simplest GPU buffer layout |
| `SKAERA_DEVICE_ID=<id>` | Picks the GPU by its device ID |
| `SKAERA_PATH_SAMPLE_COUNT=0` | Turns off smoothing of drawn paths, for a driver that fails with it |
| `SKAERA_FONTS_GAMMA`, `SKAERA_FONTS_GRAYSCALE_ENHANCED_CONTRAST` | Change how text edges are blended |

## Contributing

- Format only the files you change. Never run `cargo fmt --all`: the code from
  GPUI and `vendor/` isn't formatted with rustfmt, and doing it all at once
  would bury real changes.
- Comment every workaround with why it's there and when it can go.
- List a change to a crate in `vendor/` in that crate's `PATCHES.md`.
- Make one change per commit, with a message saying what changed and why.
- Start a change to how widgets look or behave as mockups: a few options, from
  which one is chosen ([Design guidelines](hig.md)).
- Name a new widget plainly for what it is. Give it a screen-reader role and
  keys, and list it in [Widgets](widgets.md).

### Making a release

Skaera is numbered by what a release means for the apps on it
([Semantic Versioning](https://semver.org)):

| Number | While it starts with 0 | From 1.0.0 |
| --- | --- | --- |
| First, `1.0.0` | Names and defaults have settled | An app may have to change |
| Middle, `0.2.0` | An app may have to change | Something new |
| Last, `0.1.1` | Fixes, and anything else no app has to change for | Fixes |

The apps are numbered by the day instead, such as `2026.12.24`. Apps name Skaera's tag, so
never move or delete one.

1. Give that version to every crate in `crates/` and to `examples/Cargo.toml`, then
   run `cargo check` for `Cargo.lock`.
2. Put it at the top of `CHANGELOG.md`, and in the install steps of `README.md`. Lay its
   entry out as [below](#the-releases-page).
3. Push, and wait for CI to pass.
4. Tag that commit, such as `v0.1.0`, and publish a GitHub release named `Skaera 0.1.0`
   with what `cargo run -p release-notes v0.1.0` writes.
5. Move each app to the new tag, run `flatpak-sources` in it, and test it.

### The release's page

`tools/release-notes` writes the page of a release, for Skaera and for every app. An
app's workflow fetches its one file, `src/main.rs`, and builds it with `rustc`. It takes what's new from
these parts of the release's entry in `CHANGELOG.md`:

| Part | What it's for |
| --- | --- |
| A first paragraph | Sums the release up |
| A list after it | What's in a first release, which needs no headings |
| `### Added`, `### Changed`, `### Removed`, `### Fixed` | What's new. Needed after the first release |
| `### Moving to this release` | What someone has to do or change |
| `### Known problems` | What's still wrong |

Anything under another heading stays in the changelog, and the page links to it. The rest
comes from `README.md`, `Cargo.toml` and Git's tags, as the top of that file says.

## How the code is organised

| Crate | What it is |
| --- | --- |
| `skaera` | What apps depend on: everything below behind one name |
| `skaera-core` | App state, windows, elements, layout, text, input and accessibility |
| `skaera-widgets` | The widgets, at `skaera::widgets` ([Widgets](widgets.md)) |
| `skaera-wayland` | The platform on Linux: Wayland windows and input, and the desktop's portals |
| `skaera-ios` | The platform on iOS: a UIKit window, touches, the keyboard and Files ([iOS](ios.md)) |
| `skaera-render` | The renderer, which draws with Vulkan on Linux and Metal on iOS |
| `skaera-decode` | Picture decoding, and the workers it runs in ([Sandboxing](sandboxing.md)) |
| `skaera-portal` | The Linux desktop's portals: files, links, settings, the camera and notifications |
| `skaera-macros` | Macros such as `#[derive(IntoElement)]` and `#[skaera::test]` |

Three tools for Skaera and its apps are in `tools/`. Each is one file that needs nothing but
Rust:

| Tool | What it does |
| --- | --- |
| `release-notes` | Writes [a release's page](#the-releases-page) |
| `ios-app` | Puts a program built for iOS into an app, on a Mac ([iOS](ios.md)) |
| `flatpak-sources` | Brings an app's `packaging/flatpak/cargo-sources.json` in line with its `Cargo.lock`. Install it with `cargo install --git https://github.com/Mars7x/Skaera flatpak-sources` |

`skaera-core` knows nothing about Wayland, UIKit or the GPU. `skaera-wayland` and
`skaera-ios` depend on the core and the renderer, and `skaera` joins them all. An app is
built with one of the two, picked by what it's built for.

### Inside skaera-core

| Folder | What's in it |
| --- | --- |
| `app/` | `App`, entities, contexts, globals, subscriptions and assets |
| `window/` | `Window`: frames, focus, finding what's under the pointer, painting and the accessibility tree |
| `element/` | The `Element` trait, views, and elements such as `div`, `img`, `svg`, lists and text |
| `style/` | `Style`, the styling methods and colours |
| `layout/` | Sizes and positions, and the taffy layout engine |
| `text/` | Fonts, shaping, wrapping and lines |
| `render/` | The `Scene` a frame paints into |
| `input/` | Actions, key bindings, key dispatch, input events and tab stops |
| `platform/` | The traits a platform and renderer implement, and the test platform |
| `images/` | The loader behind `img()` ([Images](images.md)) |
| `executor/` | Running tasks on the main thread and in the background |
| `util/` | Helpers that came with GPUI |

`lib.rs` exports public items at the crate's root, so a type is
`skaera::Window` whichever folder it's in. Code inside the core uses
`crate::Window` in the same way, so files can move freely.

## The platform and the renderer

The core reaches the system through traits in `skaera::platform`:

| Trait | For |
| --- | --- |
| `Platform` | The event loop, windows, the clipboard, file dialogs, links and the keyboard layout |
| `PlatformWindow` | One window: its size, its input, and `draw`, which takes a `Scene` |
| `PlatformDisplay` | A monitor |
| `PlatformTextSystem` | Fonts and shaping. The core has one, `CosmicTextSystem` |
| `PlatformAtlas` | The texture holding glyphs, icons and pictures, which decoders put theirs in from their own threads |

`skaera::Application::new` starts the platform. On Linux that's Wayland where there's a
compositor (the program that puts windows on screen), otherwise a headless one
that opens no windows. On iOS it's UIKit. Tests use the core's test platform through
`TestAppContext`.

There's no trait between a platform and `skaera-render`, as there is only
one renderer. Each window owns a `BladeRenderer` and hands it the scene. On Linux the
finished frame is attached to the window's Wayland surface. On iOS it goes to the screen's
Metal layer.

| In `skaera-wayland` | What's in it |
| --- | --- |
| `wayland/` | The connection, windows, input, touch, clipboard, cursors and frame pacing |
| `linux/` | What Wayland and headless share: the event loop, keyboard and portals |
| `headless/` | The platform without windows |
| `display_colour.rs` | Deciding when a window is in HDR ([HDR](hdr.md)) |

| In `skaera-render` | What's in it |
| --- | --- |
| `renderer.rs`, `shaders.wgsl` | Drawing a scene |
| `frames.rs` | The images handed to the compositor |
| `damage.rs` | Finding which parts changed |
| `backdrop.rs` | The frosted-glass blur |
| `atlas.rs` | The texture for glyphs, icons and pictures |
| `context.rs` | The GPU connection all windows share |

## A frame

How a change in an app's state reaches the screen:

1. A view calls `cx.notify()`, which marks its window as needing a frame. A
   window with nothing to change asks for none.
2. The window renders its root view, which returns a tree of elements.
3. taffy lays the tree out. Each element then prepares (`prepaint`) and paints,
   adding boxes, shadows, text and pictures to the `Scene`.
4. The renderer draws the scene into one of the window's three images.
5. On Linux the image goes to the compositor as a dma-buf, a GPU buffer shared without
   copying, or through shared memory where that isn't possible. Skaera tells the
   compositor which parts changed. On iOS it's drawn straight into the screen's layer.

Input comes the other way. The platform turns Wayland's events, or UIKit's, into
`PlatformInput`. The window finds what's under the pointer, and sends keys to
the focused element.

Layout isn't rounded, but boxes, shadows, text and icons are painted on whole
pixels so their edges stay sharp. A box being zoomed in an animation isn't
snapped, so it moves smoothly.

## Views and caching

A view is an entity that implements `Render`. Each frame renders every view
unless one is cached. Cache a big view that changes rarely, such as a page:

```rust
.child(AnyView::from(self.library_page.clone()).cached(
    StyleRefinement::default().size_full(),
))
```

It's then reused from its last frame until it, or an entity it read, calls
`notify`. The style gives its size, as its contents aren't laid out when it's
reused. Cache whole pages rather than small parts.

`kept` is for something that only moves, such as a page being swiped. It paints
from a recording during the motion, then draws itself again when the motion
stops or something is pressed. Everything the child shows must be in its key.

What opens over a page, such as a menu, is painted once and moved as a picture
(`Window::paint_floating`). What changes only its colour or shape, such as a
highlight, is painted again alone (`Window::paint_moving`). Neither draws the rest of
the window again, and the widgets use both. A video is painted again when its next
frame is due (`Window::paint_live` and `Window::live_on`).

A scroll area slides the same way, with a screen more painted each way than can be
seen. What follows it is painted by `Window::follow_scroll`. Asking for
`ScrollHandle::offset` while drawing has the window drawn for every frame of the
scroll, so a list that builds only what's near asks with `offset_as`, which draws it
again only when its answer changes.
`uniform_list` slides as far as the rows it built reach, half a view more than is seen.

## Contexts

| Context | For |
| --- | --- |
| `App` | The whole app: its entities, globals and services |
| `Context<T>` | One entity. It can also notify and emit events |
| `AsyncApp`, `AsyncWindowContext` | Held across `await`. Calls can fail, as the app or window may have gone |
| `TestAppContext`, `VisualTestContext` | Tests |

`Window` isn't a context. Functions that need one take `&mut Window` and a
context side by side.

## Closing

Every app closes in the same order:

1. It asks only if work would be lost, such as files still being copied.
2. Its windows go. `App::quit` does this before anything else. An app that quits
   with its last window calls it from `App::on_window_closed`.
3. It saves what's left in `App::on_app_quit`, on a background task. It has 10
   seconds (`SHUTDOWN_TIMEOUT`). This should be little: save as things change, and
   write nothing that hasn't.
4. It ends.

An app opened again during step 3 would read what's old. `SaveTurn::wait_in`, called
before anything saved is read, waits for the last copy, and
`Application::with_save_turn` has this one take its turn as it quits. Copies that stay
open don't wait for each other.

An app with one window opens `OnlyCopy::open_in` before that. If a copy is open already,
its window comes forward and the new one ends, so the two don't write over each other's
files. `Application::with_only_copy` has the app hear of it.

Don't save on the main thread as a window closes: on a busy disk the window stays until
it's written.

## Keys and focus

An action is a named command, declared with `actions!` or `#[derive(Action)]`
and bound to keys with `cx.bind_keys`. An element with a `key_context` handles
one with `.on_action(...)`. Keys go to the focused element first, then out
through its parents, so inner bindings win. If the focused element has gone,
keys start at the nearest parent still drawn.

- An element with a `tab_index` can take the focus.
- `.focus_section()` marks a part of the window, such as a sidebar. Tab and
  Shift+Tab move between sections.
- An arrow key that nothing else uses moves the focus to the nearest element
  that way. Up and Down stay in the same scrolling area.
- Tab, Page Up, Page Down, Home and End work the same way, when nothing else uses
  them. `window/keyboard.rs` has all of this.
- `Window::return_focus_after` gives the focus back to what had it when a dialog
  or menu closes. When a focused control goes, the focus moves to what took its
  place.
- `Window::keep_focus` and `return_focus` do that for a page that another opens over,
  once it's shown again.
- Enter and Space press a control as they come up, if they went down on it.
- `Window::keep_arrows_within` keeps the arrows inside an open dialog.
- `Window::focus_visible` is true while the keyboard is in use. The focus ring
  shows only then.

## Accessibility

Screen readers see a tree of the window's elements, built with AccessKit.

- An element is in the tree when it has an id and a role, such as
  `.role(Role::Button)`.
- Keep ids the same from frame to frame, or a screen reader takes the element
  for a new one.
- Set names and states with the `aria_` methods, such as `aria_label`,
  `aria_expanded` and `aria_disabled`. They are all in `element/div.rs`.
- `text!` makes its id from its place in the code. In a loop, give each one an
  id with `.with_id(...)`, or put it in a parent with its own id.
- `Text::new_inaccessible` leaves text out of the tree.
- `on_click` also answers a screen reader's press. Answer other requests with
  `.on_a11y_action(...)`.
- For a list where one item is current, keep the focus on the list and name the
  item with `aria_active_descendant`.
- An element of your own implements `a11y_role` and `write_a11y_info`.

In tests, `VisualTestContext::a11y_tree` gives the whole tree, and
`a11y_focused` the focused element. [Widgets](widgets.md) says what each widget
tells a screen reader.

## Dependencies

- No C libraries: a built app links only libc, and loads Vulkan when it starts.
  Keep it that way when adding a crate.
- The core has no HTTP client.
- `vendor/` holds the crates Skaera changes or carries: `blade-graphics`,
  `blade-macros` and `blade-util` for Vulkan, `cosmic-text` for text, `kbvm`
  for the keyboard, and `taffy` for layout. The last three are outside the
  workspace, so `cargo test --workspace` skips their own tests.
- [Licensing](licensing.md) lists where each part came from.

## Known limits and workarounds

- The [roadmap](../ROADMAP.md) lists what's missing.
- [Images](images.md#known-limits-and-workarounds), [HDR](hdr.md#workarounds) and
  [Sandboxing](sandboxing.md#known-limits) list their own workarounds, with when
  each can go.
