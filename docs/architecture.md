# Architecture

How Skaera is put together: its crates, how a frame gets drawn, and the
ideas an app works with. A few words first:

- The **compositor** is the program that puts windows on screen (GNOME's
  is Mutter). Skaera talks to it over **Wayland**.
- The **platform** is the code that speaks to the compositor and the
  desktop: windows, input, the clipboard, portals.
- The **renderer** draws a window's contents with the GPU.
- A **scene** is the list of shapes, text and pictures one frame paints.
- A **dma-buf** is a GPU image shared between processes, so a frame
  reaches the compositor without being copied.

## The crates

| Crate | What it is |
| --- | --- |
| `skaera` | What apps depend on: the core, the widgets (`skaera::widgets`) and the Wayland platform behind one name |
| `skaera-core` | The toolkit: app state, windows, elements, layout, text, input, accessibility, and the seam a platform plugs into |
| `skaera-macros` | Its procedural macros (`#[derive(IntoElement)]`, `#[derive(Action)]`, `#[skaera::test]` and others) |
| `skaera-wayland` | The platform: Wayland windows and input, the desktop portals, and a headless fallback |
| `skaera-render` | The Vulkan renderer the platform draws with |
| `skaera-decode` | Picture decoding with no UI dependencies, and the sandboxed worker processes it runs in ([sandboxing.md](sandboxing.md)) |
| `skaera-widgets` | The widget set ([widgets.md](widgets.md)) |

This page is mostly about the core, and the seam between it and the
platform and renderer.

```
skaera (facade) ──> skaera-widgets ──> skaera-core <── skaera-render
       │                                   ^               ^
       └──────────> skaera-wayland ────────┴───────────────┘
```

The core depends on neither Wayland nor the GPU; `skaera-wayland` depends
on the core and on `skaera-render`, which depends only on the core (and
Blade).

## The core's folders

`crates/skaera-core/src/` is grouped by purpose:

| Folder | What's in it |
| --- | --- |
| `app/` | `App`, entities and their contexts (`Context`, `AsyncApp`, `TestAppContext`), globals, subscriptions, and assets with their cache |
| `window/` | `Window`: the frame cycle, focus, hit testing, painting calls, prompts and the accessibility tree (`a11y.rs`) |
| `element/` | The `Element` trait, views (`view.rs`), the element arena, and the elements: `div`, `img`, `svg`, `canvas`, text, lists, `anchored`, `deferred`, animation, scroll shadows and the mouse-wheel glide and touchpad fling (`wheel_motion.rs`), and `kept`, which redraws what only moves from a recording (`kept.rs`) |
| `style/` | `Style` and the `Styled` builder methods, colours, and the default colours (`skaera::colors`) |
| `layout/` | Geometry (`Pixels`, `Point`, `Bounds` and the rest) and the taffy layout engine |
| `text/` | The text system: fonts, shaping, line layout and wrapping, `SharedString`, and the cosmic-text backend (`cosmic.rs`) |
| `render/` | The `Scene` a frame paints into and its primitives, its bounds tree, path building and SVG rasterizing |
| `input/` | Actions, keymaps and key dispatch, keystrokes, input events, the text-input handler and tab stops |
| `platform/` | The seam, public as `skaera::platform` (`mod.rs`): the platform and renderer traits and the types they pass; keyboard layouts, what a window's display can show (`display_colour.rs`: `DisplayColour`), and the test platform (`test/`) that `TestAppContext` runs on |
| `images/` | The shared loader `img()` uses: decoding at the size shown, off the main thread and in sandboxed workers (the decoders are `skaera-decode`'s, re-exported here with `skaera::sandbox`), and a cache with a memory budget (`docs/images.md`) |
| `executor/` | The foreground and background executors (a platform's `PlatformDispatcher` runs their tasks) |
| `util/` | Helpers carried from Zed: `collections`, `sum_tree`, `Refineable`, `ArcCow` and logging |

`lib.rs` declares these and re-exports their public items at the crate
root, so everything is `skaera::Window`, `skaera::div`, `skaera::Bounds`
and so on, whatever folder it lives in. The modules apps reach by path are
`skaera::prelude`, `skaera::sandbox`, `skaera::colors`, `skaera::collections`,
`skaera::sum_tree` and, with
`test-support`, `skaera::test`. `skaera::platform` is for platform and
renderer crates rather than apps; its app-facing types (window options,
cursors, the clipboard's items) are at the root as well, and the rest only
there. Inside the core, code names items the same
way (`crate::Window`), so a file can move between folders without its users
changing.

Apps call `skaera::sandbox::dispatch()` first in `main`: the image
decoders' workers are the app's own executable, started again, and that
call is where they branch off (`docs/sandboxing.md`).

## The seam: `skaera::platform`

The core drives an app through traits a platform implements, all in
`skaera::platform` (the core's `platform/mod.rs`, whose module docs list
them):

- `Platform`: the event loop and executors (`PlatformDispatcher`),
  windows and displays, the clipboard, file choosers, links,
  the keyboard layout and the text system (`PlatformTextSystem`;
  `CosmicTextSystem` is the core's, on cosmic-text, for any platform to
  use).
- `PlatformWindow`: a window's size and state, the input it receives
  (handed to the core as `PlatformInput`), text input through a
  `PlatformInputHandler`, accessibility (AccessKit) updates, the regions
  the compositor blurs behind it (`set_blur_shapes`), what its display
  can show (`display_colour`) and its frames: each frame the core paints a
  `Scene` and passes it to `draw`.
- The renderer's side: the `Scene`'s primitives (`Quad`, `Shadow`,
  `Underline`, paths, `MonochromeSprite`, `PolychromeSprite`,
  `PaintSurface`, `Backdrop`), which `Scene::batches` gives in drawing
  order, and the window's `PlatformAtlas`, which the core rasterizes
  glyphs, icons and pictures into (`AtlasKey` to `AtlasTile`) and the
  renderer samples.

`skaera::Application` (in the facade) is the core's `Application` built
with `Application::with_platform(skaera_wayland::current_platform(..))`:
Wayland where there's a compositor, headless otherwise. That call is the
one place a platform is chosen; tests use the core's test platform
through `TestAppContext` instead.

`skaera-wayland` and `skaera-render` meet without a trait: each Wayland
window owns a `skaera_render::BladeRenderer`, hands it the scene, and
attaches the frame it returns to its surface (as a dma-buf, or a shared
memory copy), with the colour description the window's `DisplayColour`
calls for. There is one renderer, and the frames it hands over are
Wayland's dma-buf formats, so a trait there would only add a layer.

| `skaera-wayland/src/` | What's in it |
| --- | --- |
| `lib.rs` | `current_platform`: Wayland, or headless |
| `linux/` | What Wayland and headless share: `LinuxPlatform` (the `Platform` on a `LinuxClient`), the calloop dispatcher, xkb and the desktop portal |
| `wayland/` | The Wayland client and windows: input, touch, clipboard, cursors, and colour management (`colour.rs`) |
| `display_colour.rs` | The HDR decisions: the compositor's description of a display, and the `DisplayColour` it makes, under the policy (`docs/hdr.md`) |
| `headless/` | The platform with no compositor, which opens no windows |

| `skaera-render/src/` | What's in it |
| --- | --- |
| `renderer.rs` | `BladeRenderer`: draws a scene, in 8-bit sRGB or, on an HDR display, 16-bit linear light (`docs/hdr.md`) |
| `shaders.wgsl` | The shaders, checked at build time (`build.rs`); `colour.rs` mirrors their HDR output pass for tests |
| `frames.rs` | The frames handed to the compositor, as dma-bufs or shared memory |
| `backdrop.rs` | The backdrop blur |
| `atlas.rs` | `BladeAtlas`, the `PlatformAtlas` |
| `context.rs` | The GPU context, shared by a client's windows |

## A frame

How a change in an app's state becomes pixels on screen:

1. The `App` owns every entity's state. An `Entity<T>` is a handle to it,
   read and updated through a context (`cx`). A view is an entity that
   implements `Render`.
2. When a view calls `cx.notify()`, its window is marked dirty, which wakes
   the platform (`PlatformWindow::redraw_waker`): an idle window asks the
   compositor for no frames and commits nothing, so it draws at once, or on
   the next frame callback if it drew within the last refresh
   (`skaera-wayland`'s `wayland/pacing.rs`). The window renders its root
   view, which builds a tree of elements. While it animates (a callback for
   its next frame), each frame asks for the next.
3. Each element requests layout (`request_layout`), and taffy lays the tree
   out. Elements then prepaint (hitboxes, scroll offsets, focus) and paint,
   pushing quads, shadows, sprites, paths, backdrops and surfaces into the
   `Scene`.
4. The window passes the scene to `skaera-render`'s Blade renderer, which
   draws it with Vulkan into one of three images per window, handed to the
   compositor as a dma-buf (or copied into shared memory where that isn't
   possible). `skaera-render`'s `frames.rs` has the details. The images are 8-bit sRGB, or on a display the desktop runs in
   HDR, 16-bit float in linear light, which the window describes to the
   compositor itself through Wayland's colour management: the interface
   stays at SDR reference white and only HDR pictures go brighter
   (`Window::display_colour`; `docs/hdr.md`).
5. Input comes back the other way: `skaera-wayland`'s client turns events
   into `PlatformInput`, the window hit-tests mouse events against the frame's
   hitboxes and dispatches keys through the key-dispatch tree.

Boxes are placed on whole device pixels as they're painted. Layout itself
isn't rounded, so a box whose width came from its text could start part
way into a pixel; when it's painted unzoomed, a quad's edges, and the
shadow under it, snap to the nearest device pixel, as browsers snap
backgrounds and borders. A box being zoomed (mid-animation) moves smoothly
instead. Text and icons are drawn on whole pixels too.

Only what changed is sent on: the renderer compares the frame's primitives
with the last frame's and the window damages only those rectangles
(`BladeRenderer::take_damage`), and the accessibility tree goes to the
screen reader as the nodes that changed (`A11yUpdate`).

### Caching views

By default every frame renders every view. A view that is big and changes
rarely (a page, a sidebar, a long list) can be drawn from its last frame
instead, until it or an entity it read calls `notify`:

```rust
.content(AnyView::from(self.library_page.clone()).cached(
    StyleRefinement::default().size_full(),
))
```

The style is the view's box, since its contents aren't laid out when it's
reused. A reused view keeps its hitboxes, key handlers, focus and
accessibility nodes (`Window::reuse_prepaint`/`reuse_paint`).
`Window::refresh` draws every view afresh, and so does the first frame
after a screen reader starts. Cache whole pages, not small parts: each
cached view keeps its last frame's state, and a caret blink or a hover only
re-renders the view it happens in.

## Contexts

- `App`: the whole app's state, globals and services.
- `Context<T>`: an entity's own context, which also notifies its observers
  and emits its events; it dereferences to `App`.
- `AsyncApp` and `AsyncWindowContext`: held across `await` points. Their
  calls are fallible, as the app or window may be gone by then.
- `TestAppContext` and `VisualTestContext`: for tests; they panic instead of
  failing, and drive the test platform.

`Window` is not a context: functions that touch a window take
`&mut Window` and a context side by side.

## Keys and actions

Actions are types declared with `actions!` or `#[derive(Action)]`. A view
handles one with `.on_action(cx.listener(...))` on an element that has a
`key_context`, and keys are bound with `cx.bind_keys`. Dispatch starts at
the focused element and bubbles out, so an inner context's bindings win
over its parents'. Bindings can be sequences (`"ctrl-k left"`). If the
focused element isn't drawn any more (a button that removed itself, a
closed page's field), dispatch starts at the nearest element still drawn
round where it was, so window shortcuts keep working.

### Focus

- An element with a `tab_index` is a *tab stop*: somewhere the keyboard
  focus can rest. Each frame records where each stop was painted.
- `.focus_section()` marks a part of the window (a sidebar, a header bar,
  a page). Tab and Shift+Tab move between sections, in the order they're
  painted (`Window::focus_next_section`), entering one where its focus last
  was or at its stop nearest the top left.
- An arrow key nothing else takes moves the focus to the nearest stop that
  way on screen (`Window::focus_toward`, `input/spatial.rs`). Up and Down
  keep to the column they started in and to their scroll area's pane, so
  they never jump into a sidebar beside it; Left and Right go anywhere. A
  stop the keyboard moves to is scrolled into view.
- `Window::focus_visible` says whether the keyboard is in use (on with any
  key, off with a pointer press), as GTK's `:focus-visible` does. The
  widgets' focus ring shows only then.

## Accessibility

Windows publish an AccessKit tree. An element appears in it when it has an
id (its global id is made from its ancestors' ids) and a role
(`.role(Role::Button)`). Keep ids stable from frame to frame, or a screen
reader sees the node replaced. `text!` derives its id from where it's
written, so text made in a loop needs `.with_id(...)` or a parent with an
id of its own; `Text::new_inaccessible` leaves it out. Elements answer a
screen reader's requests with `.on_a11y_action(...)`; `on_click` registers
the click action itself. `Application::inaccessible` turns the tree off.

A node's name and states are set on the element: `aria_label`,
`aria_description`, `aria_value`, `aria_placeholder`, `aria_toggled`,
`aria_selected`, `aria_expanded`, `aria_disabled`, `aria_busy`,
`aria_modal`, `aria_live`, `aria_has_popup`, `aria_keyboard_shortcut`,
`aria_described_by` (a descendant that describes it, such as its tooltip,
while that's drawn), `aria_hidden`, `aria_invalid` (a field with an
error), numeric values with their step and page
(`aria_numeric_value_step`, `aria_numeric_value_jump`), a place in a set,
a table's rows and columns, `aria_multiselectable`, `aria_sort` (a column
header's direction) and `aria_active_descendant` (a list's or grid's
current item, by the ids on the way to it, while the list keeps the
focus; dropped while that item isn't drawn). A `uniform_list` takes a
role and these states as a `div` does. An element of an app's own
(implementing `Element`, as the collection views' items do) gives its
role through `a11y_role` and its states through `write_a11y_info`, and
answers a screen reader's action with `Window::on_a11y_action` on its
`GlobalElementId::accesskit_node_id`, while `Window::accessibility_active`
says one is listening. `Window::insert_debug_bounds` records what such an
element paints for tests, as a div's `debug_selector` does. In tests, `VisualTestContext::a11y_tree` gives the whole tree as a
screen reader has it (`a11y_tree_with_ids` with each node's id, to
follow relations), and `a11y_focused` the focused node.
`docs/widgets.md` says what each widget gives screen readers.

## Conventions

The project's conventions (formatting, workarounds, vendored crates) are in
the README's [Contributing](../README.md#contributing) section.
