//! A tiny thread pool.
//!
//! The only shape needed is "hand a batch of like work to N threads", and none of the
//! rest of rayon gets used, so this is written by hand on std::thread::scope. Scoped
//! threads can borrow stack data directly, with no need to wrap every repo in an Arc.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::thread;

/// Default concurrency: local git calls are a mix of CPU and file IO, so follow the
/// core count.
pub fn default_jobs() -> usize {
    thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
}

/// Default concurrency for network operations. Deliberately not tied to the core count:
/// the bottleneck here is how many connections open to the same host, and opening too
/// many gains nothing while inviting rate limits from the likes of GitHub.
pub fn default_net_jobs() -> usize {
    8
}

/// The most concurrent git processes this process can actually afford.
///
/// Every one of them costs three pipes plus the descriptors git opens for itself, and the
/// ceiling is far lower than people expect on macOS: a process launched from Finder or
/// launchd — which is to say the app, rather than a shell — inherits `RLIMIT_NOFILE` of
/// 256, where a Terminal gets a soft limit in the hundreds of thousands. Past the ceiling
/// spawning fails, and a failed spawn is a repository that silently drops out of the scan.
///
/// Budgeting four descriptors per job and leaving 32 for everything else is deliberately
/// conservative; being one thread slower is not a cost anybody notices, and losing a
/// repository from the listing is.
#[cfg(unix)]
pub fn max_jobs() -> usize {
    #[repr(C)]
    struct RLimit {
        cur: u64,
        max: u64,
    }
    extern "C" {
        fn getrlimit(resource: i32, rlim: *mut RLimit) -> i32;
    }
    const RLIMIT_NOFILE: i32 = if cfg!(target_os = "macos") { 8 } else { 7 };

    let mut lim = RLimit { cur: 0, max: 0 };
    // SAFETY: the kernel writes exactly an RLimit through the pointer, and the result is
    // only read once the call reports success.
    if unsafe { getrlimit(RLIMIT_NOFILE, &mut lim as *mut RLimit) } != 0 {
        return usize::MAX;
    }
    let budget = (lim.cur.saturating_sub(32) / 4) as usize;
    budget.max(2)
}

#[cfg(not(unix))]
pub fn max_jobs() -> usize {
    // Windows has no comparable per-process descriptor ceiling to hit here.
    usize::MAX
}

/// Parallel map; results come back in input order.
pub fn map<T, R, F>(items: &[T], jobs: usize, f: F) -> Vec<R>
where
    T: Sync,
    R: Send,
    F: Fn(&T) -> R + Sync,
{
    let n = items.len();
    if n == 0 {
        return Vec::new();
    }
    if n == 1 || jobs <= 1 {
        return items.iter().map(&f).collect();
    }

    let workers = jobs.min(n);
    let next = AtomicUsize::new(0);
    let collected: Mutex<Vec<(usize, R)>> = Mutex::new(Vec::with_capacity(n));

    thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= n {
                    break;
                }
                let r = f(&items[i]);
                // The lock covers a single push; the real work all happens outside it
                if let Ok(mut guard) = collected.lock() {
                    guard.push((i, r));
                }
            });
        }
    });

    let mut out = collected.into_inner().unwrap_or_else(|e| e.into_inner());
    out.sort_by_key(|(i, _)| *i);
    out.into_iter().map(|(_, r)| r).collect()
}

/// Run in parallel without collecting results — the closure decides how to emit.
///
/// Batch pull/push goes through here: each repo prints its own JSON the moment it
/// finishes, because the GUI refreshes its progress bar as results arrive, and holding
/// everything back to dump at the end would render the progress bar useless.
pub fn for_each<T, F>(items: &[T], jobs: usize, f: F)
where
    T: Sync,
    F: Fn(&T) + Sync,
{
    let n = items.len();
    if n == 0 {
        return;
    }
    if n == 1 || jobs <= 1 {
        items.iter().for_each(&f);
        return;
    }

    let workers = jobs.min(n);
    let next = AtomicUsize::new(0);
    thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= n {
                    break;
                }
                f(&items[i]);
            });
        }
    });
}
