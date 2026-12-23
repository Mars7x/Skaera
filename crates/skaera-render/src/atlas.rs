use anyhow::Result;
use blade_graphics as gpu;
use blade_util::{BufferBelt, BufferBeltDescriptor};
use etagere::BucketedAtlasAllocator;
use parking_lot::Mutex;
use skaera_core::collections::FxHashMap;
use skaera_core::platform::{AtlasKey, AtlasTextureId, AtlasTextureKind, AtlasTile, PlatformAtlas};
use skaera_core::{Bounds, DevicePixels, Point, Size};
use std::{borrow::Cow, ops, sync::Arc};

pub struct BladeAtlas(Mutex<BladeAtlasState>);

struct PendingUpload {
    id: AtlasTextureId,
    bounds: Bounds<DevicePixels>,
    data: gpu::BufferPiece,
}

struct BladeAtlasState {
    gpu: Arc<gpu::Context>,
    upload_belt: BufferBelt,
    storage: BladeAtlasStorage,
    tiles_by_key: FxHashMap<AtlasKey, AtlasTile>,
    initializations: Vec<AtlasTextureId>,
    uploads: Vec<PendingUpload>,
    /// Textures emptied, destroyed once the GPU is past the sync point of
    /// the first frame submitted after (None until then): a frame in
    /// flight may still sample them.
    retired: Vec<(BladeAtlasTexture, Option<gpu::SyncPoint>)>,
}

impl BladeAtlasState {
    fn destroy(&mut self) {
        self.storage.destroy(&self.gpu);
        self.upload_belt.destroy(&self.gpu);
        for (mut texture, _) in self.retired.drain(..) {
            texture.destroy(&self.gpu);
        }
    }

    /// Destroys the retired textures the GPU is done with.
    fn destroy_retired(&mut self) {
        let gpu = &self.gpu;
        self.retired.retain_mut(|(texture, sync_point)| {
            let done = sync_point
                .as_ref()
                .is_some_and(|sp| gpu.wait_for(sp, 0) == Ok(true));
            if done {
                texture.destroy(gpu);
            }
            !done
        });
    }
}

pub struct BladeTextureInfo {
    pub raw_view: gpu::TextureView,
}

impl BladeAtlas {
    pub fn new(gpu: &Arc<gpu::Context>) -> Self {
        BladeAtlas(Mutex::new(BladeAtlasState {
            gpu: Arc::clone(gpu),
            upload_belt: BufferBelt::new(BufferBeltDescriptor {
                memory: gpu::Memory::Upload,
                min_chunk_size: 0x10000,
                alignment: 64, // Vulkan `optimalBufferCopyOffsetAlignment` on Intel XE
                // A picture is uploaded once: its staging isn't kept after.
                dedicated_size: 0x100000,
                max_idle_flushes: 120,
            }),
            storage: BladeAtlasStorage::default(),
            tiles_by_key: Default::default(),
            initializations: Vec::new(),
            uploads: Vec::new(),
            retired: Vec::new(),
        }))
    }

    /// Destroys its textures and buffers, leaving it empty. Dropping it
    /// does too; the GPU must be done with them.
    pub fn destroy(&self) {
        self.0.lock().destroy();
    }

    pub fn before_frame(&self, gpu_encoder: &mut gpu::CommandEncoder) {
        let mut lock = self.0.lock();
        lock.destroy_retired();
        lock.flush(gpu_encoder);
    }

    /// Call with the sync point of the frame just submitted.
    pub fn after_frame(&self, sync_point: &gpu::SyncPoint) {
        let mut lock = self.0.lock();
        lock.upload_belt.flush(sync_point);
        let BladeAtlasState {
            gpu, upload_belt, ..
        } = &mut *lock;
        upload_belt.trim(gpu);
        // Textures emptied before this submission: every frame that may
        // sample them is done by its sync point.
        for (_, retired_at) in &mut lock.retired {
            retired_at.get_or_insert_with(|| sync_point.clone());
        }
    }

    pub fn get_texture_info(&self, id: AtlasTextureId) -> BladeTextureInfo {
        let lock = self.0.lock();
        let texture = &lock.storage[id];
        BladeTextureInfo {
            raw_view: texture.raw_view,
        }
    }
}

/// The context's atlas outlives any one window: it goes with the last
/// holder (the context, a renderer or a window's core), every renderer's
/// frames waited for by its `destroy`.
impl Drop for BladeAtlas {
    fn drop(&mut self) {
        self.0.get_mut().destroy();
    }
}

impl PlatformAtlas for BladeAtlas {
    fn get_or_insert_with<'a>(
        &self,
        key: &AtlasKey,
        build: &mut dyn FnMut() -> Result<Option<(Size<DevicePixels>, Cow<'a, [u8]>)>>,
    ) -> Result<Option<AtlasTile>> {
        let mut lock = self.0.lock();
        if let Some(tile) = lock.tiles_by_key.get(key) {
            Ok(Some(tile.clone()))
        } else {
            profiling::scope!("new tile");
            let Some((size, bytes)) = build()? else {
                return Ok(None);
            };
            let tile = lock.allocate(size, key.texture_kind());
            lock.upload_texture(tile.texture_id, tile.bounds, &bytes);
            lock.tiles_by_key.insert(key.clone(), tile.clone());
            Ok(Some(tile))
        }
    }

    fn remove(&self, key: &AtlasKey) {
        self.0.lock().remove(key);
    }
}

impl BladeAtlasState {
    /// Frees `key`'s tile for others. A texture left empty is retired (see
    /// `retired`), with whatever was still to be uploaded into it, and its
    /// slot is free for a new texture.
    fn remove(&mut self, key: &AtlasKey) {
        let Some(tile) = self.tiles_by_key.remove(key) else {
            return;
        };
        let id = tile.texture_id;
        let Some(texture_slot) = self.storage[id.kind].textures.get_mut(id.index as usize) else {
            return;
        };
        let Some(texture) = texture_slot.as_mut() else {
            return;
        };
        texture.allocator.deallocate(tile.tile_id.into());
        texture.decrement_ref_count();
        if !texture.is_unreferenced() {
            return;
        }
        let texture = texture_slot.take().unwrap();
        self.storage[id.kind].free_list.push(id.index as usize);
        self.uploads.retain(|upload| upload.id != id);
        self.initializations.retain(|init| *init != id);
        self.retired.push((texture, None));
    }
}

impl BladeAtlasState {
    fn allocate(&mut self, size: Size<DevicePixels>, texture_kind: AtlasTextureKind) -> AtlasTile {
        {
            let textures = &mut self.storage[texture_kind];

            if let Some(tile) = textures
                .iter_mut()
                .rev()
                .find_map(|texture| texture.allocate(size))
            {
                return tile;
            }
        }

        let texture = self.push_texture(size, texture_kind);
        texture.allocate(size).unwrap()
    }

    fn push_texture(
        &mut self,
        min_size: Size<DevicePixels>,
        kind: AtlasTextureKind,
    ) -> &mut BladeAtlasTexture {
        const DEFAULT_ATLAS_SIZE: Size<DevicePixels> = Size {
            width: DevicePixels(1024),
            height: DevicePixels(1024),
        };

        let size = min_size.max(&DEFAULT_ATLAS_SIZE);
        let format;
        let usage;
        match kind {
            AtlasTextureKind::Monochrome => {
                format = gpu::TextureFormat::R8Unorm;
                usage = gpu::TextureUsage::COPY | gpu::TextureUsage::RESOURCE;
            }
            AtlasTextureKind::Polychrome => {
                format = gpu::TextureFormat::Bgra8Unorm;
                usage = gpu::TextureUsage::COPY | gpu::TextureUsage::RESOURCE;
            }
            AtlasTextureKind::PolychromeHdr => {
                format = gpu::TextureFormat::Rgba16Float;
                usage = gpu::TextureUsage::COPY | gpu::TextureUsage::RESOURCE;
            }
        }

        let raw = self.gpu.create_texture(gpu::TextureDesc {
            name: "atlas",
            format,
            size: gpu::Extent {
                width: size.width.into(),
                height: size.height.into(),
                depth: 1,
            },
            array_layer_count: 1,
            mip_level_count: 1,
            sample_count: 1,
            dimension: gpu::TextureDimension::D2,
            usage,
            external: None,
        });
        let raw_view = self.gpu.create_texture_view(
            raw,
            gpu::TextureViewDesc {
                name: "",
                format,
                dimension: gpu::ViewDimension::D2,
                subresources: &Default::default(),
            },
        );

        let texture_list = &mut self.storage[kind];
        let index = texture_list.free_list.pop();

        let atlas_texture = BladeAtlasTexture {
            id: AtlasTextureId {
                index: index.unwrap_or(texture_list.textures.len()) as u32,
                kind,
            },
            allocator: etagere::BucketedAtlasAllocator::new(to_etagere_size(size)),
            format,
            raw,
            raw_view,
            live_atlas_keys: 0,
        };

        self.initializations.push(atlas_texture.id);

        if let Some(ix) = index {
            texture_list.textures[ix] = Some(atlas_texture);
            texture_list.textures.get_mut(ix).unwrap().as_mut().unwrap()
        } else {
            texture_list.textures.push(Some(atlas_texture));
            texture_list.textures.last_mut().unwrap().as_mut().unwrap()
        }
    }

    fn upload_texture(&mut self, id: AtlasTextureId, bounds: Bounds<DevicePixels>, bytes: &[u8]) {
        let data = self.upload_belt.alloc_bytes(bytes, &self.gpu);
        self.uploads.push(PendingUpload { id, bounds, data });
    }

    fn flush_initializations(&mut self, encoder: &mut gpu::CommandEncoder) {
        for id in self.initializations.drain(..) {
            let texture = &self.storage[id];
            encoder.init_texture(texture.raw);
        }
    }

    fn flush(&mut self, encoder: &mut gpu::CommandEncoder) {
        self.flush_initializations(encoder);

        let mut transfers = encoder.transfer("atlas");
        for upload in self.uploads.drain(..) {
            let texture = &self.storage[upload.id];
            transfers.copy_buffer_to_texture(
                upload.data,
                upload.bounds.size.width.to_bytes(texture.bytes_per_pixel()),
                gpu::TexturePiece {
                    texture: texture.raw,
                    mip_level: 0,
                    array_layer: 0,
                    origin: [
                        upload.bounds.origin.x.into(),
                        upload.bounds.origin.y.into(),
                        0,
                    ],
                },
                gpu::Extent {
                    width: upload.bounds.size.width.into(),
                    height: upload.bounds.size.height.into(),
                    depth: 1,
                },
            );
        }
    }
}

#[derive(Default)]
struct BladeAtlasStorage {
    monochrome_textures: AtlasTextureList<BladeAtlasTexture>,
    polychrome_textures: AtlasTextureList<BladeAtlasTexture>,
    polychrome_hdr_textures: AtlasTextureList<BladeAtlasTexture>,
}

impl ops::Index<AtlasTextureKind> for BladeAtlasStorage {
    type Output = AtlasTextureList<BladeAtlasTexture>;
    fn index(&self, kind: AtlasTextureKind) -> &Self::Output {
        match kind {
            AtlasTextureKind::Monochrome => &self.monochrome_textures,
            AtlasTextureKind::Polychrome => &self.polychrome_textures,
            AtlasTextureKind::PolychromeHdr => &self.polychrome_hdr_textures,
        }
    }
}

impl ops::IndexMut<AtlasTextureKind> for BladeAtlasStorage {
    fn index_mut(&mut self, kind: AtlasTextureKind) -> &mut Self::Output {
        match kind {
            AtlasTextureKind::Monochrome => &mut self.monochrome_textures,
            AtlasTextureKind::Polychrome => &mut self.polychrome_textures,
            AtlasTextureKind::PolychromeHdr => &mut self.polychrome_hdr_textures,
        }
    }
}

impl ops::Index<AtlasTextureId> for BladeAtlasStorage {
    type Output = BladeAtlasTexture;
    fn index(&self, id: AtlasTextureId) -> &Self::Output {
        self[id.kind][id.index as usize].as_ref().unwrap()
    }
}

impl BladeAtlasStorage {
    fn destroy(&mut self, gpu: &gpu::Context) {
        for list in [
            &mut self.monochrome_textures,
            &mut self.polychrome_textures,
            &mut self.polychrome_hdr_textures,
        ] {
            for mut texture in list.drain().flatten() {
                texture.destroy(gpu);
            }
        }
    }
}

struct BladeAtlasTexture {
    id: AtlasTextureId,
    allocator: BucketedAtlasAllocator,
    raw: gpu::Texture,
    raw_view: gpu::TextureView,
    format: gpu::TextureFormat,
    live_atlas_keys: u32,
}

impl BladeAtlasTexture {
    fn allocate(&mut self, size: Size<DevicePixels>) -> Option<AtlasTile> {
        let allocation = self.allocator.allocate(to_etagere_size(size))?;
        let tile = AtlasTile {
            texture_id: self.id,
            tile_id: allocation.id.into(),
            padding: 0,
            bounds: Bounds {
                origin: from_etagere_point(allocation.rectangle.min),
                size,
            },
        };
        self.live_atlas_keys += 1;
        Some(tile)
    }

    fn destroy(&mut self, gpu: &gpu::Context) {
        gpu.destroy_texture(self.raw);
        gpu.destroy_texture_view(self.raw_view);
    }

    fn bytes_per_pixel(&self) -> u8 {
        self.format.block_info().size
    }

    fn decrement_ref_count(&mut self) {
        self.live_atlas_keys -= 1;
    }

    fn is_unreferenced(&mut self) -> bool {
        self.live_atlas_keys == 0
    }
}

fn to_etagere_size(size: Size<DevicePixels>) -> etagere::Size {
    etagere::Size::new(size.width.into(), size.height.into())
}

fn from_etagere_point(value: etagere::Point) -> Point<DevicePixels> {
    Point {
        x: DevicePixels::from(value.x),
        y: DevicePixels::from(value.y),
    }
}

struct AtlasTextureList<T> {
    textures: Vec<Option<T>>,
    free_list: Vec<usize>,
}

impl<T> Default for AtlasTextureList<T> {
    fn default() -> Self {
        Self {
            textures: Vec::default(),
            free_list: Vec::default(),
        }
    }
}

impl<T> std::ops::Index<usize> for AtlasTextureList<T> {
    type Output = Option<T>;

    fn index(&self, index: usize) -> &Self::Output {
        &self.textures[index]
    }
}

impl<T> AtlasTextureList<T> {
    fn drain(&mut self) -> std::vec::Drain<'_, Option<T>> {
        self.free_list.clear();
        self.textures.drain(..)
    }

    fn iter_mut(&mut self) -> impl DoubleEndedIterator<Item = &mut T> {
        self.textures.iter_mut().flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use skaera_core::{FontId, GlyphId, RenderGlyphParams, px};

    /// A GPU to test on, or None where there's none.
    fn gpu() -> Option<Arc<gpu::Context>> {
        unsafe {
            gpu::Context::init(gpu::ContextDesc {
                presentation: false,
                ..Default::default()
            })
        }
        .ok()
        .map(Arc::new)
    }

    fn glyph(font: usize) -> AtlasKey {
        AtlasKey::Glyph(RenderGlyphParams {
            font_id: FontId(font),
            // Glyph ids aren't made outside the core; one is enough here.
            glyph_id: unsafe { std::mem::transmute::<u32, GlyphId>(0) },
            font_size: px(10.),
            scale_factor: 1.,
            is_emoji: false,
        })
    }

    /// A tile half an atlas texture's size.
    fn insert(atlas: &BladeAtlas, key: &AtlasKey) -> AtlasTile {
        let size = Size {
            width: DevicePixels(1024),
            height: DevicePixels(512),
        };
        atlas
            .get_or_insert_with(key, &mut || {
                Ok(Some((size, Cow::Owned(vec![0; 1024 * 512]))))
            })
            .unwrap()
            .unwrap()
    }

    #[test]
    fn removed_tiles_free_their_space_and_emptied_textures_outlive_their_frames() {
        let Some(gpu) = gpu() else {
            eprintln!("no GPU: skipped");
            return;
        };
        let atlas = BladeAtlas::new(&gpu);
        // Two tiles fill a texture; one removed makes room for another.
        let a = insert(&atlas, &glyph(1));
        let b = insert(&atlas, &glyph(2));
        assert_eq!(a.texture_id, b.texture_id);
        atlas.remove(&glyph(1));
        let c = insert(&atlas, &glyph(3));
        assert_eq!(c.texture_id, a.texture_id);

        // Emptied before its uploads went: retired, the uploads dropped.
        atlas.remove(&glyph(2));
        atlas.remove(&glyph(3));
        {
            let state = atlas.0.lock();
            assert!(state.uploads.is_empty());
            assert!(state.initializations.is_empty());
            assert_eq!(state.retired.len(), 1);
            assert!(state.storage[a.texture_id.kind][0].is_none());
        }

        // Kept until the GPU is past the frame submitted after.
        let mut encoder = gpu.create_command_encoder(gpu::CommandEncoderDesc {
            name: "test",
            buffer_count: 1,
        });
        encoder.start();
        atlas.before_frame(&mut encoder);
        let sync_point = gpu.submit(&mut encoder);
        atlas.after_frame(&sync_point);
        assert_eq!(atlas.0.lock().retired.len(), 1);
        assert_eq!(gpu.wait_for(&sync_point, 10_000), Ok(true));
        encoder.start();
        atlas.before_frame(&mut encoder);
        assert!(atlas.0.lock().retired.is_empty());
        let sync_point = gpu.submit(&mut encoder);
        assert_eq!(gpu.wait_for(&sync_point, 10_000), Ok(true));

        // Its slot takes the next texture.
        let d = insert(&atlas, &glyph(4));
        assert_eq!(d.texture_id, a.texture_id);
        atlas.destroy();
        gpu.destroy_command_encoder(&mut encoder);
    }
}
