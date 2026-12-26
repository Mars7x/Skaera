use crate::{
    AnyElement, AnyImageCache, App, Asset, AssetLogger, Bounds, DecodeTarget, DefiniteLength,
    DevicePixels, Element, ElementId, Entity, GlobalElementId, Hitbox, Image, ImageCache,
    ContentMask, Corners, InteractiveElement, Interactivity, IntoElement, LayoutId, Length, ObjectFit, Pixels,
    RenderImage, Resource, SMOOTH_SVG_SCALE_FACTOR, SharedString, SharedUri, Size, Style,
    StyleRefinement, Styled, Task, Window, decode_image, decode_image_from, decode_trusted_image,
    images::loader::{Bucket, ImageLoader, LoadSource},
    px, sandbox,
};
use anyhow::Result;

use crate::util::ResultExt;
use futures::Future;
use image::ImageError;
use std::{
    io,
    ops::{Deref, DerefMut},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
use thiserror::Error;

use super::{Stateful, StatefulInteractiveElement};

/// The delay before showing the loading state.
pub const LOADING_DELAY: Duration = Duration::from_millis(200);

/// Whether a picture that took `waited` to arrive fades in: only after a
/// wait `worth` seeing. One ready sooner shows at once, with what it's in.
fn fades_in(waited: Duration, worth: Duration) -> bool {
    waited > worth
}

/// How far outside the visible area (the content mask) a picture starts
/// decoding, so it's ready as it scrolls in.
const PREFETCH_MARGIN: Pixels = px(256.);

/// A type alias to the resource loader that the `img()` element uses.
///
/// Note: that this is only for Resources, like URLs or file paths.
/// Custom loaders, or external images will not use this asset loader
pub type ImgResourceLoader = AssetLogger<ImageAssetLoader>;

/// A source of image content.
#[derive(Clone)]
pub enum ImageSource {
    /// The image content will be loaded from some resource location
    Resource(Resource),
    /// Cached image data
    Render(Arc<RenderImage>),
    /// Cached image data
    Image(Arc<Image>),
    /// A custom loading function to use
    Custom(Arc<dyn Fn(&mut Window, &mut App) -> Option<Result<Arc<RenderImage>, ImageCacheError>>>),
}

// No HTTP client; a URI names a remote image, which isn't loaded.
fn is_uri(uri: &str) -> bool {
    uri.contains("://")
}

impl From<SharedUri> for ImageSource {
    fn from(value: SharedUri) -> Self {
        Self::Resource(Resource::Uri(value))
    }
}

impl<'a> From<&'a str> for ImageSource {
    fn from(s: &'a str) -> Self {
        if is_uri(s) {
            Self::Resource(Resource::Uri(s.to_string().into()))
        } else {
            Self::Resource(Resource::Embedded(s.to_string().into()))
        }
    }
}

impl From<String> for ImageSource {
    fn from(s: String) -> Self {
        if is_uri(&s) {
            Self::Resource(Resource::Uri(s.into()))
        } else {
            Self::Resource(Resource::Embedded(s.into()))
        }
    }
}

impl From<SharedString> for ImageSource {
    fn from(s: SharedString) -> Self {
        s.as_ref().into()
    }
}

impl From<&Path> for ImageSource {
    fn from(value: &Path) -> Self {
        Self::Resource(value.to_path_buf().into())
    }
}

impl From<Arc<Path>> for ImageSource {
    fn from(value: Arc<Path>) -> Self {
        Self::Resource(value.into())
    }
}

impl From<PathBuf> for ImageSource {
    fn from(value: PathBuf) -> Self {
        Self::Resource(value.into())
    }
}

impl From<Arc<RenderImage>> for ImageSource {
    fn from(value: Arc<RenderImage>) -> Self {
        Self::Render(value)
    }
}

impl From<Arc<Image>> for ImageSource {
    fn from(value: Arc<Image>) -> Self {
        Self::Image(value)
    }
}

impl<F> From<F> for ImageSource
where
    F: Fn(&mut Window, &mut App) -> Option<Result<Arc<RenderImage>, ImageCacheError>> + 'static,
{
    fn from(value: F) -> Self {
        Self::Custom(Arc::new(value))
    }
}

/// The style of an image element.
pub struct ImageStyle {
    grayscale: bool,
    object_fit: ObjectFit,
    loading: Option<Box<dyn Fn() -> AnyElement>>,
    loading_after: Duration,
    fallback: Option<Box<dyn Fn() -> AnyElement>>,
    fade_in: Option<crate::Animation>,
    fade_after: Duration,
    decode_size: Option<Size<Pixels>>,
}

impl Default for ImageStyle {
    fn default() -> Self {
        Self {
            grayscale: false,
            object_fit: ObjectFit::Contain,
            loading: None,
            loading_after: LOADING_DELAY,
            fallback: None,
            fade_in: None,
            fade_after: LOADING_DELAY,
            decode_size: None,
        }
    }
}

/// Style an image element.
pub trait StyledImage: Sized {
    /// Get a mutable [ImageStyle] from the element.
    fn image_style(&mut self) -> &mut ImageStyle;

    /// Set the image to be displayed in grayscale.
    fn grayscale(mut self, grayscale: bool) -> Self {
        self.image_style().grayscale = grayscale;
        self
    }

    /// Set the object fit for the image.
    fn object_fit(mut self, object_fit: ObjectFit) -> Self {
        self.image_style().object_fit = object_fit;
        self
    }

    /// Set the object fit for the image.
    fn with_fallback(mut self, fallback: impl Fn() -> AnyElement + 'static) -> Self {
        self.image_style().fallback = Some(Box::new(fallback));
        self
    }

    /// Set the object fit for the image.
    fn with_loading(mut self, loading: impl Fn() -> AnyElement + 'static) -> Self {
        self.image_style().loading = Some(Box::new(loading));
        self
    }

    /// How long the picture has to take to load for what
    /// [`Self::with_loading`] gives to show: [`LOADING_DELAY`] unless said.
    /// With none at all it shows till there's a picture to draw, for one
    /// that takes the place of a symbol, say, with nothing between them.
    fn loading_after(mut self, wait: Duration) -> Self {
        self.image_style().loading_after = wait;
        self
    }

    /// Fades the image in over `animation` once it has loaded, if it
    /// had to load: one already loaded the first time it's drawn shows at
    /// once. Needs an id (`.id(..)`) to know; skipped while the app's
    /// animations are off.
    fn fade_in(mut self, animation: crate::Animation) -> Self {
        self.image_style().fade_in = Some(animation);
        self
    }

    /// How long the picture has to take to load for [`Self::fade_in`] to
    /// fade it in: [`LOADING_DELAY`] unless said. With none at all, any
    /// picture that wasn't there when first drawn fades in: for a page of
    /// them, which would otherwise pop in one by one as the page opens.
    fn fade_after(mut self, wait: Duration) -> Self {
        self.image_style().fade_after = wait;
        self
    }

    /// Decodes the picture for this size (in logical pixels, fitted by the
    /// object fit) rather than the size it's drawn at: the biggest size an
    /// animation will grow it to, say, so it isn't decoded again on the way.
    /// Pictures from paths, embedded assets and [`Image`]s are otherwise
    /// decoded at the size they're drawn, and again when that changes by
    /// more than a little.
    fn decode_size(mut self, size: Size<Pixels>) -> Self {
        self.image_style().decode_size = Some(size);
        self
    }
}

impl StyledImage for Img {
    fn image_style(&mut self) -> &mut ImageStyle {
        &mut self.style
    }
}

impl StyledImage for Stateful<Img> {
    fn image_style(&mut self) -> &mut ImageStyle {
        &mut self.element.style
    }
}

/// An image element.
pub struct Img {
    interactivity: Interactivity,
    source: ImageSource,
    style: ImageStyle,
    image_cache: Option<AnyImageCache>,
}

/// Create a new image element.
pub fn img(source: impl Into<ImageSource>) -> Img {
    Img {
        interactivity: Interactivity::new(),
        source: source.into(),
        style: ImageStyle::default(),
        image_cache: None,
    }
}

impl Img {
    /// A list of all format extensions currently supported by this img element
    pub fn extensions() -> &'static [&'static str] {
        // What `decode_image` reads: the `image` crate's formats built in,
        // JPEG XL (where the app has it) and SVG.
        if cfg!(feature = "jpeg-xl") {
            &["jpg", "jpeg", "png", "apng", "gif", "webp", "jxl", "svg"]
        } else {
            &["jpg", "jpeg", "png", "apng", "gif", "webp", "svg"]
        }
    }

    /// Sets the image cache for the current node.
    ///
    /// If the `image_cache` is not explicitly provided, the function will determine the image cache by:
    ///
    /// 1. Checking if any ancestor node of the current node contains an `ImageCacheElement`, If such a node exists, the image cache specified by that ancestor will be used.
    /// 2. If no ancestor node contains an `ImageCacheElement`, the global image cache will be used as a fallback.
    ///
    /// This mechanism provides a flexible way to manage image caching, allowing precise control when needed,
    /// while ensuring a default behavior when no cache is explicitly specified.
    #[inline]
    pub fn image_cache<I: ImageCache>(self, image_cache: &Entity<I>) -> Self {
        Self {
            image_cache: Some(image_cache.clone().into()),
            ..self
        }
    }
}

impl Img {
    /// Where the shared loader reads this picture from, if it goes through
    /// it: paths, embedded assets and in-memory [`Image`]s do, unless an
    /// image cache was given (`image_cache`), which loads them its own way
    /// at full size.
    fn loader_source(&self, window: &Window) -> Option<LoadSource> {
        if self.image_cache.is_some() || !window.image_cache_stack.is_empty() {
            return None;
        }
        match &self.source {
            ImageSource::Resource(resource) => Some(LoadSource::Resource(resource.clone())),
            ImageSource::Image(image) => Some(LoadSource::Image(image.clone())),
            ImageSource::Render(_) | ImageSource::Custom(_) => None,
        }
    }
}

/// The picture to paint into `bounds` from the shared loader: decoded for
/// the size it's drawn at (asked for again each frame, which keeps it from
/// being cancelled or evicted), or a stand-in at another size while that
/// decodes. Nothing for a picture outside the visible area.
fn loader_data(
    source: &LoadSource,
    bounds: Bounds<Pixels>,
    style: &ImageStyle,
    window: &mut Window,
    cx: &mut App,
) -> Option<Result<Arc<RenderImage>, ImageCacheError>> {
    let visible = window
        .content_mask()
        .bounds
        .intersects(&bounds.dilate(PREFETCH_MARGIN));
    if !visible {
        window.note_unseen();
        return None;
    }
    let size = style.decode_size.unwrap_or(bounds.size);
    let scale = window.scale_factor();
    let (width, height) = (size.width.0 * scale, size.height.0 * scale);
    let bucket = match style.object_fit {
        ObjectFit::Cover | ObjectFit::Fill => Bucket::for_box(width, height, true),
        ObjectFit::Contain | ObjectFit::ScaleDown => Bucket::for_box(width, height, false),
        ObjectFit::None => Bucket::Original,
    };
    ImageLoader::request(source, bucket, window, cx)
        .or_else(|| ImageLoader::stand_in(source, window, cx))
}

/// Sizes an image's auto dimensions from its own size, keeping its aspect.
fn size_from_image(style: &mut Style, image_size: Size<Pixels>, window: &Window) {
    style.aspect_ratio = Some(image_size.width / image_size.height);

    if let Length::Auto = style.size.width {
        style.size.width = match style.size.height {
            Length::Definite(DefiniteLength::Absolute(abs_length)) => {
                let height_px = abs_length.to_pixels(window.rem_size());
                Length::Definite(px(image_size.width.0 * height_px.0 / image_size.height.0).into())
            }
            _ => Length::Definite(image_size.width.into()),
        };
    }

    if let Length::Auto = style.size.height {
        style.size.height = match style.size.width {
            Length::Definite(DefiniteLength::Absolute(abs_length)) => {
                let width_px = abs_length.to_pixels(window.rem_size());
                Length::Definite(px(image_size.height.0 * width_px.0 / image_size.width.0).into())
            }
            _ => Length::Definite(image_size.height.into()),
        };
    }
}

impl Deref for Stateful<Img> {
    type Target = Img;

    fn deref(&self) -> &Self::Target {
        &self.element
    }
}

impl DerefMut for Stateful<Img> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.element
    }
}

/// The image state between frames
#[derive(Default)]
struct ImgState {
    frame_index: usize,
    last_frame_time: Option<Instant>,
    started_loading: Option<(Instant, Option<Task<()>>)>,
    /// When it arrived after loading, while it fades in.
    revealed_at: Option<Instant>,
    /// An animation's next frame: when it's due, and the timer that redraws
    /// its view then.
    next_frame: Option<(Instant, Task<()>)>,
}

/// The image layout state between frames
pub struct ImgLayoutState {
    frame_index: usize,
    replacement: Option<AnyElement>,
    /// How opaque it's drawn while fading in.
    fade: Option<f32>,
    /// For an animation, when its next frame is due.
    next_frame_at: Option<Instant>,
}

/// How long an animation's frame shows. A delay of 10 ms or less shows for
/// 100 ms, as browsers do: many GIFs say 0 and mean "the usual", and taken
/// at their word they'd redraw without pause.
fn shown_for(delay: image::Delay) -> Duration {
    let delay = Duration::from(delay);
    if delay <= Duration::from_millis(10) {
        Duration::from_millis(100)
    } else {
        delay
    }
}

/// When an animation's next frame counts as shown, if it's due by `now`: the
/// frame before was shown at `shown` for `delay`. A frame a redraw came late
/// for counts from when it was due, so the animation keeps its pace. One
/// that wasn't drawn for longer than a frame (its window hidden, or its page
/// left) goes on from now instead: counting from when it was due, every
/// frame after it would be overdue, and it would race through them one a
/// redraw until it had made up the time.
fn next_frame_shown(shown: Instant, delay: Duration, now: Instant) -> Option<Instant> {
    let due = shown + delay;
    if now < due {
        None
    } else if now - due < delay {
        Some(due)
    } else {
        Some(now)
    }
}

impl Img {
    /// Redraws an animation's view when its next frame is `due`, while it
    /// can be seen. A timer stands in for asking for every frame of the
    /// display, which redrew the whole window at the display's refresh rate
    /// for as long as an animation showed (its frames change every 100 ms
    /// or so: [`shown_for`] shows shorter delays at 100 ms, as browsers do),
    /// and kept on while it was scrolled out of view.
    fn schedule_next_frame(
        global_id: Option<&GlobalElementId>,
        bounds: Bounds<Pixels>,
        due: Instant,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(global_id) = global_id else {
            return;
        };
        if !window.content_mask().bounds.intersects(&bounds) {
            return;
        }
        window.with_element_state(global_id, |state: Option<ImgState>, window| {
            let mut state = state.unwrap_or_default();
            if state.next_frame.as_ref().is_none_or(|(at, _)| *at != due) {
                let current_view = window.current_view();
                let wait = due.saturating_duration_since(Instant::now());
                let task = window.spawn(cx, async move |cx| {
                    cx.background_executor().timer(wait).await;
                    cx.update(move |_, cx| cx.notify(current_view)).ok();
                });
                state.next_frame = Some((due, task));
            }
            ((), state)
        });
    }
}

impl Element for Img {
    type RequestLayoutState = ImgLayoutState;
    type PrepaintState = Option<Hitbox>;

    fn id(&self) -> Option<ElementId> {
        self.interactivity.element_id.clone()
    }

    fn request_layout(
        &mut self,
        global_id: Option<&GlobalElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut layout_state = ImgLayoutState {
            frame_index: 0,
            replacement: None,
            fade: None,
            next_frame_at: None,
        };

        window.with_optional_element_state(global_id, |state, window| {
            let mut state: Option<ImgState> = state.map(Option::unwrap_or_default);

            let frame_index = state.as_ref().map(|state| state.frame_index).unwrap_or(0);
            let loader_source = self.loader_source(window);

            let layout_id = self.interactivity.request_layout(
                global_id,
                window,
                cx,
                |mut style, window, cx| {
                    let mut replacement_id = None;

                    // From the shared loader, any size decoded so far will do
                    // for layout: they all lay out at the picture's own size.
                    let mut data = match &loader_source {
                        Some(source) => ImageLoader::any_ready(source, cx),
                        None => self.source.use_data(
                            self.image_cache
                                .clone()
                                .or_else(|| window.image_cache_stack.last().cloned()),
                            window,
                            cx,
                        ),
                    };
                    // Nothing decoded yet, and its size is needed to lay it
                    // out: read just its size first.
                    if data.is_none()
                        && let Some(source) = &loader_source
                        && (matches!(style.size.width, Length::Auto)
                            || matches!(style.size.height, Length::Auto))
                    {
                        match ImageLoader::request_info(source, window, cx) {
                            Some(Ok(info)) => {
                                let own = Size::new(px(info.width as f32), px(info.height as f32));
                                size_from_image(&mut style, own, window);
                            }
                            Some(Err(error)) => data = Some(Err(error)),
                            None => {}
                        }
                    }

                    match data {
                        Some(Ok(data)) => {
                            if let Some(state) = &mut state {
                                let frame_count = data.frame_count();
                                if frame_count > 1 {
                                    let current_time = Instant::now();
                                    if let Some(shown) = state.last_frame_time {
                                        let delay =
                                            shown_for(data.delay(state.frame_index % frame_count));
                                        if let Some(at) =
                                            next_frame_shown(shown, delay, current_time)
                                        {
                                            state.frame_index =
                                                (state.frame_index + 1) % frame_count;
                                            state.last_frame_time = Some(at);
                                        }
                                    } else {
                                        state.last_frame_time = Some(current_time);
                                    }
                                    if global_id.is_some() {
                                        // Shown for its delay from when it
                                        // was shown.
                                        let delay =
                                            shown_for(data.delay(state.frame_index % frame_count));
                                        layout_state.next_frame_at =
                                            state.last_frame_time.map(|shown| shown + delay);
                                    }
                                }
                                // Arrived after a wait worth seeing: it fades
                                // in. One ready within LOADING_DELAY (decoded
                                // afresh at a new size, say) shows at once, as
                                // part of what it's in, fading in with a
                                // popover rather than after it.
                                if state
                                    .started_loading
                                    .take()
                                    .is_some_and(|(started, _)| {
                                        fades_in(started.elapsed(), self.style.fade_after)
                                    })
                                    && self.style.fade_in.is_some()
                                    && cx.animations_enabled()
                                {
                                    state.revealed_at = Some(Instant::now());
                                }
                                if let (Some(at), Some(fade)) =
                                    (state.revealed_at, self.style.fade_in.as_ref())
                                {
                                    let t = at.elapsed().as_secs_f32()
                                        / fade.duration.as_secs_f32().max(f32::EPSILON);
                                    if t < 1. {
                                        layout_state.fade = Some((fade.easing)(t));
                                        window.request_animation_frame();
                                    } else {
                                        state.revealed_at = None;
                                    }
                                }
                            }

                            let frame = frame_index % data.frame_count();
                            size_from_image(&mut style, data.render_size(frame), window);
                        }
                        Some(_err) => {
                            if let Some(fallback) = self.style.fallback.as_ref() {
                                let mut element = fallback();
                                replacement_id = Some(element.request_layout(window, cx));
                                layout_state.replacement = Some(element);
                            }
                            if let Some(state) = &mut state {
                                state.started_loading = None;
                            }
                        }
                        None => {
                            let wait = self.style.loading_after;
                            let mut waited = wait.is_zero();
                            if let Some(state) = &mut state {
                                if let Some((started_loading, _)) = state.started_loading {
                                    waited |= started_loading.elapsed() > wait;
                                } else {
                                    let current_view = window.current_view();
                                    let task = (!waited).then(|| {
                                        window.spawn(cx, async move |cx| {
                                            cx.background_executor().timer(wait).await;
                                            cx.update(move |_, cx| {
                                                cx.notify(current_view);
                                            })
                                            .ok();
                                        })
                                    });
                                    state.started_loading = Some((Instant::now(), task));
                                }
                            }
                            if waited && let Some(loading) = self.style.loading.as_ref() {
                                let mut element = loading();
                                replacement_id = Some(element.request_layout(window, cx));
                                layout_state.replacement = Some(element);
                            }
                        }
                    }

                    window.request_layout(style, replacement_id, cx)
                },
            );

            layout_state.frame_index = frame_index;

            ((layout_id, layout_state), state)
        })
    }

    fn prepaint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        bounds: Bounds<Pixels>,
        request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        self.interactivity.prepaint(
            global_id,
            bounds,
            bounds.size,
            window,
            cx,
            |_, _, hitbox, window, cx| {
                if let Some(replacement) = &mut request_layout.replacement {
                    replacement.prepaint(window, cx);
                }
                if let Some(due) = request_layout.next_frame_at {
                    Self::schedule_next_frame(global_id, bounds, due, window, cx);
                }

                hitbox
            },
        )
    }

    fn paint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        bounds: Bounds<Pixels>,
        layout_state: &mut Self::RequestLayoutState,
        hitbox: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let source = self.source.clone();
        let loader_source = self.loader_source(window);
        self.interactivity.paint(
            global_id,
            bounds,
            hitbox.as_ref(),
            window,
            cx,
            |style, window, cx| {
                let data = match &loader_source {
                    Some(loader_source) => {
                        loader_data(loader_source, bounds, &self.style, window, cx)
                    }
                    None => source.use_data(
                        self.image_cache
                            .clone()
                            .or_else(|| window.image_cache_stack.last().cloned()),
                        window,
                        cx,
                    ),
                };
                if let Some(Ok(data)) = data {
                    let frame_index = layout_state.frame_index % data.frame_count();
                    // Its own size in logical pixels (what `ScaleDown` and
                    // `None` draw it at), whatever size it was decoded at.
                    let own_size = data
                        .render_size(frame_index)
                        .map(|length| DevicePixels(length.0.round() as i32));
                    let new_bounds = self.style.object_fit.get_bounds(bounds, own_size);
                    let radii = style.corner_radii.to_pixels(window.rem_size());
                    // Bigger than its box, as one that covers it is, it's
                    // cropped to that, and the corners are the box's.
                    let cropped = new_bounds.size.width > bounds.size.width + px(0.5)
                        || new_bounds.size.height > bounds.size.height + px(0.5);
                    let (mask, corner_radii) = match cropped {
                        true => (Some(ContentMask::rounded(bounds, radii)), Corners::default()),
                        false => (None, radii.clamp_radii_for_quad_size(new_bounds.size)),
                    };
                    let grayscale = self.style.grayscale;
                    window.with_element_opacity(layout_state.fade, |window| {
                        window.with_content_mask(mask, |window| {
                            window
                                .paint_image(new_bounds, corner_radii, data, frame_index, grayscale)
                                .log_err();
                        });
                    });
                } else if let Some(replacement) = &mut layout_state.replacement {
                    replacement.paint(window, cx);
                }
            },
        )
    }
}

impl Styled for Img {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.interactivity.base_style
    }
}

impl InteractiveElement for Img {
    fn interactivity(&mut self) -> &mut Interactivity {
        &mut self.interactivity
    }
}

impl IntoElement for Img {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl StatefulInteractiveElement for Img {}

impl ImageSource {
    pub(crate) fn use_data(
        &self,
        cache: Option<AnyImageCache>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Result<Arc<RenderImage>, ImageCacheError>> {
        match self {
            ImageSource::Resource(resource) => {
                if let Some(cache) = cache {
                    cache.load(resource, window, cx)
                } else {
                    window.use_asset::<ImgResourceLoader>(resource, cx)
                }
            }
            ImageSource::Custom(loading_fn) => loading_fn(window, cx),
            ImageSource::Render(data) => Some(Ok(data.to_owned())),
            ImageSource::Image(data) => window.use_asset::<AssetLogger<ImageDecoder>>(data, cx),
        }
    }

    pub(crate) fn get_data(
        &self,
        cache: Option<AnyImageCache>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Result<Arc<RenderImage>, ImageCacheError>> {
        match self {
            ImageSource::Resource(resource) => {
                if let Some(cache) = cache {
                    cache.load(resource, window, cx)
                } else {
                    window.get_asset::<ImgResourceLoader>(resource, cx)
                }
            }
            ImageSource::Custom(loading_fn) => loading_fn(window, cx),
            ImageSource::Render(data) => Some(Ok(data.to_owned())),
            ImageSource::Image(data) => window.get_asset::<AssetLogger<ImageDecoder>>(data, cx),
        }
    }

    /// Remove this image source from the asset system
    pub fn remove_asset(&self, cx: &mut App) {
        match self {
            ImageSource::Resource(resource) => {
                cx.remove_asset::<ImgResourceLoader>(resource);
                ImageLoader::remove(&LoadSource::Resource(resource.clone()), cx);
            }
            ImageSource::Custom(_) | ImageSource::Render(_) => {}
            ImageSource::Image(data) => {
                cx.remove_asset::<AssetLogger<ImageDecoder>>(data);
                ImageLoader::remove(&LoadSource::Image(data.clone()), cx);
            }
        }
    }
}

#[derive(Clone)]
enum ImageDecoder {}

impl Asset for ImageDecoder {
    type Source = Arc<Image>;
    type Output = Result<Arc<RenderImage>, ImageCacheError>;

    fn load(
        source: Self::Source,
        cx: &mut App,
    ) -> impl Future<Output = Self::Output> + Send + 'static {
        let renderer = cx.svg_renderer();
        async move { source.to_image_data(renderer).map_err(Into::into) }
    }
}

/// An image loader for the Skaera asset system
#[derive(Clone)]
pub enum ImageAssetLoader {}

impl Asset for ImageAssetLoader {
    type Source = Resource;
    type Output = Result<Arc<RenderImage>, ImageCacheError>;

    fn load(
        source: Self::Source,
        cx: &mut App,
    ) -> impl Future<Output = Self::Output> + Send + 'static {
        let asset_source = cx.asset_source().clone();
        async move {
            let bytes = match source.clone() {
                Resource::Path(uri) => skaera_decode::read_picture(uri.as_ref())?,
                Resource::Uri(uri) => {
                    return Err(ImageCacheError::Asset(
                        format!("Remote images aren't loaded: {uri}").into(),
                    ));
                }
                Resource::Embedded(path) => {
                    let data = asset_source.load(&path).ok().flatten();
                    if let Some(data) = data {
                        data.to_vec()
                    } else {
                        return Err(ImageCacheError::Asset(
                            format!("Embedded resource not found: {}", path).into(),
                        ));
                    }
                }
            };

            // Full size, as image caches (`image_cache`) keep it; an SVG
            // at twice its size, to stay sharp on high-density screens.
            // Embedded assets are the app's own; anything else is decoded
            // in a sandboxed worker.
            let target = DecodeTarget::Scale(SMOOTH_SVG_SCALE_FACTOR);
            let decoded = match &source {
                Resource::Embedded(_) => decode_trusted_image(&bytes, target)?,
                Resource::Path(path) => {
                    decode_image_from(&sandbox::source_of(path), &bytes, target)?
                }
                _ => decode_image(&bytes, target)?,
            };
            Ok(Arc::new(RenderImage::from(decoded)))
        }
    }
}

/// An error that can occur when interacting with the image cache.
#[derive(Debug, Error, Clone)]
pub enum ImageCacheError {
    /// Some other kind of error occurred
    #[error("error: {0}")]
    Other(#[from] Arc<anyhow::Error>),
    /// An error that occurred while reading the image from disk.
    #[error("IO error: {0}")]
    Io(Arc<std::io::Error>),
    /// An error that occurred while processing an asset.
    #[error("asset error: {0}")]
    Asset(SharedString),
    /// An error that occurred while processing an image.
    #[error("image error: {0}")]
    Image(Arc<ImageError>),
    /// An error that occurred while processing an SVG.
    #[error("svg error: {0}")]
    Usvg(Arc<usvg::Error>),
}

impl From<anyhow::Error> for ImageCacheError {
    fn from(value: anyhow::Error) -> Self {
        Self::Other(Arc::new(value))
    }
}

impl From<io::Error> for ImageCacheError {
    fn from(value: io::Error) -> Self {
        Self::Io(Arc::new(value))
    }
}

impl From<usvg::Error> for ImageCacheError {
    fn from(value: usvg::Error) -> Self {
        Self::Usvg(Arc::new(value))
    }
}

impl From<image::ImageError> for ImageCacheError {
    fn from(value: image::ImageError) -> Self {
        Self::Image(Arc::new(value))
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        self as skaera, App, Context, InteractiveElement, IntoElement, ObjectFit, ParentElement,
        Render, RenderImage, Styled, StyledImage, TestAppContext, Window, div, img, px, rgb, size,
    };
    use image::{Delay, Frame, RgbaImage};
    use std::{cell::Cell, rc::Rc, sync::Arc, time::Duration};

    /// A two-frame animation, each frame shown 100 ms, in a box scrolled
    /// `offset` down.
    struct Animated {
        image: Arc<RenderImage>,
        offset: f32,
        renders: Rc<Cell<u32>>,
    }

    impl Render for Animated {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            self.renders.set(self.renders.get() + 1);
            div().size(px(200.)).overflow_hidden().child(
                div()
                    .relative()
                    .top(px(-self.offset))
                    .child(img(self.image.clone()).id("animated").size(px(50.))),
            )
        }
    }

    #[test]
    fn an_animation_left_unseen_goes_on_at_its_own_pace() {
        let delay = Duration::from_millis(100);
        let shown = std::time::Instant::now();
        let at = |ms| shown + Duration::from_millis(ms);
        // Not due yet.
        assert_eq!(super::next_frame_shown(shown, delay, at(99)), None);
        // A redraw a little late: the frame counts from when it was due.
        assert_eq!(
            super::next_frame_shown(shown, delay, at(130)),
            Some(at(100))
        );
        // Back after ten seconds away: from now, so the next frame waits its
        // whole delay rather than following at once.
        let back = super::next_frame_shown(shown, delay, at(10_000)).unwrap();
        assert_eq!(back, at(10_000));
        assert_eq!(super::next_frame_shown(back, delay, at(10_001)), None);
    }

    #[test]
    fn a_frame_without_a_delay_shows_for_the_usual_time() {
        let ms = |ms| super::shown_for(Delay::from_saturating_duration(Duration::from_millis(ms)));
        assert_eq!(ms(0), Duration::from_millis(100));
        assert_eq!(ms(10), Duration::from_millis(100));
        assert_eq!(ms(20), Duration::from_millis(20));
    }

    #[test]
    fn a_picture_fades_in_only_after_a_wait_worth_seeing() {
        // Decoded afresh as a popover opens: it comes with the popover.
        let usual = super::LOADING_DELAY;
        assert!(!super::fades_in(Duration::from_millis(40), usual));
        // Fetched from afar: it fades in over what stood in for it.
        assert!(super::fades_in(Duration::from_millis(600), usual));
        // One of a page of pictures: it fades in however soon it comes.
        assert!(super::fades_in(Duration::from_millis(5), Duration::ZERO));
    }

    #[skaera::test]
    fn what_shows_while_loading_can_show_at_once(cx: &mut TestAppContext) {
        struct Slow(Option<Duration>);
        impl Render for Slow {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let never = |_: &mut Window, _: &mut App| None;
                let symbol = || div().size_full().bg(rgb(0x00ff00)).into_any_element();
                let slow = img(never).size(px(50.)).with_loading(symbol);
                match self.0 {
                    Some(wait) => slow.loading_after(wait),
                    None => slow,
                }
            }
        }
        let mut shown = |wait| {
            let (_, cx) = cx.add_window_view(|_, _| Slow(wait));
            cx.update(|window, _| window.rendered_frame.scene.quads.len())
        };
        assert_eq!(shown(None), 0);
        assert_eq!(shown(Some(Duration::ZERO)), 1);
    }

    #[skaera::test]
    fn an_animation_redraws_when_its_frame_is_due_and_only_in_view(cx: &mut TestAppContext) {
        let frame = || {
            Frame::from_parts(
                RgbaImage::new(4, 4),
                0,
                0,
                Delay::from_numer_denom_ms(100, 1),
            )
        };
        let renders = Rc::new(Cell::new(0));
        let (view, cx) = cx.add_window_view({
            let renders = renders.clone();
            |_, _| Animated {
                image: Arc::new(RenderImage::new(vec![frame(), frame()])),
                offset: 0.,
                renders,
            }
        });
        cx.run_until_parked();
        let drawn = renders.get();
        // Not before its frame is due...
        cx.executor().advance_clock(Duration::from_millis(60));
        cx.run_until_parked();
        assert_eq!(renders.get(), drawn);
        // ...and then once.
        cx.executor().advance_clock(Duration::from_millis(60));
        cx.run_until_parked();
        assert_eq!(renders.get(), drawn + 1);

        // Scrolled out of view, it asks for nothing.
        view.update(cx, |view, cx| {
            view.offset = 400.;
            cx.notify();
        });
        cx.run_until_parked();
        let drawn = renders.get();
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        assert_eq!(renders.get(), drawn);
    }

    /// As a square picture on its way to a wide box is, with a smaller one of
    /// it there till then.
    #[skaera::test]
    fn a_picture_that_shows_while_another_loads_fits_the_box_too(cx: &mut TestAppContext) {
        struct Block {
            loading: bool,
        }
        fn square(name: &'static str) -> crate::Img {
            let frame = Frame::new(RgbaImage::new(40, 40));
            let picture = Arc::new(RenderImage::new([frame]));
            let picture = img(picture).size_full().object_fit(ObjectFit::Contain);
            picture.debug_selector(move || name.into())
        }
        impl Render for Block {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let never = |_: &mut Window, _: &mut App| None;
                let shown = match self.loading {
                    true => img(never)
                        .size_full()
                        .with_loading(|| square("block").into_any_element())
                        .loading_after(Duration::ZERO),
                    false => square("block"),
                };
                let room = div().absolute().inset_0().flex().items_center().justify_center();
                div().relative().w(px(300.)).h(px(200.)).child(room.child(shown))
            }
        }
        for loading in [false, true] {
            let (_, cx) = cx.add_window_view(|_, _| Block { loading });
            let block = cx.debug_bounds("block").unwrap();
            assert_eq!(block.size, size(px(300.), px(200.)), "loading: {loading}");
        }
    }
}
