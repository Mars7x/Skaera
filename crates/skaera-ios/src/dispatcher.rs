//! Tasks on iOS's own queues: the main one for the main thread, and a shared
//! one, whose threads the system keeps, for work off it.

use async_task::Runnable;
use skaera_core::{TaskLabel, platform::PlatformDispatcher};
use std::{
    ffi::{c_int, c_void},
    ptr::NonNull,
    time::Duration,
};

/// `QOS_CLASS_USER_INITIATED`: work someone waits for.
const USER_INITIATED: isize = 0x19;
const NOW: u64 = 0;

#[repr(C)]
struct Queue {
    _private: [u8; 0],
}

// libdispatch, which every program on iOS has loaded.
unsafe extern "C" {
    static _dispatch_main_q: Queue;
    fn dispatch_get_global_queue(quality: isize, flags: usize) -> *const Queue;
    fn dispatch_async_f(queue: *const Queue, task: *mut c_void, run: extern "C" fn(*mut c_void));
    fn dispatch_after_f(
        when: u64,
        queue: *const Queue,
        task: *mut c_void,
        run: extern "C" fn(*mut c_void),
    );
    fn dispatch_time(from: u64, nanoseconds: i64) -> u64;
    fn pthread_main_np() -> c_int;
}

extern "C" fn run(task: *mut c_void) {
    if let Some(task) = NonNull::new(task.cast()) {
        // SAFETY: `into_raw` made it, and a queue runs what it's given once.
        unsafe { Runnable::<()>::from_raw(task) }.run();
    }
}

pub struct IosDispatcher;

impl PlatformDispatcher for IosDispatcher {
    fn is_main_thread(&self) -> bool {
        // SAFETY: it takes nothing.
        unsafe { pthread_main_np() != 0 }
    }

    fn dispatch(&self, runnable: Runnable, _: Option<TaskLabel>) {
        // SAFETY: the queue is the system's, and `run` takes what it's given.
        unsafe {
            let queue = dispatch_get_global_queue(USER_INITIATED, 0);
            dispatch_async_f(queue, runnable.into_raw().as_ptr().cast(), run);
        }
    }

    fn dispatch_on_main_thread(&self, runnable: Runnable) {
        // SAFETY: as above, and it runs on the main thread, where it's from.
        unsafe {
            dispatch_async_f(&raw const _dispatch_main_q, runnable.into_raw().as_ptr().cast(), run);
        }
    }

    fn dispatch_after(&self, duration: Duration, runnable: Runnable) {
        let nanoseconds = i64::try_from(duration.as_nanos()).unwrap_or(i64::MAX);
        // SAFETY: as above.
        unsafe {
            let queue = dispatch_get_global_queue(USER_INITIATED, 0);
            let when = dispatch_time(NOW, nanoseconds);
            dispatch_after_f(when, queue, runnable.into_raw().as_ptr().cast(), run);
        }
    }
}
