# Images

How to show pictures in an app, what Skaera can read, and how loading works.

- [Showing a picture](#showing-a-picture)
- [Formats](#formats)
- [Decoding a picture yourself](#decoding-a-picture-yourself)
- [Pictures an app makes](#pictures-an-app-makes)
- [How loading works](#how-loading-works)
- [Known limits and workarounds](#known-limits-and-workarounds)
- [Tests and benchmark](#tests-and-benchmark)

## Showing a picture

Use `img()` with a file path, an asset compiled into the app, or an `Image`
holding bytes in memory. The picture is decoded in the background, at the size
it's shown, and kept in a cache.

Call `skaera::sandbox::dispatch()` first in `main`. Without it, a release build
won't show pictures from outside the app ([Sandboxing](sandboxing.md)).

| To | Call |
| --- | --- |
| Choose how it fits its box | `.object_fit(...)` |
| Show something while it loads | `.with_loading(...)`, shown after 200 ms, or as `.loading_after(...)` says |
| Show something if it fails | `.with_fallback(...)` |
| Fade it in once loaded | `.fade_in(...)`, and `.fade_after(...)` for how slow a load must be |
| Decode it for a bigger size, such as one it will grow to | `.decode_size(size)` |
| Read a changed file again | `ImageSource::remove_asset` |
| Change the cache's memory budget | `cx.set_image_memory_budget(bytes)`, 256 MiB by default |
| See what's cached, queued and decoded | `cx.image_loader_stats()` |

Skaera has no HTTP client. Download a picture first, then show the file.

## Formats

| Format | Animated | Notes |
| --- | --- | --- |
| PNG and APNG | Yes | HDR when marked as PQ or HLG |
| JPEG | No | Turned upright by its EXIF orientation |
| WebP | Yes | Stills turned upright by their EXIF orientation |
| GIF | Yes | |
| JPEG XL | Yes | HDR in PQ, HLG or linear light. An app can leave it out |
| SVG | No | Drawn at the size shown |
| ICO and BMP | No | The largest picture in an `.ico` |

Colour profiles are converted to sRGB. [HDR](hdr.md) covers HDR pictures.

The decoders are all Rust: the `image` crate for PNG, JPEG, WebP, GIF, ICO and
BMP, `jxl` for JPEG XL and `resvg` for SVG.

JPEG XL and words in SVGs are on by default. An app that never shows a JPEG XL
is about 900 KB smaller without it. One whose SVGs have no words in them, icons
included, is 0.2 MB smaller without those, and its picture workers start without
loading the fonts. Name the ones to keep:

```toml
skaera = { …, default-features = false, features = ["svg-text"] } # or "jpeg-xl"
```

## Decoding a picture yourself

These block until they're done, so call them from a background task.

| Function | For |
| --- | --- |
| `skaera::decode_image` | Any picture. Decodes in a sandboxed worker |
| `skaera::decode_image_from` | The same, naming where the picture came from, so different sources don't share a worker |
| `skaera::probe_image`, `probe_image_from` | Only the picture's size |
| `skaera::decode_trusted_image`, `probe_trusted_image` | Pictures compiled into the app. Decodes in the app itself |

`DecodeTarget` says how big. `Scale(1.0)`, also called `ORIGINAL`, is the
picture's own size, and `Fit` fits or covers a box in device pixels. Only an
SVG is ever scaled up.

`skaera_decode::decode_first_frame` decodes only the first frame of an
animation. It works in the calling process, so use it only inside a sandbox of
your own.

## Pictures an app makes

### Large pictures

A `RenderImage` goes to the GPU in the first frame that draws it, which a large
one holds up. `Window::image_preparer` does it from a background task instead.

```rust
let preparer = window.image_preparer();
cx.spawn(async move |this, cx| {
    let prepared = cx
        .background_executor()
        .spawn(async move { preparer.prepare(RenderImage::new([frame])) })
        .await;
    this.update(cx, |view, cx| {
        view.picture = Some(prepared.take());
        cx.notify();
    })
})
```

- A `PreparedImage` that's dropped, as when the task is cancelled, comes off the
  GPU by itself. Once taken, call `cx.drop_image` when you're done with it.
- It does nothing for animations and HDR pictures, which go in as they're drawn.

### Live previews

`SharedImage` and `MappedImagePool` are for previews drawn as fast as they
change. Both are drawn like any other picture, with the same fit, clipping and
rounded corners, and nothing is decoded.

#### SharedImage

An image that another Vulkan device in the same process draws into.

- Both devices must be on the same GPU and driver.
- It holds RGBA8, or 16-bit float in linear BT.2020 for HDR.
- `SharedImageDescriptor` has a `failed` flag, set when the image can't be used,
  so the app can fall back to another way.
- Don't write to the image until every lease on it has been dropped. The safety
  notes on `SharedImage::new` give the exact rules.

#### MappedImagePool

Memory on the window's own GPU that the app writes pixels into.

- `new` takes sRGB RGBA8, and `new_hdr` takes linear BT.2020 in 32-bit float.
- A pool holds at most four slots or 512 MiB, and a slot at most 256 MiB.
- A slot is lent for writing only when no frame is using it.
- `new` returns `None` when there isn't exactly one live renderer, or no
  suitable memory. Use an ordinary picture then.

## How loading works

The loader is in `crates/skaera-core/src/images/`, and the decoders are in
`crates/skaera-decode/`, which has no UI dependencies.

1. As it paints, `img()` asks for the picture at its box's size in device
   pixels. The size is rounded up, so small changes reuse what's decoded.
2. If the box has no set width or height, the loader first reads the picture's
   size from the start of the file.
3. Requests go to a few background decoders, newest first. A request is dropped
   if its picture leaves the screen before decoding starts.
4. The picture is decoded whole, scaled down in linear light, turned upright,
   then converted to sRGB.
5. The result goes into the cache. When the cache is over its budget, the
   pictures shown least recently go first. Pictures on screen are never dropped.

A picture that failed is tried again when it next comes into view.

Pictures drawn through `image_cache` skip this loader. They load at full size
and stay in that cache.

## Known limits and workarounds

- JPEG and JPEG XL are decoded at full size, then scaled. Decoding a photo takes
  about three times its full size in memory. This can go when the decoders can
  scale as they read (zune-image#434, libjxl/jxl-rs#857).
- Animation frames that ask for 10 ms or less are shown for 100 ms, as browsers
  do.
- An SVG can't show other files. Only pictures inside it, as `data:` URLs, are
  drawn, so a picture from the web can't read your files.
- A PNG's EXIF orientation is ignored.
- Grey and CMYK colour profiles are ignored.
- Pictures with wide colours, such as Display P3, are converted to sRGB.
- A view reused with `AnyView::cached` doesn't count its pictures as shown, so
  they can be dropped from the cache while it's on screen. Give such an app a
  larger budget.

## Tests and benchmark

- `crates/skaera-decode/tests/decoding.rs` covers each format.
- `crates/skaera-decode/tests/sandbox.rs` covers the same decoders in workers.
- `crates/skaera-core/src/images/loader.rs` has the loader's own tests.

`image_grid` scrolls a grid of 400 pictures and prints times and memory:

```sh
cargo run --release -p skaera-examples --example image_grid
```

`--full` loads every picture at full size instead, and `--workers N` sets the
number of workers.
