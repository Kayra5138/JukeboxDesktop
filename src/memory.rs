//! What the app does to keep its memory down where it works through many pictures at once (the
//! covers of a library read the first time, a recap's): how many are decoded side by side, and
//! the memory they took given back to the system once they are let go.
//!
//! A first run in a new data folder held 347–375 MB on the glass theme's Library, a warm
//! one 277. The covers were decoded on every core at once (seventeen pictures of up to a few
//! megapixels, each with its encoded bytes and a copy beside it), and glibc's allocator kept the
//! freed pictures' memory in its arenas: once a few megabytes had been freed it raised the size
//! it hands out of its own heap to match and stopped giving the top of the heap back, so the
//! first run stayed ninety megabytes above every later one for as long as it was open
//! (scripts/memory.sh --fresh).

use std::sync::LazyLock;

/// How many pictures are decoded side by side: enough that a first run's covers are made in a
/// second or so in the background (988 covers: 0.5 s on seventeen threads, 1.3 s on four), few
/// enough that a few megapixels each is tens of megabytes and not hundreds.
const DECODERS: usize = 4;

static POOL: LazyLock<Option<rayon::ThreadPool>> = LazyLock::new(|| {
    rayon::ThreadPoolBuilder::new().num_threads(DECODERS).thread_name(|n| format!("decoding-{n}")).build().ok()
});

/// Runs [work] (a `par_iter` over pictures) on the few threads pictures are decoded on, rather
/// than on one for every core; on the thread that asks where they cannot be had.
pub fn decoding<R: Send>(work: impl FnOnce() -> R + Send) -> R {
    match POOL.as_ref() {
        Some(pool) => pool.install(work),
        None => work(),
    }
}

/// Has glibc give memory back as it is freed: a block larger than 128 KB (a decoded picture, a
/// backup read whole) is always mapped on its own and unmapped when let go, and the top of each
/// heap is trimmed past 128 KB free. Left to itself glibc raises both as soon as a large block is
/// freed, after which every picture is carved out of a heap that never shrinks (a first run's
/// covers: 83 MB anonymous memory after them, 56 MB with this). Called once, first thing.
pub fn give_back_as_freed() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        unsafe extern "C" {
            fn mallopt(param: std::ffi::c_int, value: std::ffi::c_int) -> std::ffi::c_int;
        }
        // glibc's malloc.h: M_TRIM_THRESHOLD; setting it also fixes the mapping threshold at its
        // 128 KB default rather than letting it grow.
        const M_TRIM_THRESHOLD: std::ffi::c_int = -1;
        // SAFETY: mallopt only changes the allocator's thresholds; it is called before any thread
        // of the app's own is started.
        unsafe {
            mallopt(M_TRIM_THRESHOLD, 128 * 1024);
        }
    }
}

/// Gives the memory freed since back to the system, once a run of large buffers (decoded
/// pictures) has been let go: glibc keeps what is freed in each thread's arena for that thread
/// to reuse, and a thread that decoded pictures once holds their size from then on. Elsewhere the
/// allocator gives large blocks back as they are freed, and this does nothing.
pub fn give_back() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        unsafe extern "C" {
            fn malloc_trim(pad: usize) -> std::ffi::c_int;
        }
        // SAFETY: malloc_trim takes the allocator's own locks and only returns free pages.
        unsafe {
            malloc_trim(0);
        }
    }
}
