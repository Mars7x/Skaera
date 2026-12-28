//! What decoding a picture may take.

use std::time::Duration;

/// [`Limits::memory`] by default.
pub(crate) const DEFAULT_MEMORY: u64 = 2 << 30;

/// How many workers, and what each may take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// The most workers at once. By default one fewer than the CPU's cores,
    /// at most four.
    pub workers: usize,
    /// The bytes each worker's decoders may map (`RLIMIT_AS`, on top of the
    /// program and fonts already mapped), and the most a picture's pixels
    /// may take. 2 GiB by default: a 100-megapixel photo decodes in about
    /// 1.2 GiB.
    pub memory: u64,
    /// How long a worker has for one picture before it's killed. 10 s by
    /// default.
    pub timeout: Duration,
    /// The biggest encoded picture sent to a worker. 256 MiB by default.
    pub max_input: u64,
}

impl Default for Limits {
    fn default() -> Self {
        let cores = std::thread::available_parallelism().map_or(2, |n| n.get());
        Self {
            workers: cores.saturating_sub(1).clamp(1, 4),
            memory: DEFAULT_MEMORY,
            timeout: Duration::from_secs(10),
            max_input: 256 << 20,
        }
    }
}
