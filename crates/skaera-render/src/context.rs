use anyhow::Context as _;
use blade_graphics as gpu;
use skaera_core::platform::ResultExt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub struct BladeContext {
    pub(super) gpu: Arc<gpu::Context>,
    /// The pipelines, shared by every window drawn with this context.
    pub(super) pipelines: std::rc::Rc<super::renderer::PipelineCache>,
    /// Set once the GPU is lost (or hung past `GPU_HANG_TIMEOUT`), for
    /// every window drawn with this context.
    pub(super) lost: Arc<AtomicBool>,
    /// The sprite atlas, shared by every window drawn with this context: a
    /// glyph or picture is rasterized and uploaded once, not once a window.
    /// Each renderer uploads what's pending before its frame, so a tile
    /// made while painting one window is there for any other.
    pub(super) atlas: Arc<super::BladeAtlas>,
}

impl BladeContext {
    pub fn new() -> anyhow::Result<Self> {
        let device_id_forced = match std::env::var("SKAERA_DEVICE_ID") {
            Ok(val) => parse_pci_id(&val)
                .context("Failed to parse device ID from `SKAERA_DEVICE_ID` environment variable")
                .log_err(),
            Err(std::env::VarError::NotPresent) => None,
            err => {
                err.context("Failed to read value of `SKAERA_DEVICE_ID` environment variable")
                    .log_err();
                None
            }
        };
        let gpu = Arc::new(
            unsafe {
                gpu::Context::init(gpu::ContextDesc {
                    // No Vulkan window surfaces on Linux; frames are
                    // handed to the compositor as dma-bufs or shared memory.
                    presentation: false,
                    validation: false,
                    // Each pass timed on the GPU, for `SKAERA_MEASUREMENTS`
                    // (the renderer's `FrameTimes`).
                    timing: skaera_core::measurements_enabled(),
                    device_id: device_id_forced.unwrap_or(0),
                    ..Default::default()
                })
            }
            .map_err(|e| anyhow::anyhow!("{e:?}"))?,
        );
        Ok(Self {
            atlas: Arc::new(super::BladeAtlas::new(&gpu)),
            pipelines: std::rc::Rc::new(super::renderer::PipelineCache::start(&gpu)),
            gpu,
            lost: Default::default(),
        })
    }

    /// Whether an opaque frame was exported by the same Vulkan adapter
    /// and driver. Import can still fail, e.g. due to memory pressure.
    pub fn supports_shared_device(&self, image: &skaera_core::SharedImage) -> bool {
        let d = image.descriptor();
        self.gpu.supports_shared_device(d.device_uuid, d.driver_uuid)
    }

    /// Whether frames can be exported as dma-bufs.
    pub fn supports_dma_buf(&self) -> bool {
        // Until we negotiate explicit sync, use completed shared-memory
        // frames on NVIDIA instead of handing over an implicit fence.
        self.gpu.supports_dma_buf() && implicit_sync_supported(&self.gpu.device_information().driver_name)
    }

    /// Whether the GPU was lost (or hung for longer than ten seconds):
    /// nothing is drawn with this context any more, and a new one is
    /// needed to draw again.
    pub fn device_lost(&self) -> bool {
        self.lost.load(Ordering::Relaxed)
    }
}

fn implicit_sync_supported(driver: &str) -> bool {
    !driver.to_ascii_lowercase().contains("nvidia")
}

#[test]
fn nvidia_uses_completed_frames_without_explicit_sync() {
    assert!(!implicit_sync_supported("NVIDIA"));
    assert!(!implicit_sync_supported("Nvidia proprietary"));
    assert!(implicit_sync_supported("radv"));
}

/// How long the CPU waits for the GPU to reach a sync point before the
/// GPU is taken as lost.
const GPU_HANG_TIMEOUT: Duration = Duration::from_secs(10);
/// A wait is made in slices this long, so a hang is reported early.
const WAIT_SLICE_MS: u32 = 500;

/// Waits until the GPU has reached `sync_point`. False when it can't: the
/// device is lost, or it hasn't got there within `GPU_HANG_TIMEOUT`. Either way `lost` is set, and from then on this
/// returns false without waiting.
pub(super) fn wait_for_gpu(
    gpu: &gpu::Context,
    sync_point: &gpu::SyncPoint,
    lost: &AtomicBool,
) -> bool {
    if lost.load(Ordering::Relaxed) {
        return false;
    }
    let started = Instant::now();
    let mut reported = false;
    loop {
        match gpu.wait_for(sync_point, WAIT_SLICE_MS) {
            Ok(true) => return true,
            Ok(false) => {}
            Err(error) => {
                log::error!("GPU lost ({error:?}): nothing more is drawn");
                lost.store(true, Ordering::Relaxed);
                return false;
            }
        }
        if !reported {
            reported = true;
            report_hang(gpu);
        }
        if started.elapsed() >= GPU_HANG_TIMEOUT {
            log::error!(
                "GPU hung for {} s: taken as lost, nothing more is drawn",
                GPU_HANG_TIMEOUT.as_secs()
            );
            lost.store(true, Ordering::Relaxed);
            return false;
        }
    }
}

fn report_hang(gpu: &gpu::Context) {
    log::error!("GPU not responding");
    if gpu.device_information().driver_name == "radv" {
        log::error!(
            "there's a known bug with amdgpu/radv, try setting SKAERA_PATH_SAMPLE_COUNT=0 as a workaround"
        );
        log::error!(
            "if that helps you're running into https://github.com/zed-industries/zed/issues/26143"
        );
    }
    log::error!("your device information is: {:?}", gpu.device_information());
}

fn parse_pci_id(id: &str) -> anyhow::Result<u32> {
    let mut id = id.trim();

    if id.starts_with("0x") || id.starts_with("0X") {
        id = &id[2..];
    }
    let is_hex_string = id.chars().all(|c| c.is_ascii_hexdigit());
    let is_4_chars = id.len() == 4;
    anyhow::ensure!(
        is_4_chars && is_hex_string,
        "Expected a 4 digit PCI ID in hexadecimal format"
    );

    u32::from_str_radix(id, 16).context("parsing PCI ID as hex")
}

#[cfg(test)]
mod tests {
    use super::{BladeContext, gpu, parse_pci_id};

    #[test]
    fn a_panic_cleans_up_the_gpu_with_memory_still_allocated() {
        let Ok(context) = BladeContext::new() else {
            eprintln!("no GPU: skipped");
            return;
        };
        assert!(context.gpu.capabilities().ray_query.is_empty());
        drop(context);
        let panicked = std::thread::spawn(|| {
            let context = BladeContext::new().unwrap();
            for memory in [gpu::Memory::Device, gpu::Memory::Download] {
                context.gpu.create_buffer(gpu::BufferDesc {
                    name: "left behind",
                    size: 0x1000,
                    memory,
                });
            }
            panic!("on purpose");
        })
        .join();
        assert!(panicked.is_err());
        assert!(BladeContext::new().is_ok());
    }

    #[test]
    fn test_parse_device_id() {
        assert!(parse_pci_id("0xABCD").is_ok());
        assert!(parse_pci_id("ABCD").is_ok());
        assert!(parse_pci_id("abcd").is_ok());
        assert!(parse_pci_id("1234").is_ok());
        assert!(parse_pci_id("123").is_err());
        assert_eq!(
            parse_pci_id(&format!("{:x}", 0x1234)).unwrap(),
            parse_pci_id(&format!("{:X}", 0x1234)).unwrap(),
        );

        assert_eq!(
            parse_pci_id(&format!("{:#x}", 0x1234)).unwrap(),
            parse_pci_id(&format!("{:#X}", 0x1234)).unwrap(),
        );
        assert_eq!(
            parse_pci_id(&format!("{:#x}", 0x1234)).unwrap(),
            parse_pci_id(&format!("{:#X}", 0x1234)).unwrap(),
        );
    }
}
