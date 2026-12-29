use anyhow::Result;
use blade_graphics as gpu;
use blade_util::{BufferBelt, BufferBeltDescriptor};
use parking_lot::Mutex;
use skaera_core::collections::FxHashMap;
use skaera_core::platform::{
    AtlasKey, AtlasTextureId, AtlasTextureKind, AtlasTile, PlatformAtlas, TileId,
};
use skaera_core::{Bounds, DevicePixels, Later, Size};
use std::{borrow::Cow, ops, sync::Arc};

use crate::shelves::Shelves;

pub struct BladeAtlas {
    state: Mutex<BladeAtlasState>,
    /// Held while [`PlatformAtlas::prepare`] makes room.
    making: Mutex<()>,
}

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
    /// The first textures, made aside ([`BladeAtlas::get_ready`]) and not
    /// wanted yet.
    ready: Vec<(AtlasTextureKind, Later<BladeAtlasTexture>)>,
    initializations: Vec<AtlasTextureId>,
    uploads: Vec<PendingUpload>,
    /// Textures emptied, destroyed once the GPU is past the sync point of
    /// the first frame submitted after (None until then): a frame in
    /// flight may still sample them.
    retired: Vec<(BladeAtlasTexture, Option<gpu::SyncPoint>)>,
    /// The buffers of pictures handed over ready (`prepare`), till the
    /// frame that copies them; then in `copying`.
    staged: Vec<gpu::Buffer>,
    /// Those a frame copies, destroyed as the `retired` are.
    copying: Vec<(gpu::Buffer, Option<gpu::SyncPoint>)>,
}

impl BladeAtlasState {
    fn destroy(&mut self) {
        self.forget_ready();
        self.storage.destroy(&self.gpu);
        self.upload_belt.destroy(&self.gpu);
        for (mut texture, _) in self.retired.drain(..) {
            texture.destroy(&self.gpu);
        }
        let copying = self.copying.drain(..).map(|(buffer, _)| buffer);
        for buffer in self.staged.drain(..).chain(copying) {
            self.gpu.destroy_buffer(buffer);
        }
    }

    fn forget_ready(&mut self) {
        for (_, texture) in self.ready.drain(..) {
            texture.take().destroy(&self.gpu);
        }
    }

    /// The texture made ahead for tiles of `kind`, if one of `size` fits it.
    fn take_ready(
        &mut self,
        size: Size<DevicePixels>,
        kind: AtlasTextureKind,
    ) -> Option<BladeAtlasTexture> {
        let fits = size.max(&DEFAULT_ATLAS_SIZE) == DEFAULT_ATLAS_SIZE;
        let at = self.ready.iter().position(|(its, _)| fits && *its == kind)?;
        Some(self.ready.swap_remove(at).1.take())
    }

    /// Destroys the retired textures and the copied buffers the GPU is done
    /// with.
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
        self.copying.retain(|(buffer, sync_point)| {
            let done = sync_point
                .as_ref()
                .is_some_and(|sp| gpu.wait_for(sp, 0) == Ok(true));
            if done {
                gpu.destroy_buffer(*buffer);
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
        let state = Mutex::new(BladeAtlasState {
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
            ready: Vec::new(),
            initializations: Vec::new(),
            uploads: Vec::new(),
            retired: Vec::new(),
            staged: Vec::new(),
            copying: Vec::new(),
        });
        BladeAtlas {
            state,
            making: Mutex::new(()),
        }
    }

    /// Has the textures a first frame puts its letters and pictures in made
    /// while it's laid out: the driver takes 4 ms over them.
    pub fn get_ready(&self) {
        let mut state = self.state.lock();
        if !state.tiles_by_key.is_empty() || !state.ready.is_empty() {
            return;
        }
        for kind in [AtlasTextureKind::Monochrome, AtlasTextureKind::Polychrome] {
            let gpu = Arc::clone(&state.gpu);
            let make = move || BladeAtlasTexture::new(&gpu, DEFAULT_ATLAS_SIZE, kind);
            state.ready.push((kind, Later::new("atlas", make)));
        }
    }

    /// Destroys its textures and buffers, leaving it empty. Dropping it
    /// does too; the GPU must be done with them.
    pub fn destroy(&self) {
        self.state.lock().destroy();
    }

    pub fn before_frame(&self, gpu_encoder: &mut gpu::CommandEncoder) {
        let mut lock = self.state.lock();
        lock.destroy_retired();
        lock.flush(gpu_encoder);
    }

    /// Call with the sync point of the frame just submitted.
    pub fn after_frame(&self, sync_point: &gpu::SyncPoint) {
        let mut lock = self.state.lock();
        lock.forget_ready();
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
        for (_, copied_at) in &mut lock.copying {
            copied_at.get_or_insert_with(|| sync_point.clone());
        }
    }

    /// None once the texture is gone: a picture dropped since the frame
    /// that shows it was built.
    pub fn get_texture_info(&self, id: AtlasTextureId) -> Option<BladeTextureInfo> {
        let lock = self.state.lock();
        let texture = lock.storage[id.kind].textures.get(id.index as usize)?;
        Some(BladeTextureInfo {
            raw_view: texture.as_ref()?.raw_view,
        })
    }
}

/// The context's atlas outlives any one window: it goes with the last
/// holder (the context, a renderer or a window's core), every renderer's
/// frames waited for by its `destroy`.
impl Drop for BladeAtlas {
    fn drop(&mut self) {
        self.state.get_mut().destroy();
    }
}

impl PlatformAtlas for BladeAtlas {
    fn get_or_insert_with<'a>(
        &self,
        key: &AtlasKey,
        build: &mut dyn FnMut() -> Result<Option<(Size<DevicePixels>, Cow<'a, [u8]>)>>,
    ) -> Result<Option<AtlasTile>> {
        let mut lock = self.state.lock();
        if let Some(tile) = lock.tiles_by_key.get(key) {
            Ok(Some(tile.clone()))
        } else {
            let Some((size, bytes)) = build()? else {
                return Ok(None);
            };
            let most = lock.gpu.capabilities().max_texture_side;
            anyhow::ensure!(
                fits(size, most),
                "a picture of {size:?} is more than the {most} pixels a side this GPU takes"
            );
            let tile = lock.allocate(size, key.texture_kind());
            lock.upload_texture(tile.texture_id, tile.bounds, &bytes);
            lock.tiles_by_key.insert(key.clone(), tile.clone());
            Ok(Some(tile))
        }
    }

    /// The buffer it's copied from and the texture it goes in are made and
    /// filled before the atlas is held: the driver takes milliseconds over
    /// either, and a frame being drawn waits for none of it.
    fn prepare(&self, key: &AtlasKey, size: Size<DevicePixels>, bytes: &[u8]) {
        // One at a time, so that two that need room share a new texture.
        let _making = self.making.lock();
        let gpu = {
            let state = self.state.lock();
            if bytes.is_empty()
                || state.tiles_by_key.contains_key(key)
                || !fits(size, state.gpu.capabilities().max_texture_side)
            {
                return;
            }
            Arc::clone(&state.gpu)
        };
        let kind = key.texture_kind();
        let staged = gpu.create_buffer(gpu::BufferDesc {
            name: "picture",
            size: bytes.len() as u64,
            memory: gpu::Memory::Upload,
        });
        // SAFETY: the buffer is as long as `bytes`, mapped, and nobody
        // else's yet.
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), staged.data(), bytes.len());
        }

        let (room, ready) = {
            let mut state = self.state.lock();
            let room = state.find_room(size, kind);
            let ready = room.is_none().then(|| state.take_ready(size, kind));
            (room, ready.flatten())
        };
        let made = room
            .is_none()
            .then(|| ready.unwrap_or_else(|| BladeAtlasTexture::new(&gpu, size, kind)));

        let mut state = self.state.lock();
        let tile = match (room, made) {
            (Some(tile), _) => tile,
            (None, Some(texture)) => state
                .add_texture(texture)
                .allocate(size)
                .expect("a new texture has room for what it was made for"),
            (None, None) => unreachable!("made when there was no room"),
        };
        state.staged.push(staged);
        state.uploads.push(PendingUpload {
            id: tile.texture_id,
            bounds: tile.bounds,
            data: staged.into(),
        });
        if let Some(drawn) = state.tiles_by_key.insert(key.clone(), tile.clone()) {
            // A frame wanted it meanwhile, and shows its own.
            state.tiles_by_key.insert(key.clone(), drawn);
            state.free(tile);
        }
    }

    fn remove(&self, key: &AtlasKey) {
        self.state.lock().remove(key);
    }
}

impl BladeAtlasState {
    /// Frees `key`'s tile for others. A texture left empty is retired (see
    /// `retired`), with whatever was still to be uploaded into it, and its
    /// slot is free for a new texture.
    fn remove(&mut self, key: &AtlasKey) {
        if let Some(tile) = self.tiles_by_key.remove(key) {
            self.free(tile);
        }
    }

    fn free(&mut self, tile: AtlasTile) {
        let id = tile.texture_id;
        let Some(texture_slot) = self.storage[id.kind].textures.get_mut(id.index as usize) else {
            return;
        };
        let Some(texture) = texture_slot.as_mut() else {
            return;
        };
        texture.room.give_back(tile.bounds.origin, tile.bounds.size);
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
    /// A tile in a texture there is, if one has room.
    fn find_room(&mut self, size: Size<DevicePixels>, kind: AtlasTextureKind) -> Option<AtlasTile> {
        self.storage[kind]
            .iter_mut()
            .rev()
            .find_map(|texture| texture.allocate(size))
    }

    fn allocate(&mut self, size: Size<DevicePixels>, kind: AtlasTextureKind) -> AtlasTile {
        if let Some(tile) = self.find_room(size, kind) {
            return tile;
        }
        let texture = self
            .take_ready(size, kind)
            .unwrap_or_else(|| BladeAtlasTexture::new(&self.gpu, size, kind));
        self.add_texture(texture).allocate(size).unwrap()
    }

    fn add_texture(&mut self, mut texture: BladeAtlasTexture) -> &mut BladeAtlasTexture {
        let list = &mut self.storage[texture.id.kind];
        let index = list.free_list.pop().unwrap_or(list.textures.len());
        texture.id.index = index as u32;
        self.initializations.push(texture.id);
        if index == list.textures.len() {
            list.textures.push(None);
        }
        list.textures[index].insert(texture)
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

        // Nothing new to draw with, as in most frames: no pass for it.
        if self.uploads.is_empty() {
            let left = self.staged.drain(..).map(|buffer| (buffer, None));
            self.copying.extend(left);
            return;
        }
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
        let copied = self.staged.drain(..).map(|buffer| (buffer, None));
        self.copying.extend(copied);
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

/// A texture's size, unless one tile needs more.
const DEFAULT_ATLAS_SIZE: Size<DevicePixels> = Size {
    width: DevicePixels(1024),
    height: DevicePixels(1024),
};

struct BladeAtlasTexture {
    id: AtlasTextureId,
    room: Shelves,
    raw: gpu::Texture,
    raw_view: gpu::TextureView,
    format: gpu::TextureFormat,
    live_atlas_keys: u32,
}

impl BladeAtlasTexture {
    /// One with room for `min_size`, not in the atlas yet
    /// ([`BladeAtlasState::add_texture`] gives it its index).
    fn new(gpu: &gpu::Context, min_size: Size<DevicePixels>, kind: AtlasTextureKind) -> Self {
        let size = min_size.max(&DEFAULT_ATLAS_SIZE);
        let format = match kind {
            AtlasTextureKind::Monochrome => gpu::TextureFormat::R8Unorm,
            AtlasTextureKind::Polychrome => gpu::TextureFormat::Bgra8Unorm,
            AtlasTextureKind::PolychromeHdr => gpu::TextureFormat::Rgba16Float,
        };
        let raw = gpu.create_texture(gpu::TextureDesc {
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
            usage: gpu::TextureUsage::COPY | gpu::TextureUsage::RESOURCE,
            external: None,
        });
        let raw_view = gpu.create_texture_view(
            raw,
            gpu::TextureViewDesc {
                name: "",
                format,
                dimension: gpu::ViewDimension::D2,
                subresources: &Default::default(),
            },
        );
        Self {
            id: AtlasTextureId { index: 0, kind },
            room: Shelves::new(size),
            format,
            raw,
            raw_view,
            live_atlas_keys: 0,
        }
    }

    fn allocate(&mut self, size: Size<DevicePixels>) -> Option<AtlasTile> {
        let origin = self.room.take(size)?;
        let tile = AtlasTile {
            texture_id: self.id,
            // Its place, which no other tile in the texture has.
            tile_id: TileId((origin.y.0 as u32) << 16 | origin.x.0 as u32),
            padding: 0,
            bounds: Bounds { origin, size },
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

/// Whether a texture that's `most` pixels a side at most has room for `size`.
fn fits(size: Size<DevicePixels>, most: u32) -> bool {
    let sides = 1..=most as i32;
    sides.contains(&size.width.into()) && sides.contains(&size.height.into())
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
            let state = atlas.state.lock();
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
        assert_eq!(atlas.state.lock().retired.len(), 1);
        assert_eq!(gpu.wait_for(&sync_point, 10_000), Ok(true));
        encoder.start();
        atlas.before_frame(&mut encoder);
        assert!(atlas.state.lock().retired.is_empty());
        let sync_point = gpu.submit(&mut encoder);
        assert_eq!(gpu.wait_for(&sync_point, 10_000), Ok(true));

        // Its slot takes the next texture.
        let d = insert(&atlas, &glyph(4));
        assert_eq!(d.texture_id, a.texture_id);
        atlas.destroy();
        gpu.destroy_command_encoder(&mut encoder);
    }

    #[test]
    fn a_texture_made_ahead_is_used_or_goes_after_a_frame() {
        let Some(gpu) = gpu() else {
            eprintln!("no GPU: skipped");
            return;
        };
        let atlas = BladeAtlas::new(&gpu);
        atlas.get_ready();
        atlas.get_ready();
        assert_eq!(atlas.state.lock().ready.len(), 2);
        insert(&atlas, &glyph(1));
        assert_eq!(atlas.state.lock().ready.len(), 1);
        // With tiles in it, it has what it needs.
        atlas.get_ready();
        assert_eq!(atlas.state.lock().ready.len(), 1);

        let mut encoder = gpu.create_command_encoder(gpu::CommandEncoderDesc {
            name: "test",
            buffer_count: 1,
        });
        encoder.start();
        atlas.before_frame(&mut encoder);
        let sync_point = gpu.submit(&mut encoder);
        atlas.after_frame(&sync_point);
        assert!(atlas.state.lock().ready.is_empty());
        assert_eq!(gpu.wait_for(&sync_point, 10_000), Ok(true));
        atlas.destroy();
        gpu.destroy_command_encoder(&mut encoder);
    }

    #[test]
    fn a_picture_prepared_from_another_thread_is_there_for_its_frame() {
        let Some(gpu) = gpu() else {
            eprintln!("no GPU: skipped");
            return;
        };
        let atlas = Arc::new(BladeAtlas::new(&gpu));
        let size = Size {
            width: DevicePixels(1024),
            height: DevicePixels(512),
        };
        let threads: Vec<_> = (1..=4)
            .map(|at| {
                let atlas = Arc::clone(&atlas);
                std::thread::spawn(move || atlas.prepare(&glyph(at), size, &[0; 1024 * 512]))
            })
            .collect();
        for thread in threads {
            thread.join().unwrap();
        }
        // Two to a texture, though all came at once.
        assert_eq!(atlas.state.lock().initializations.len(), 2);
        for at in 1..=4 {
            let found = atlas.get_or_insert_with(&glyph(at), &mut || panic!("made again"));
            assert!(found.unwrap().is_some());
        }

        let mut encoder = gpu.create_command_encoder(gpu::CommandEncoderDesc {
            name: "test",
            buffer_count: 2,
        });
        encoder.start();
        atlas.before_frame(&mut encoder);
        // One that comes while a frame is drawn waits for the next, and so
        // does its buffer.
        atlas.prepare(&glyph(5), size, &[0; 1024 * 512]);
        let sync_point = gpu.submit(&mut encoder);
        atlas.after_frame(&sync_point);
        assert!(gpu.wait_for(&sync_point, !0).unwrap());
        encoder.start();
        atlas.before_frame(&mut encoder);
        {
            let state = atlas.state.lock();
            assert!(state.staged.is_empty());
            assert_eq!(state.copying.len(), 1);
            assert!(state.uploads.is_empty());
        }
        let sync_point = gpu.submit(&mut encoder);
        atlas.after_frame(&sync_point);
        assert!(gpu.wait_for(&sync_point, !0).unwrap());
        atlas.destroy();
        gpu.destroy_command_encoder(&mut encoder);
    }
}
