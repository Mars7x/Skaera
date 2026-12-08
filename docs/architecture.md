# Architecture

Skaero is four crates and a facade: `skaero-core` (the toolkit),
`skaero-macros` (its procedural macros), `skaero-decode` (picture decoding
with no UI dependencies, and the sandboxed worker processes it runs in:
`docs/sandboxing.md`), `skaero-widgets` (the widget set) and `skaero`, which
apps depend on. This page is about the core.

## The core's folders

`crates/skaero-core/src/` is grouped by purpose:

| Folder | What's in it |
| --- | --- |
| `app/` | `App`, entities and their contexts (`Context`, `AsyncApp`, `TestAppContext`), globals, subscriptions, and assets with their cache |
| `window/` | `Window`: the frame cycle, focus, hit testing, painting calls, prompts, the inspector and the accessibility tree (`a11y.rs`) |
| `element/` | The `Element` trait, views (`view.rs`), the element arena, and the elements: `div`, `img`, `svg`, `canvas`, text, lists, `anchored`, `deferred`, animation, scroll shadows and the mouse-wheel glide and touchpad fling (`wheel_motion.rs`) |
| `style/` | `Style` and the `Styled` builder methods, colours, and the default colours (`skaero::colors`) |
| `layout/` | Geometry (`Pixels`, `Point`, `Bounds` and the rest) and the taffy layout engine |
| `text/` | The text system: fonts, shaping, line layout and wrapping, `SharedString`, and the cosmic-text backend (`cosmic.rs`) |
| `render/` | The `Scene` a frame paints into, its bounds tree, path building, SVG rasterizing, and the Blade (Vulkan) renderer in `blade/` with its shaders, which draw 8-bit sRGB frames or, on an HDR display, 16-bit linear ones (`docs/hdr.md`; `colour.rs` mirrors the shaders' HDR output pass for tests) |
| `input/` | Actions, keymaps and key dispatch, keystrokes, input events, the text-input handler and tab stops |
| `platform/` | The platform traits (`mod.rs`), app menus, keyboard layouts, what a window's display can show (`display_colour.rs`: `DisplayColour` and the HDR decisions), and the backends: `linux/` (what Wayland and headless share: the `LinuxPlatform`, xkb, the desktop portal), `wayland/` (with `colour.rs`, its colour management), `headless/` and `test/` |
| `images/` | The shared loader `img()` uses: decoding at the size shown, off the main thread and in sandboxed workers (the decoders are `skaero-decode`'s, re-exported here with `skaero::sandbox`), and a cache with a memory budget (`docs/images.md`) |
| `executor/` | The foreground and background executors, and the Linux dispatcher that runs their tasks |
| `util/` | Helpers carried from Zed: `collections`, `sum_tree`, `Refineable`, `ArcCow` and logging |

`lib.rs` declares these and re-exports their public items at the crate
root, so everything is `skaero::Window`, `skaero::div`, `skaero::Bounds`
and so on, whatever folder it lives in. The modules apps reach by path are
`skaero::prelude`, `skaero::sandbox`, `skaero::colors`, `skaero::collections`,
`skaero::sum_tree`, `skaero::inspector_reflection` and, with
`test-support`, `skaero::test`. Inside the core, code names items the same
way (`crate::Window`), so a file can move between folders without its users
changing.

Apps call `skaero::sandbox::dispatch()` first in `main`: the image
decoders' workers are the app's own executable, started again, and that
call is where they branch off (`docs/sandboxing.md`).

## A frame

1. The `App` owns every entity's state. An `Entity<T>` is a handle to it,
   read and updated through a context (`cx`). A view is an entity that
   implements `Render`.
2. When a view calls `cx.notify()`, its window is marked dirty. On the next
   frame callback from the compositor, the window renders its root view,
   which builds a tree of elements.
3. Each element requests layout (`request_layout`), and taffy lays the tree
   out. Elements then prepaint (hitboxes, scroll offsets, focus) and paint,
   pushing quads, shadows, sprites, paths, backdrops and surfaces into the
   `Scene`.
4. The Blade renderer draws the scene with Vulkan into one of three images
   per window, handed to the compositor as a dma-buf (or copied into shared
   memory where that isn't possible). `render/blade/frames.rs` has the
   details. The images are 8-bit sRGB, or on a display the desktop runs in
   HDR, 16-bit float in linear light, which the window describes to the
   compositor itself through Wayland's colour management: the interface
   stays at SDR reference white and only HDR pictures go brighter
   (`Window::display_colour`; `docs/hdr.md`).
5. Input comes back the other way: the Wayland client turns events into
   `PlatformInput`, the window hit-tests mouse events against the frame's
   hitboxes and dispatches keys through the key-dispatch tree.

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
over its parents'. Bindings can be sequences (`"ctrl-k left"`).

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

- Every workaround has a comment saying why it's there and when it can go.
- Never run `cargo fmt --all` or rustfmt over the whole tree: the code from
  gpui and `vendor/` isn't rustfmt-clean, and a blanket format would bury
  real changes. Format only what you wrote.
- Changes to vendored crates are listed in each one's `PATCHES.md`.
