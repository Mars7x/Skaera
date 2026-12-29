//! The image loader `img()` uses: a bounded pool of decoders, newest
//! requests first, cancelling pictures that left the screen before they were
//! decoded, and one cache keyed by source and size bucket with a memory
//! budget, dropping the least recently shown first.
//!
//! The bookkeeping is [`LoaderState`], plain data behind a mutex, so it can
//! be tested without an app. [`ImageLoader`] is the app global that holds it,
//! starts decoders on the background executor and wakes views when their
//! pictures arrive.

use super::{
    DecodeTarget, ImageInfo, decode_image_from, decode_trusted_image, prepare::only_tile,
    probe_image_from, probe_trusted_image, sandbox,
};
use crate::collections::{HashMap, HashSet};
use crate::{
    App, AssetSource, AtlasKey, BackgroundExecutor, EntityId, Global, Image, ImageCacheError,
    PlatformAtlas, RenderImage, Resource, Task, Window, WindowId, hash,
};
use parking_lot::Mutex;
use smallvec::SmallVec;
use std::{
    borrow::Cow,
    sync::{Arc, Weak},
};

/// The default memory budget for decoded pictures: about 270 covers at
/// 400 × 600 device pixels, or 18 full-screen 4K photos.
pub(crate) const DEFAULT_IMAGE_BUDGET: usize = 256 * 1024 * 1024;

/// Where a picture comes from.
#[derive(Clone)]
pub(crate) enum LoadSource {
    /// A file, an embedded asset or a URI (which isn't loaded: there's no
    /// HTTP client).
    Resource(Resource),
    /// Encoded bytes in memory.
    Image(Arc<Image>),
}

impl LoadSource {
    /// Its key in the cache.
    pub(crate) fn key(&self) -> u64 {
        match self {
            LoadSource::Resource(resource) => hash(&(0u8, resource)),
            LoadSource::Image(image) => hash(&(1u8, image.id())),
        }
    }

    /// Whether it's compiled into the app (an embedded asset), and so
    /// decoded in-process; everything else is decoded in a sandboxed
    /// worker.
    fn trusted(&self) -> bool {
        matches!(self, LoadSource::Resource(Resource::Embedded(_)))
    }

    /// The source its decoding worker is kept to: a file's folder. Pictures
    /// in memory share one.
    fn sandbox_source(&self) -> String {
        match self {
            LoadSource::Resource(Resource::Path(path)) => sandbox::source_of(path),
            _ => String::new(),
        }
    }

    fn read(&self, assets: &dyn AssetSource) -> Result<Cow<'_, [u8]>, ImageCacheError> {
        match self {
            LoadSource::Resource(Resource::Path(path)) => Ok(Cow::Owned(skaera_decode::read_picture(path)?)),
            LoadSource::Resource(Resource::Uri(uri)) => Err(ImageCacheError::Asset(
                format!("Remote images aren't loaded: {uri}").into(),
            )),
            LoadSource::Resource(Resource::Embedded(path)) => match assets.load(path) {
                Ok(Some(bytes)) => Ok(bytes),
                _ => Err(ImageCacheError::Asset(
                    format!("Embedded resource not found: {path}").into(),
                )),
            },
            LoadSource::Image(image) => Ok(Cow::Borrowed(image.bytes())),
        }
    }
}

/// The size a picture is decoded at, rounded up so small changes in size
/// (a window being resized, a cover lifting on hover) reuse what's decoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Bucket {
    /// Not decoded: only its size read, for layout.
    Probe,
    /// Its own size (an SVG at its own size × `SMOOTH_SVG_SCALE_FACTOR`).
    Original,
    /// Fitted inside, or covering, a box of device pixels.
    Fit {
        width: u32,
        height: u32,
        cover: bool,
    },
}

impl Bucket {
    /// The bucket for a box of `width` × `height` device pixels.
    pub(crate) fn for_box(width: f32, height: f32, cover: bool) -> Self {
        Bucket::Fit {
            width: bucket_dimension(width),
            height: bucket_dimension(height),
            cover,
        }
    }

    pub(crate) fn target(&self) -> DecodeTarget {
        match *self {
            Bucket::Probe => DecodeTarget::ORIGINAL,
            Bucket::Original => DecodeTarget::Scale(crate::SMOOTH_SVG_SCALE_FACTOR),
            Bucket::Fit {
                width,
                height,
                cover,
            } => DecodeTarget::Fit {
                width,
                height,
                cover,
            },
        }
    }
}

/// A box dimension rounded up: to 16 pixels below 128, then to an eighth
/// of its power of two (so 300 becomes 320 and 1000 becomes 1024), at most
/// 12.5% over from there.
pub(crate) fn bucket_dimension(pixels: f32) -> u32 {
    let pixels = (pixels.ceil().max(1.)) as u32;
    let step = if pixels <= 64 {
        16
    } else {
        let power = 1u32 << (31 - pixels.leading_zeros());
        (power / 8).max(16)
    };
    pixels.div_ceil(step) * step
}

/// Whether a picture decoded at `decoded` pixels is close enough to what
/// `wanted` asks for to show instead of decoding again: from a tenth smaller
/// (drawn slightly enlarged) to 60% bigger. `full_size` says it's a raster
/// picture at its own size, which can't be decoded any sharper, so any
/// smaller size will do too.
fn close_enough(decoded: (u32, u32), wanted: Bucket, full_size: bool) -> bool {
    let Bucket::Fit {
        width,
        height,
        cover,
    } = wanted
    else {
        return false;
    };
    let x = decoded.0 as f32 / width as f32;
    let y = decoded.1 as f32 / height as f32;
    let ratio = if cover { x.min(y) } else { x.max(y) };
    // Much bigger is left out too: the GPU's sampler would alias it.
    ratio <= 1.6 && (ratio >= 0.9 || full_size)
}

/// Who asked for a picture: the view to wake when it arrives, and the
/// window frame it was last asked for in.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Requester {
    pub(crate) window: WindowId,
    pub(crate) view: EntityId,
}

#[derive(Clone, Copy, Debug)]
struct Request {
    requester: Requester,
    frame: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Key {
    source: u64,
    bucket: Bucket,
}

/// What a job produced.
pub(crate) enum Outcome {
    Image(Result<(Arc<RenderImage>, ImageInfo), ImageCacheError>),
    Info(Result<ImageInfo, ImageCacheError>),
}

enum Entry {
    /// Waiting for a decoder, or (`running`) being decoded.
    Pending {
        seq: u64,
        running: bool,
        requests: SmallVec<[Request; 1]>,
        source: LoadSource,
    },
    /// Decoded, or failed.
    Done {
        image: Result<Arc<RenderImage>, ImageCacheError>,
        bytes: usize,
        last_shown: u64,
    },
}

/// A decode or probe for a decoder to run.
pub(crate) struct Job {
    key: Key,
    source: LoadSource,
}

impl Job {
    /// [`Self::run`], with a panic in it an error: the decoder's slot is
    /// given back, and the picture isn't waited for for ever.
    pub(crate) fn run_safely(&self, assets: &dyn AssetSource) -> Outcome {
        let run = std::panic::AssertUnwindSafe(|| self.run(assets));
        std::panic::catch_unwind(run).unwrap_or_else(|_| {
            let error = ImageCacheError::Asset("the decoder stopped".into());
            match self.key.bucket {
                Bucket::Probe => Outcome::Info(Err(error)),
                _ => Outcome::Image(Err(error)),
            }
        })
    }

    /// Reads and decodes (or probes) the picture.
    pub(crate) fn run(&self, assets: &dyn AssetSource) -> Outcome {
        let bytes = match (&self.source, self.key.bucket) {
            // A file is probed from its start alone (`probe_file`).
            (LoadSource::Resource(Resource::Path(_)), Bucket::Probe) => Ok(Cow::Borrowed(&[][..])),
            _ => self.source.read(assets),
        };
        let trusted = self.source.trusted();
        let source = self.source.sandbox_source();
        let decode = |bytes: &[u8], target| match trusted {
            true => decode_trusted_image(bytes, target),
            false => decode_image_from(&source, bytes, target),
        };
        let probe = |bytes: &[u8]| match trusted {
            true => probe_trusted_image(bytes),
            false => probe_image_from(&source, bytes),
        };
        let outcome = match self.key.bucket {
            Bucket::Probe => Outcome::Info(match &self.source {
                LoadSource::Resource(Resource::Path(path)) => probe_file(path, probe),
                _ => bytes.and_then(|bytes| probe(&bytes)),
            }),
            bucket => Outcome::Image(bytes.and_then(|bytes| {
                let decoded = decode(&bytes, bucket.target())?;
                let info = decoded.info;
                Ok((Arc::new(RenderImage::from(decoded)), info))
            })),
        };
        match &outcome {
            Outcome::Image(Err(error)) | Outcome::Info(Err(error)) => {
                log::warn!("Failed to load an image: {error}");
            }
            _ => {}
        }
        outcome
    }
}

/// How much of a file is read first to probe its size: a picture's
/// header is in its first few kilobytes, though a JPEG's EXIF thumbnail
/// can push its frame header past them.
const PROBE_PREFIX: usize = 64 * 1024;

/// Probes the picture in the file at `path` from as little of it as it
/// takes: its first `PROBE_PREFIX` bytes, then four times as many, and
/// so on to the whole file, while a probe of what was read fails (a
/// header cut short, or an SVG, which is read whole). A large photo no
/// longer has to be read whole for its size.
fn probe_file(
    path: &std::path::Path,
    probe: impl Fn(&[u8]) -> Result<ImageInfo, ImageCacheError>,
) -> Result<ImageInfo, ImageCacheError> {
    use std::io::Read as _;
    let mut file = skaera_decode::open_picture(path)?;
    let mut bytes = Vec::new();
    let mut want = PROBE_PREFIX;
    loop {
        let missing = want.saturating_sub(bytes.len()) as u64;
        let read = (&mut file).take(missing).read_to_end(&mut bytes)?;
        let whole = (read as u64) < missing || bytes.len() as u64 > skaera_decode::MOST_READ;
        match probe(&bytes) {
            Ok(info) => return Ok(info),
            Err(error) if whole => return Err(error),
            Err(_) => want = want.saturating_mul(4),
        }
    }
}

/// Numbers about the loader, for tests and benchmarks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImageLoaderStats {
    /// Decoded pictures in the cache.
    pub images: usize,
    /// The bytes they take.
    pub bytes: usize,
    /// The memory budget, in bytes.
    pub budget: usize,
    /// Pictures waiting for a decoder.
    pub queued: usize,
    /// Pictures being decoded.
    pub running: usize,
    /// Pictures decoded since the app started.
    pub decoded: u64,
    /// Requests cancelled before decoding, as their pictures left the screen.
    pub cancelled: u64,
    /// Pictures dropped from the cache to stay in the budget.
    pub evicted: u64,
}

/// The loader's bookkeeping.
pub(crate) struct LoaderState {
    entries: HashMap<Key, Entry>,
    /// The buckets each source has entries in.
    buckets: HashMap<u64, SmallVec<[Bucket; 2]>>,
    /// Each source's own size, once known.
    infos: HashMap<u64, ImageInfo>,
    next_seq: u64,
    /// Counts frames, across windows: when a picture was last shown.
    tick: u64,
    /// Each window's frame number.
    frames: HashMap<WindowId, u64>,
    /// What each window is showing in the frame it's drawing, and showed in
    /// the last one it drew. These are never evicted: the window's scene
    /// still draws from their textures.
    showing: HashMap<WindowId, HashSet<Key>>,
    shown: HashMap<WindowId, HashSet<Key>>,
    bytes: usize,
    budget: usize,
    running: usize,
    max_running: usize,
    decoded: u64,
    cancelled: u64,
    evicted: u64,
}

/// More than this many remembered sizes and they're forgotten (they're
/// read again when needed).
const MAX_INFOS: usize = 16 * 1024;

impl LoaderState {
    pub(crate) fn new(max_running: usize) -> Self {
        Self {
            entries: HashMap::default(),
            buckets: HashMap::default(),
            infos: HashMap::default(),
            next_seq: 0,
            tick: 0,
            frames: HashMap::default(),
            showing: HashMap::default(),
            shown: HashMap::default(),
            bytes: 0,
            budget: DEFAULT_IMAGE_BUDGET,
            running: 0,
            max_running: max_running.max(1),
            decoded: 0,
            cancelled: 0,
            evicted: 0,
        }
    }

    pub(crate) fn stats(&self) -> ImageLoaderStats {
        let mut stats = ImageLoaderStats {
            bytes: self.bytes,
            budget: self.budget,
            running: self.running,
            decoded: self.decoded,
            cancelled: self.cancelled,
            evicted: self.evicted,
            ..Default::default()
        };
        for entry in self.entries.values() {
            match entry {
                Entry::Pending { running: false, .. } => stats.queued += 1,
                Entry::Done { image: Ok(_), .. } => stats.images += 1,
                _ => {}
            }
        }
        stats
    }

    pub(crate) fn set_budget(&mut self, budget: usize) {
        self.budget = budget;
    }

    /// `bucket` for `source`, with what's known: a raster picture shown
    /// bigger than its own size is decoded at its own size, once.
    fn canonical(&self, source: u64, bucket: Bucket) -> Bucket {
        if let (Bucket::Fit { .. }, Some(info)) = (bucket, self.infos.get(&source))
            && !info.vector
            && bucket.target().scale_for(info) >= 1.
        {
            return Bucket::Original;
        }
        bucket
    }

    fn mark_shown(&mut self, key: Key, window: WindowId) {
        if let Some(Entry::Done { last_shown, .. }) = self.entries.get_mut(&key) {
            *last_shown = self.tick;
            self.showing.entry(window).or_default().insert(key);
        }
    }

    /// Asks for `source` decoded for `bucket`, on behalf of `requester`.
    /// Returns the picture if it's ready (or one close enough in size), and
    /// otherwise queues it, as the newest request, and returns `None`.
    pub(crate) fn request(
        &mut self,
        source: &LoadSource,
        bucket: Bucket,
        requester: Requester,
    ) -> Option<Result<Arc<RenderImage>, ImageCacheError>> {
        let source_key = source.key();
        let bucket = self.canonical(source_key, bucket);
        let key = Key {
            source: source_key,
            bucket,
        };

        if let Some(Entry::Done { image, .. }) = self.entries.get(&key) {
            let image = image.clone();
            self.mark_shown(key, requester.window);
            return Some(image);
        }

        // One already decoded at a close size will do, as will one at its
        // full size if that's what's wanted.
        let own = self.infos.get(&source_key).copied();
        let close = self.buckets.get(&source_key).and_then(|buckets| {
            buckets.iter().copied().find(|&other| {
                let Some(Entry::Done {
                    image: Ok(image), ..
                }) = self.entries.get(&Key {
                    source: source_key,
                    bucket: other,
                })
                else {
                    return false;
                };
                let size = image.size(0);
                let decoded = (size.width.0 as u32, size.height.0 as u32);
                let full_size =
                    own.is_some_and(|own| !own.vector && decoded == (own.width, own.height));
                (bucket == Bucket::Original && full_size)
                    || close_enough(decoded, bucket, full_size)
            })
        });
        if let Some(other) = close {
            let key = Key {
                source: source_key,
                bucket: other,
            };
            self.mark_shown(key, requester.window);
            if let Some(Entry::Done { image, .. }) = self.entries.get(&key) {
                return Some(image.clone());
            }
        }

        self.enqueue(key, source, requester);
        None
    }

    /// Asks for `source`'s size, for layout, queueing a probe if it isn't
    /// known.
    pub(crate) fn request_info(
        &mut self,
        source: &LoadSource,
        requester: Requester,
    ) -> Option<Result<ImageInfo, ImageCacheError>> {
        let source_key = source.key();
        if let Some(info) = self.infos.get(&source_key) {
            return Some(Ok(*info));
        }
        let key = Key {
            source: source_key,
            bucket: Bucket::Probe,
        };
        if let Some(Entry::Done {
            image: Err(error), ..
        }) = self.entries.get(&key)
        {
            let error = error.clone();
            self.mark_shown(key, requester.window);
            return Some(Err(error));
        }
        self.enqueue(key, source, requester);
        None
    }

    fn enqueue(&mut self, key: Key, source: &LoadSource, requester: Requester) {
        let frame = self.frames.get(&requester.window).copied().unwrap_or(0);
        let request = Request { requester, frame };
        self.next_seq += 1;
        let next_seq = self.next_seq;
        match self.entries.get_mut(&key) {
            Some(Entry::Pending {
                seq,
                running,
                requests,
                ..
            }) => {
                if !*running {
                    *seq = next_seq;
                }
                match requests.iter_mut().find(|other| {
                    other.requester.window == requester.window
                        && other.requester.view == requester.view
                }) {
                    Some(existing) => existing.frame = frame,
                    None => requests.push(request),
                }
            }
            Some(Entry::Done { .. }) => {}
            None => {
                self.entries.insert(
                    key,
                    Entry::Pending {
                        seq: next_seq,
                        running: false,
                        requests: SmallVec::from_elem(request, 1),
                        source: source.clone(),
                    },
                );
                self.buckets.entry(key.source).or_default().push(key.bucket);
            }
        }
    }

    /// A decoded picture of `source` at any size, for layout: the bucket
    /// asked for if it's ready, else the biggest. An error if the source
    /// failed to load.
    pub(crate) fn any_ready(
        &self,
        source: u64,
        prefer: Option<Bucket>,
    ) -> Option<Result<Arc<RenderImage>, ImageCacheError>> {
        self.best_done(source, prefer).map(|(_, image)| image)
    }

    /// The biggest decoded picture of `source`, to show while the size
    /// asked for decodes, marked as shown in `window`.
    pub(crate) fn stand_in(
        &mut self,
        source: u64,
        window: WindowId,
    ) -> Option<Result<Arc<RenderImage>, ImageCacheError>> {
        let (key, image) = self.best_done(source, None)?;
        self.mark_shown(key, window);
        Some(image)
    }

    fn best_done(
        &self,
        source: u64,
        prefer: Option<Bucket>,
    ) -> Option<(Key, Result<Arc<RenderImage>, ImageCacheError>)> {
        let buckets = self.buckets.get(&source)?;
        let done = |bucket: Bucket| match self.entries.get(&Key { source, bucket }) {
            Some(Entry::Done { image, .. }) => Some((Key { source, bucket }, image.clone())),
            _ => None,
        };
        if let Some(found) = prefer.and_then(|bucket| done(self.canonical(source, bucket))) {
            return Some(found);
        }
        let mut best: Option<(Key, Result<Arc<RenderImage>, ImageCacheError>)> = None;
        for &bucket in buckets {
            match done(bucket) {
                Some((key, Ok(image))) => {
                    let bigger = match &best {
                        Some((_, Ok(current))) => image.byte_size() > current.byte_size(),
                        _ => true,
                    };
                    if bigger {
                        best = Some((key, Ok(image)));
                    }
                }
                Some((key, Err(error))) if best.is_none() => best = Some((key, Err(error))),
                _ => {}
            }
        }
        best
    }

    pub(crate) fn has_queued(&self) -> bool {
        self.entries
            .values()
            .any(|entry| matches!(entry, Entry::Pending { running: false, .. }))
    }

    /// The newest queued request, now marked as running.
    pub(crate) fn next_job(&mut self) -> Option<Job> {
        let (key, _) = self
            .entries
            .iter()
            .filter_map(|(key, entry)| match entry {
                Entry::Pending {
                    seq,
                    running: false,
                    ..
                } => Some((*key, *seq)),
                _ => None,
            })
            .max_by_key(|(_, seq)| *seq)?;
        let Some(Entry::Pending {
            running, source, ..
        }) = self.entries.get_mut(&key)
        else {
            unreachable!("just found");
        };
        *running = true;
        Some(Job {
            key,
            source: source.clone(),
        })
    }

    /// The windows waiting for a job.
    fn waiting(&self, job: &Job) -> SmallVec<[WindowId; 1]> {
        let mut windows = SmallVec::new();
        if let Some(Entry::Pending { requests, .. }) = self.entries.get(&job.key) {
            for request in requests {
                if !windows.contains(&request.requester.window) {
                    windows.push(request.requester.window);
                }
            }
        }
        windows
    }

    /// Whether what a job made is kept, and not forgotten as it ran.
    fn keeps(&self, job: &Job) -> bool {
        matches!(self.entries.get(&job.key), Some(Entry::Done { .. }))
    }

    /// Stores what a job produced; returns the views waiting for it.
    pub(crate) fn finish(&mut self, job: &Job, outcome: Outcome) -> SmallVec<[EntityId; 2]> {
        let key = job.key;
        let Some(Entry::Pending { requests, .. }) = self.entries.remove(&key) else {
            // Removed while it ran (`remove_source`): drop what it made.
            return SmallVec::new();
        };
        let mut views: SmallVec<[EntityId; 2]> = SmallVec::new();
        for request in &requests {
            if !views.contains(&request.requester.view) {
                views.push(request.requester.view);
            }
        }

        let image = match outcome {
            Outcome::Info(Ok(info)) => {
                self.remember(key.source, info);
                self.forget_bucket(key);
                return views;
            }
            Outcome::Info(Err(error)) => Err(error),
            Outcome::Image(Ok((image, info))) => {
                self.remember(key.source, info);
                self.decoded += 1;
                Ok(image)
            }
            Outcome::Image(Err(error)) => Err(error),
        };
        let bytes = image.as_ref().map_or(0, |image| image.byte_size());
        self.bytes += bytes;
        self.entries.insert(
            key,
            Entry::Done {
                image,
                bytes,
                last_shown: self.tick,
            },
        );
        views
    }

    fn remember(&mut self, source: u64, info: ImageInfo) {
        if self.infos.len() >= MAX_INFOS {
            self.infos.clear();
        }
        self.infos.insert(source, info);
    }

    fn forget_bucket(&mut self, key: Key) {
        if let Some(buckets) = self.buckets.get_mut(&key.source) {
            buckets.retain(|bucket| *bucket != key.bucket);
            if buckets.is_empty() {
                self.buckets.remove(&key.source);
            }
        }
    }

    fn remove(&mut self, key: Key) -> Option<Arc<RenderImage>> {
        let entry = self.entries.remove(&key)?;
        self.forget_bucket(key);
        match entry {
            Entry::Done { image, bytes, .. } => {
                self.bytes -= bytes;
                image.ok()
            }
            // A running job finds nothing to finish and drops its result.
            Entry::Pending { .. } => None,
        }
    }

    /// Forgets everything about a source (its file changed, say); returns
    /// the pictures to drop from the windows' atlases.
    pub(crate) fn remove_source(&mut self, source: u64) -> Vec<Arc<RenderImage>> {
        self.infos.remove(&source);
        let buckets = self.buckets.get(&source).cloned().unwrap_or_default();
        buckets
            .into_iter()
            .filter_map(|bucket| self.remove(Key { source, bucket }))
            .collect()
    }

    /// Called when `window` has drawn a frame. Cancels the queued requests
    /// it didn't repeat in that frame (their pictures left the screen),
    /// forgets failures nobody asked for, and evicts the least recently
    /// shown pictures over the budget. Returns the evicted pictures, to drop
    /// from the windows' atlases.
    pub(crate) fn end_frame(&mut self, window: WindowId) -> Vec<Arc<RenderImage>> {
        let frame = self.frames.get(&window).copied().unwrap_or(0);
        let mut cancelled = Vec::new();
        for (key, entry) in &mut self.entries {
            if let Entry::Pending {
                running: false,
                requests,
                ..
            } = entry
            {
                requests
                    .retain(|request| request.requester.window != window || request.frame >= frame);
                if requests.is_empty() {
                    cancelled.push(*key);
                }
            }
        }
        self.cancelled += cancelled.len() as u64;
        for key in cancelled {
            self.remove(key);
        }

        let showing = self.showing.remove(&window).unwrap_or_default();
        self.shown.insert(window, showing);
        self.frames.insert(window, frame + 1);

        // Failures are kept only while they're shown (as a fallback), so a
        // picture that failed is tried again when it next comes into view.
        let tick = self.tick;
        let stale_failures: Vec<Key> = self
            .entries
            .iter()
            .filter_map(|(key, entry)| match entry {
                Entry::Done {
                    image: Err(_),
                    last_shown,
                    ..
                } if *last_shown < tick => Some(*key),
                _ => None,
            })
            .collect();
        for key in stale_failures {
            self.remove(key);
        }

        let evicted = self.evict();
        self.tick += 1;
        evicted
    }

    /// Forgets a closed window: its frame count, what it was showing (so
    /// its pictures can be evicted like any others) and its requests still
    /// waiting for a decoder, which are cancelled if nobody else asked.
    /// Returns the pictures evicted now they're no longer protected.
    pub(crate) fn forget_window(&mut self, window: WindowId) -> Vec<Arc<RenderImage>> {
        self.frames.remove(&window);
        self.showing.remove(&window);
        self.shown.remove(&window);
        let mut cancelled = Vec::new();
        for (key, entry) in &mut self.entries {
            if let Entry::Pending {
                running, requests, ..
            } = entry
            {
                requests.retain(|request| request.requester.window != window);
                if requests.is_empty() && !*running {
                    cancelled.push(*key);
                }
            }
        }
        self.cancelled += cancelled.len() as u64;
        for key in cancelled {
            self.remove(key);
        }
        self.evict()
    }

    /// The windows the loader keeps anything for.
    fn windows(&self) -> HashSet<WindowId> {
        let requesting = self.entries.values().flat_map(|entry| match entry {
            Entry::Pending { requests, .. } => requests
                .iter()
                .map(|request| request.requester.window)
                .collect::<SmallVec<[_; 1]>>(),
            Entry::Done { .. } => SmallVec::new(),
        });
        self.frames
            .keys()
            .chain(self.showing.keys())
            .chain(self.shown.keys())
            .copied()
            .chain(requesting)
            .collect()
    }

    fn protected(&self, key: &Key) -> bool {
        self.shown.values().any(|keys| keys.contains(key))
            || self.showing.values().any(|keys| keys.contains(key))
    }

    fn evict(&mut self) -> Vec<Arc<RenderImage>> {
        if self.bytes <= self.budget {
            return Vec::new();
        }
        let mut candidates: Vec<(u64, Key)> = self
            .entries
            .iter()
            .filter_map(|(key, entry)| match entry {
                Entry::Done {
                    image: Ok(_),
                    last_shown,
                    ..
                } if !self.protected(key) => Some((*last_shown, *key)),
                _ => None,
            })
            .collect();
        candidates.sort_unstable_by_key(|(last_shown, _)| *last_shown);
        let mut evicted = Vec::new();
        for (_, key) in candidates {
            if self.bytes <= self.budget {
                break;
            }
            if let Some(image) = self.remove(key) {
                self.evicted += 1;
                evicted.push(image);
            }
        }
        evicted
    }

    /// Takes a decoder slot if one is free and there's work for it.
    pub(crate) fn claim_worker(&mut self) -> bool {
        if self.running < self.max_running && self.has_queued() {
            self.running += 1;
            true
        } else {
            false
        }
    }

    /// The next job for a decoder, or `None` and its slot given back.
    pub(crate) fn next_job_or_release(&mut self) -> Option<Job> {
        let job = self.next_job();
        if job.is_none() {
            self.running -= 1;
        }
        job
    }
}

/// The atlases of the windows that asked for pictures.
type Atlases = Arc<Mutex<HashMap<WindowId, Weak<dyn PlatformAtlas>>>>;

/// A picture put in the atlases of the windows waiting for it by the decoder
/// that made it, so that the frame it's first shown in only draws it. Making
/// room on the GPU takes the driver milliseconds.
struct Prepared {
    key: AtlasKey,
    atlases: SmallVec<[Arc<dyn PlatformAtlas>; 1]>,
}

impl Prepared {
    fn new(outcome: &Outcome, windows: &[WindowId], atlases: &Atlases) -> Option<Self> {
        let Outcome::Image(Ok((image, _))) = outcome else {
            return None;
        };
        let (key, bytes) = only_tile(image)?;
        let atlases: SmallVec<[Arc<dyn PlatformAtlas>; 1]> = {
            let atlases = atlases.lock();
            let each = windows.iter().filter_map(|window| atlases.get(window));
            each.filter_map(Weak::upgrade).collect()
        };
        for atlas in &atlases {
            atlas.prepare(&key, image.size(0), bytes);
        }
        Some(Self { key, atlases })
    }

    /// Takes it out again: nobody has the picture to.
    fn forget(self) {
        for atlas in self.atlases {
            atlas.remove(&self.key);
        }
    }
}

/// A paint request replayed when a cached subtree skips its image elements.
#[derive(Clone)]
pub(crate) struct FrameImage(LoadSource, Bucket, Requester);

/// The app's image loader.
pub(crate) struct ImageLoader {
    state: Arc<Mutex<LoaderState>>,
    atlases: Atlases,
    assets: Arc<dyn AssetSource>,
    executor: BackgroundExecutor,
    woken: async_channel::Sender<SmallVec<[EntityId; 2]>>,
    /// Forgets each window as it closes (`LoaderState::forget_window`).
    _window_closed: crate::Subscription,
    _waker: Task<()>,
}

impl Global for ImageLoader {}

impl ImageLoader {
    /// The app's loader, made on first use.
    pub(crate) fn global(cx: &mut App) -> &ImageLoader {
        if !cx.has_global::<ImageLoader>() {
            let (woken, wake) = async_channel::unbounded::<SmallVec<[EntityId; 2]>>();
            let waker = cx.spawn(async move |cx| {
                while let Ok(views) = wake.recv().await {
                    let woke = cx.update(|cx| {
                        for view in views {
                            cx.notify(view);
                        }
                    });
                    if woke.is_err() {
                        break;
                    }
                }
            });
            // As many as there are sandboxed workers to decode in; in-process,
            // leave a core for the rest of the app's background work.
            let decoders = super::sandbox::concurrency().unwrap_or_else(|| {
                cx.background_executor()
                    .num_cpus()
                    .saturating_sub(1)
                    .clamp(1, 8)
            });
            let window_closed = cx.on_window_closed(|cx| {
                let Some(loader) = cx.try_global::<ImageLoader>() else {
                    return;
                };
                let open: HashSet<WindowId> = cx
                    .windows()
                    .iter()
                    .map(|window| window.window_id())
                    .collect();
                let mut evicted = Vec::new();
                loader
                    .atlases
                    .lock()
                    .retain(|window, _| open.contains(window));
                {
                    let mut state = loader.state();
                    for window in state.windows() {
                        if !open.contains(&window) {
                            evicted.extend(state.forget_window(window));
                        }
                    }
                }
                for image in evicted {
                    cx.drop_image(image, None);
                }
            });
            let loader = ImageLoader {
                _window_closed: window_closed,
                state: Arc::new(Mutex::new(LoaderState::new(decoders))),
                atlases: Atlases::default(),
                assets: cx.asset_source().clone(),
                executor: cx.background_executor().clone(),
                woken,
                _waker: waker,
            };
            cx.set_global(loader);
        }
        cx.global::<ImageLoader>()
    }

    pub(crate) fn state(&self) -> parking_lot::MutexGuard<'_, LoaderState> {
        self.state.lock()
    }

    /// Starts decoders for queued work, up to the pool's size. Each decodes
    /// jobs, newest first, until none are left.
    pub(crate) fn pump(&self) {
        while self.state.lock().claim_worker() {
            let state = self.state.clone();
            let atlases = self.atlases.clone();
            let assets = self.assets.clone();
            let woken = self.woken.clone();
            self.executor
                .spawn(async move {
                    loop {
                        // Not `while let`: that would hold the lock through
                        // the decode and deadlock on `finish`.
                        let job = state.lock().next_job_or_release();
                        let Some(job) = job else { break };
                        let outcome = job.run_safely(assets.as_ref());
                        let windows = state.lock().waiting(&job);
                        let prepared = Prepared::new(&outcome, &windows, &atlases);
                        let (views, kept) = {
                            let mut state = state.lock();
                            (state.finish(&job, outcome), state.keeps(&job))
                        };
                        if let Some(prepared) = prepared.filter(|_| !kept) {
                            prepared.forget();
                        }
                        if !views.is_empty() {
                            woken.try_send(views).ok();
                        }
                    }
                })
                .detach();
        }
    }

    /// Asks for a picture for the view being drawn; see
    /// [`LoaderState::request`].
    pub(crate) fn request(
        source: &LoadSource,
        bucket: Bucket,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Result<Arc<RenderImage>, ImageCacheError>> {
        let requester = requester(window);
        window.next_frame.images.push(FrameImage(source.clone(), bucket, requester));
        let loader = Self::global(cx);
        let found = loader.state().request(source, bucket, requester);
        if found.is_none() {
            loader
                .atlases
                .lock()
                .entry(requester.window)
                .or_insert_with(|| Arc::downgrade(&window.sprite_atlas));
            loader.pump();
        }
        found
    }

    /// Asks for a picture's size for the view being laid out; see
    /// [`LoaderState::request_info`].
    pub(crate) fn request_info(
        source: &LoadSource,
        window: &Window,
        cx: &mut App,
    ) -> Option<Result<ImageInfo, ImageCacheError>> {
        let requester = requester(window);
        let loader = Self::global(cx);
        let found = loader.state().request_info(source, requester);
        if found.is_none() {
            loader.pump();
        }
        found
    }

    /// A decoded picture of `source` at any size; see
    /// [`LoaderState::any_ready`].
    pub(crate) fn any_ready(
        source: &LoadSource,
        cx: &mut App,
    ) -> Option<Result<Arc<RenderImage>, ImageCacheError>> {
        Self::global(cx).state().any_ready(source.key(), None)
    }

    /// A picture of `source` to show while the right size decodes; see
    /// [`LoaderState::stand_in`].
    pub(crate) fn stand_in(
        source: &LoadSource,
        window: &Window,
        cx: &mut App,
    ) -> Option<Result<Arc<RenderImage>, ImageCacheError>> {
        let window = window.window_handle().window_id();
        Self::global(cx).state().stand_in(source.key(), window)
    }

    pub(crate) fn replay(images: &[FrameImage], cx: &mut App) {
        if images.is_empty() {
            return;
        }
        let loader = Self::global(cx);
        let mut state = loader.state();
        let mut pending = false;
        for FrameImage(source, bucket, requester) in images {
            if state.request(source, *bucket, *requester).is_none() {
                let _ = state.stand_in(source.key(), requester.window);
                pending = true;
            }
        }
        drop(state);
        if pending {
            loader.pump();
        }
    }

    /// Called at the end of each window's frame.
    pub(crate) fn end_frame(window: &mut Window, cx: &mut App) {
        let Some(loader) = cx.try_global::<ImageLoader>() else {
            return;
        };
        let evicted = loader.state().end_frame(window.window_handle().window_id());
        for image in evicted {
            cx.drop_image(image, Some(window));
        }
    }

    /// Forgets `source`, so it's read again next time it's shown.
    pub(crate) fn remove(source: &LoadSource, cx: &mut App) {
        let Some(loader) = cx.try_global::<ImageLoader>() else {
            return;
        };
        let removed = loader.state().remove_source(source.key());
        for image in removed {
            cx.drop_image(image, None);
        }
    }
}

fn requester(window: &Window) -> Requester {
    Requester {
        window: window.window_handle().window_id(),
        view: window.current_view(),
    }
}

impl App {
    /// Numbers about the image loader: what's cached, queued and decoded.
    pub fn image_loader_stats(&mut self) -> ImageLoaderStats {
        ImageLoader::global(self).state().stats()
    }

    /// Sets how many bytes of decoded pictures the image loader keeps
    /// (256 MiB by default). Pictures on screen are kept even over it.
    pub fn set_image_memory_budget(&mut self, bytes: usize) {
        ImageLoader::global(self).state().set_budget(bytes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Frame, RgbaImage};
    use std::path::Path;

    fn window(n: u64) -> WindowId {
        WindowId::from(n)
    }

    /// A file is probed from its start, read further only while what was
    /// read isn't enough, and whole at most.
    #[test]
    fn a_file_is_probed_from_its_start() {
        let path = std::env::temp_dir().join(format!("skaera-probe-{}", std::process::id()));
        std::fs::write(&path, vec![0u8; 300 * 1024]).unwrap();
        let info = ImageInfo {
            width: 1,
            height: 1,
            vector: false,
        };
        let reads = std::cell::RefCell::new(Vec::new());
        let needing = |needed: usize| {
            let reads = &reads;
            move |bytes: &[u8]| {
                reads.borrow_mut().push(bytes.len());
                if bytes.len() >= needed {
                    Ok(info)
                } else {
                    Err(ImageCacheError::Asset("short".into()))
                }
            }
        };
        assert!(probe_file(&path, needing(10)).is_ok());
        assert_eq!(reads.take(), [PROBE_PREFIX]);
        assert!(probe_file(&path, needing(100_000)).is_ok());
        assert_eq!(reads.take(), [PROBE_PREFIX, 4 * PROBE_PREFIX]);
        assert!(probe_file(&path, needing(usize::MAX)).is_err());
        assert_eq!(reads.take(), [PROBE_PREFIX, 4 * PROBE_PREFIX, 300 * 1024]);
        std::fs::remove_file(&path).unwrap();
    }

    fn view(n: u64) -> EntityId {
        EntityId::from(n)
    }

    fn requester(w: u64, v: u64) -> Requester {
        Requester {
            window: window(w),
            view: view(v),
        }
    }

    fn source(name: &str) -> LoadSource {
        LoadSource::Resource(Resource::Path(Arc::from(Path::new(name))))
    }

    fn picture(width: u32, height: u32) -> Arc<RenderImage> {
        Arc::new(RenderImage::new([Frame::new(RgbaImage::new(
            width, height,
        ))]))
    }

    fn decoded(width: u32, height: u32, own: (u32, u32)) -> Outcome {
        Outcome::Image(Ok((
            picture(width, height),
            ImageInfo {
                width: own.0,
                height: own.1,
                vector: false,
            },
        )))
    }

    /// Runs every queued job with `make` standing in for the decoder.
    fn run_all(state: &mut LoaderState, mut make: impl FnMut(&Job) -> Outcome) -> usize {
        let mut ran = 0;
        while let Some(job) = state.next_job() {
            let outcome = make(&job);
            state.finish(&job, outcome);
            ran += 1;
        }
        ran
    }

    #[test]
    fn buckets_round_up_in_small_steps() {
        assert_eq!(bucket_dimension(1.), 16);
        assert_eq!(bucket_dimension(50.), 64);
        assert_eq!(bucket_dimension(64.), 64);
        assert_eq!(bucket_dimension(65.), 80);
        assert_eq!(bucket_dimension(129.), 144);
        assert_eq!(bucket_dimension(300.), 320);
        assert_eq!(bucket_dimension(320.), 320);
        assert_eq!(bucket_dimension(1000.), 1024);
        assert_eq!(bucket_dimension(1921.), 2048);
        // Never more than an eighth over, past the first steps.
        for pixels in 128..5000 {
            let bucket = bucket_dimension(pixels as f32);
            assert!(bucket >= pixels && bucket as f32 <= pixels as f32 * 1.125 + 1.);
        }
    }

    #[test]
    fn nearby_sizes_share_a_bucket_and_far_ones_do_not() {
        assert_eq!(
            Bucket::for_box(300., 450., true),
            Bucket::for_box(310., 460., true)
        );
        assert_ne!(
            Bucket::for_box(300., 450., true),
            Bucket::for_box(600., 900., true)
        );
        assert_ne!(
            Bucket::for_box(300., 450., true),
            Bucket::for_box(300., 450., false)
        );
    }

    #[test]
    fn a_decoded_picture_is_reused_for_a_close_size() {
        let mut state = LoaderState::new(2);
        let cover = source("cover.png");
        let small = Bucket::for_box(300., 450., true);
        assert!(state.request(&cover, small, requester(1, 1)).is_none());
        run_all(&mut state, |_| decoded(320, 480, (1200, 1800)));
        // The same box, and one lifted by 5% on hover: no new decode.
        assert!(state.request(&cover, small, requester(1, 1)).is_some());
        let lifted = Bucket::for_box(315., 473., true);
        assert!(state.request(&cover, lifted, requester(1, 1)).is_some());
        // Twice the size: decoded again.
        let big = Bucket::for_box(600., 900., true);
        assert!(state.request(&cover, big, requester(1, 1)).is_none());
        assert_eq!(state.stats().queued, 1);
    }

    #[test]
    fn rasters_shown_bigger_than_their_size_decode_once_at_their_size() {
        let mut state = LoaderState::new(2);
        let icon = source("icon.png");
        assert!(
            state
                .request(&icon, Bucket::for_box(64., 64., false), requester(1, 1))
                .is_none()
        );
        run_all(&mut state, |_| decoded(32, 32, (32, 32)));
        // Now its size is known: any bigger box maps to its own size.
        assert_eq!(
            state.canonical(icon.key(), Bucket::for_box(256., 256., false)),
            Bucket::Original
        );
        // The first decode (at its own size, as it's smaller than the box)
        // is shown for a bigger box rather than decoding the same again.
        assert!(
            state
                .request(&icon, Bucket::for_box(70., 70., false), requester(1, 1))
                .is_some()
        );
    }

    #[test]
    fn newest_requests_decode_first() {
        let mut state = LoaderState::new(1);
        for name in ["a", "b", "c"] {
            state.request(&source(name), Bucket::Original, requester(1, 1));
        }
        // "a" asked for again: it's now the newest.
        state.request(&source("a"), Bucket::Original, requester(1, 1));
        let order: Vec<u64> = std::iter::from_fn(|| state.next_job())
            .map(|job| job.key.source)
            .collect();
        assert_eq!(
            order,
            [source("a").key(), source("c").key(), source("b").key()]
        );
    }

    #[test]
    fn pictures_that_leave_the_screen_are_cancelled_before_decoding() {
        let mut state = LoaderState::new(1);
        let w = 1;
        // Frame 0: three covers on screen.
        for name in ["a", "b", "c"] {
            state.request(&source(name), Bucket::Original, requester(w, 1));
        }
        state.end_frame(window(w));
        assert_eq!(state.stats().queued, 3);
        // Frame 1: scrolled; only "c" and a new "d" are on screen.
        for name in ["c", "d"] {
            state.request(&source(name), Bucket::Original, requester(w, 1));
        }
        state.end_frame(window(w));
        let stats = state.stats();
        assert_eq!((stats.queued, stats.cancelled), (2, 2));
        let left: HashSet<u64> = std::iter::from_fn(|| state.next_job())
            .map(|job| job.key.source)
            .collect();
        assert_eq!(
            left,
            HashSet::from_iter([source("c").key(), source("d").key()])
        );
    }

    #[test]
    fn running_jobs_are_not_cancelled_and_another_windows_requests_count() {
        let mut state = LoaderState::new(1);
        state.request(&source("a"), Bucket::Original, requester(1, 1));
        state.request(&source("b"), Bucket::Original, requester(1, 1));
        state.request(&source("b"), Bucket::Original, requester(2, 2));
        let job = state.next_job().unwrap();
        assert_eq!(job.key.source, source("b").key());
        // Window 1 draws two frames without them: "a" is cancelled; "b" is
        // running, and window 2 still wants it anyway.
        state.end_frame(window(1));
        state.end_frame(window(1));
        assert_eq!(state.stats().cancelled, 1);
        let views = state.finish(&job, decoded(10, 10, (10, 10)));
        assert_eq!(views.as_slice(), [view(1), view(2)]);
        assert!(state.next_job().is_none());
    }

    #[test]
    fn the_least_recently_shown_are_evicted_over_the_budget() {
        let mut state = LoaderState::new(1);
        let w = 1;
        let shown = |state: &mut LoaderState, name: &str| {
            state
                .request(&source(name), Bucket::Original, requester(w, 1))
                .is_some()
        };
        // Each picture is 100 × 100 × 4 = 40,000 bytes; room for two.
        state.set_budget(80_000);
        // Frame 0: "a" and "b" decoded and shown.
        for name in ["a", "b"] {
            state.request(&source(name), Bucket::Original, requester(w, 1));
        }
        run_all(&mut state, |_| decoded(100, 100, (100, 100)));
        assert!(shown(&mut state, "a") && shown(&mut state, "b"));
        assert!(state.end_frame(window(w)).is_empty());
        // Frame 1: only "b" is shown, and "c" comes into view.
        assert!(shown(&mut state, "b") && !shown(&mut state, "c"));
        assert!(state.end_frame(window(w)).is_empty());
        run_all(&mut state, |_| decoded(100, 100, (100, 100)));
        // Frame 2: "b" and "c" shown; over the budget, "a" goes.
        assert!(shown(&mut state, "b") && shown(&mut state, "c"));
        assert_eq!(state.end_frame(window(w)).len(), 1);
        let stats = state.stats();
        assert_eq!((stats.images, stats.bytes, stats.evicted), (2, 80_000, 1));
        assert!(state.any_ready(source("a").key(), None).is_none());
        assert!(state.any_ready(source("b").key(), None).is_some());
        assert!(state.any_ready(source("c").key(), None).is_some());
    }

    #[test]
    fn pictures_on_screen_are_kept_even_over_the_budget() {
        let mut state = LoaderState::new(1);
        state.set_budget(10);
        state.request(&source("a"), Bucket::Original, requester(1, 1));
        run_all(&mut state, |_| decoded(100, 100, (100, 100)));
        assert!(
            state
                .request(&source("a"), Bucket::Original, requester(1, 1))
                .is_some()
        );
        assert!(state.end_frame(window(1)).is_empty());
        assert_eq!(state.stats().images, 1);
        // Off screen for a frame: now it goes.
        assert_eq!(state.end_frame(window(1)).len(), 1);
        assert_eq!(state.stats().images, 0);
    }

    /// A closed window's pictures stop being protected (and go, over the
    /// budget), and its requests waiting for a decoder are cancelled.
    #[test]
    fn a_closed_window_is_forgotten() {
        let mut state = LoaderState::new(1);
        state.set_budget(10);
        state.request(&source("a"), Bucket::Original, requester(1, 1));
        run_all(&mut state, |_| decoded(100, 100, (100, 100)));
        state.request(&source("a"), Bucket::Original, requester(1, 1));
        state.end_frame(window(1));
        state.request(&source("b"), Bucket::Original, requester(1, 1));
        state.request(&source("b"), Bucket::Original, requester(2, 2));
        state.request(&source("c"), Bucket::Original, requester(1, 1));
        assert_eq!(state.stats().images, 1);
        assert_eq!(state.stats().queued, 2);
        assert_eq!(state.forget_window(window(1)).len(), 1);
        assert_eq!(state.stats().images, 0);
        // "b" is still wanted by the other window.
        assert_eq!(state.stats().queued, 1);
        assert!(!state.windows().contains(&window(1)));
        assert!(state.windows().contains(&window(2)));
    }

    #[test]
    fn failures_are_retried_once_they_have_left_the_screen() {
        let mut state = LoaderState::new(1);
        let missing = source("missing.png");
        state.request(&missing, Bucket::Original, requester(1, 1));
        run_all(&mut state, |_| {
            Outcome::Image(Err(ImageCacheError::Asset("not found".into())))
        });
        assert!(matches!(
            state.request(&missing, Bucket::Original, requester(1, 1)),
            Some(Err(_))
        ));
        state.end_frame(window(1));
        // Still shown as failed while it's on screen.
        assert!(matches!(
            state.request(&missing, Bucket::Original, requester(1, 1)),
            Some(Err(_))
        ));
        state.end_frame(window(1));
        state.end_frame(window(1));
        // Gone from the screen for a frame: asked again, it's queued.
        assert!(
            state
                .request(&missing, Bucket::Original, requester(1, 1))
                .is_none()
        );
    }

    #[test]
    fn probes_remember_the_size_for_layout() {
        let mut state = LoaderState::new(1);
        let photo = source("photo.jpg");
        assert!(state.request_info(&photo, requester(1, 1)).is_none());
        run_all(&mut state, |_| {
            Outcome::Info(Ok(ImageInfo {
                width: 4000,
                height: 3000,
                vector: false,
            }))
        });
        assert_eq!(
            state
                .request_info(&photo, requester(1, 1))
                .unwrap()
                .unwrap()
                .width,
            4000
        );
        assert_eq!(state.stats().images, 0);
    }

    #[test]
    fn removing_a_source_forgets_it() {
        let mut state = LoaderState::new(1);
        let cover = source("cover.png");
        state.request(&cover, Bucket::Original, requester(1, 1));
        run_all(&mut state, |_| decoded(10, 10, (10, 10)));
        assert_eq!(state.remove_source(cover.key()).len(), 1);
        assert_eq!(state.stats().bytes, 0);
        assert!(
            state
                .request(&cover, Bucket::Original, requester(1, 1))
                .is_none()
        );
    }

    mod with_an_app {
        use crate::{
            self as skaera, Context, IntoElement, ObjectFit, ParentElement, Pixels, Render, Styled,
            StyledImage, TestAppContext, Window, div, img, px,
        };
        use image::{Rgba, RgbaImage};
        use std::path::PathBuf;

        /// A 1000 × 500 PNG in a fresh folder.
        fn big_png(name: &str) -> PathBuf {
            let folder =
                std::env::temp_dir().join(format!("skaera-images-{}-{name}", std::process::id()));
            std::fs::create_dir_all(&folder).unwrap();
            let path = folder.join("big.png");
            RgbaImage::from_pixel(1000, 500, Rgba([200, 30, 30, 255]))
                .save(&path)
                .unwrap();
            path
        }

        struct Picture {
            path: PathBuf,
            /// Its width, or `None` to lay it out at its own size.
            width: Option<Pixels>,
        }

        impl Render for Picture {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let picture = img(self.path.clone()).object_fit(ObjectFit::Cover);
                let picture = match self.width {
                    Some(width) => picture.w(width).h(width / 2.),
                    None => picture,
                };
                div().size_full().child(picture)
            }
        }

        #[skaera::test]
        fn cached_views_keep_visible_pictures_even_over_budget(cx: &mut TestAppContext) {
            use crate::{AnyView, AppContext, Entity, StyleRefinement};
            struct Page(Option<Entity<Picture>>);
            impl Render for Page {
                fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                    let mut style = StyleRefinement::default();
                    style.size.width = Some(px(100.).into());
                    style.size.height = Some(px(100.).into());
                    div().size_full().children(self.0.clone().map(|v| AnyView::from(v).cached(style)))
                }
            }
            let path = big_png("cached");
            let (page, cx) = cx.add_window_view(|_, cx| {
                Page(Some(cx.new(|_| Picture { path: path.clone(), width: Some(px(100.)) })))
            });
            cx.run_until_parked();
            cx.update(|_, cx| cx.set_image_memory_budget(1));
            for _ in 0..3 {
                page.update(cx, |_, cx| cx.notify());
                cx.run_until_parked();
                let stats = cx.update(|_, cx| cx.image_loader_stats());
                assert_eq!((stats.images, stats.decoded), (1, 1));
            }
            page.update(cx, |page, cx| {
                page.0 = None;
                cx.notify();
            });
            cx.run_until_parked();
            assert_eq!(cx.update(|_, cx| cx.image_loader_stats()).images, 0);
            std::fs::remove_dir_all(path.parent().unwrap()).ok();
        }

        #[skaera::test]
        fn paths_decode_at_the_size_they_are_drawn(cx: &mut TestAppContext) {
            let path = big_png("drawn");
            let (view, cx) = cx.add_window_view(|_, _| Picture {
                path: path.clone(),
                width: Some(px(100.)),
            });
            cx.run_until_parked();
            let (stats, scale) =
                cx.update(|window, cx| (cx.image_loader_stats(), window.scale_factor()));
            assert_eq!((stats.decoded, stats.images, stats.queued), (1, 1, 0));
            // 100 × 50 points at the window's scale, rounded up to a bucket
            // and covered: far smaller than the 2 MB the whole picture takes.
            let height = super::bucket_dimension(50. * scale) as usize;
            assert!(stats.bytes <= 2 * height * height * 4, "{stats:?}");

            // Drawn four times bigger: decoded again, at that size.
            view.update(cx, |view, cx| {
                view.width = Some(px(400.));
                cx.notify();
            });
            cx.run_until_parked();
            let stats = cx.update(|_, cx| cx.image_loader_stats());
            assert_eq!((stats.decoded, stats.images), (2, 2));

            // Back to the first size: shown from the cache, nothing decoded.
            view.update(cx, |view, cx| {
                view.width = Some(px(100.));
                cx.notify();
            });
            cx.run_until_parked();
            assert_eq!(cx.update(|_, cx| cx.image_loader_stats()).decoded, 2);
            std::fs::remove_dir_all(path.parent().unwrap()).ok();
        }

        /// A square box covered by a picture twice as wide as it's high.
        struct Covered(PathBuf);

        impl Render for Covered {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let picture = img(self.0.clone()).object_fit(ObjectFit::Cover);
                div()
                    .size_full()
                    .child(picture.size(px(100.)).rounded(px(10.)))
            }
        }

        #[skaera::test]
        fn one_that_covers_its_box_is_cropped_to_it(cx: &mut TestAppContext) {
            let path = big_png("covers");
            let (_, cx) = cx.add_window_view(|_, _| Covered(path.clone()));
            cx.run_until_parked();
            cx.update(|window, _| {
                let scale = window.scale_factor();
                let sprite = &window.rendered_scene().polychrome_sprites()[0];
                assert_eq!(sprite.bounds.size.width.0, 200. * scale);
                let mask = &sprite.content_mask;
                assert_eq!(mask.bounds.size.width.0, 100. * scale);
                assert_eq!(mask.corner_radii.top_left.0, 10. * scale);
                assert_eq!(sprite.corner_radii.top_left.0, 0.);
            });
            std::fs::remove_dir_all(path.parent().unwrap()).ok();
        }

        #[skaera::test]
        fn pictures_without_a_size_lay_out_at_their_own(cx: &mut TestAppContext) {
            let path = big_png("own");
            let (_, cx) = cx.add_window_view(|_, _| Picture {
                path: path.clone(),
                width: None,
            });
            cx.run_until_parked();
            let stats = cx.update(|_, cx| cx.image_loader_stats());
            // Its size was read first, then it decoded at its own size (or
            // what the window shows of it).
            assert_eq!(stats.decoded, 1, "{stats:?}");
            assert_eq!(stats.queued, 0);
            std::fs::remove_dir_all(path.parent().unwrap()).ok();
        }
    }

    /// What a decoder made is in the atlas of the window that asked, before
    /// any frame of it, and out again when nobody has the picture to drop it.
    #[test]
    fn a_picture_is_in_its_windows_atlas_once_decoded() {
        #[derive(Default)]
        struct Holds(Mutex<HashSet<AtlasKey>>);
        impl PlatformAtlas for Holds {
            fn get_or_insert_with<'a>(
                &self,
                key: &AtlasKey,
                build: &mut dyn FnMut() -> anyhow::Result<
                    Option<(crate::Size<crate::DevicePixels>, Cow<'a, [u8]>)>,
                >,
            ) -> anyhow::Result<Option<crate::AtlasTile>> {
                build()?;
                self.0.lock().insert(key.clone());
                Ok(None)
            }
            fn remove(&self, key: &AtlasKey) {
                self.0.lock().remove(key);
            }
        }

        let made = |frames: usize| {
            let frame = || Frame::new(RgbaImage::new(2, 2));
            let image = RenderImage::new((0..frames).map(|_| frame()).collect::<Vec<_>>());
            let info = ImageInfo {
                width: 2,
                height: 2,
                vector: false,
            };
            Outcome::Image(Ok((Arc::new(image), info)))
        };
        let (asked, other) = (Arc::new(Holds::default()), Arc::new(Holds::default()));
        let atlases = Atlases::default();
        for (at, atlas) in [(1, &asked), (2, &other)] {
            let atlas: Arc<dyn PlatformAtlas> = atlas.clone();
            atlases.lock().insert(window(at), Arc::downgrade(&atlas));
        }

        let prepared = Prepared::new(&made(1), &[window(1)], &atlases).unwrap();
        assert_eq!(asked.0.lock().len(), 1);
        assert!(other.0.lock().is_empty());
        prepared.forget();
        assert!(asked.0.lock().is_empty());

        // An animation's frames go in as they're shown.
        assert!(Prepared::new(&made(2), &[window(1)], &atlases).is_none());
    }
}
