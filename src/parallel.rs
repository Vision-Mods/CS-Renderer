//! Work on many items split into runs across threads, the results kept in the items' order. The threads are a pool of
//! the plugin's own, kept for its life: spawning them anew took a few tenths of a millisecond a frame.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

/// Threads that work, the calling one included
fn threads() -> usize {
    thread::available_parallelism().map_or(1, |n| n.get())
}

/// Runs `work` on the calling thread and `helpers` more of the pool's, returning when all have finished
fn with_helpers<'a>(helpers: usize, work: impl Fn() + Sync + 'a) {
    // One fewer than the threads: the calling thread works too. Its own, not rayon's global pool, which other code
    // in the game's process could share.
    static POOL: OnceLock<Option<rayon::ThreadPool>> = OnceLock::new();
    let pool = POOL.get_or_init(|| {
        let size = threads() - 1;
        (size > 0)
            .then(|| {
                rayon::ThreadPoolBuilder::new()
                    .num_threads(size)
                    .thread_name(|n| format!("CS3D Renderer {n}"))
                    .build()
                    .ok()
            })
            .flatten()
    });
    match pool {
        Some(pool) if helpers > 0 => pool.in_place_scope(|scope| {
            for _ in 0..helpers.min(pool.current_num_threads()) {
                scope.spawn(|_| work());
            }
            work();
        }),
        _ => work(),
    }
}

/// `f` of runs of the items (with the first's index), across threads, the results in the items' order. Runs are at
/// least `min_run` items, and several to a thread, which take the next as they finish, so the faster cores take more
/// (a Mac's efficiency cores are much slower); the calling thread works too.
pub(crate) fn runs<T: Sync, R: Send>(items: &[T], min_run: usize, f: impl Fn(usize, &[T]) -> R + Sync) -> Vec<R> {
    let threads = threads();
    let run = items.len().div_ceil(threads * RUNS_PER_THREAD).max(min_run.max(1));
    if items.len() <= run {
        return vec![f(0, items)];
    }
    let chunks: Vec<&[T]> = items.chunks(run).collect();
    let next = AtomicUsize::new(0);
    // Each slot written once, by whichever thread took its run
    let results: Vec<std::sync::Mutex<Option<R>>> = (0..chunks.len()).map(|_| std::sync::Mutex::new(None)).collect();
    with_helpers(threads.min(chunks.len()) - 1, || {
        loop {
            let n = next.fetch_add(1, Ordering::Relaxed);
            let Some(items) = chunks.get(n) else { break };
            *results[n].lock().unwrap() = Some(f(n * run, items));
        }
    });
    results
        .into_iter()
        .map(|result| result.into_inner().unwrap().unwrap())
        .collect()
}

/// `f` of runs of the items (with the first's index) to change in place, across threads as `runs`, the results in
/// the items' order
pub(crate) fn runs_mut<T: Send, R: Send>(
    items: &mut [T],
    min_run: usize,
    f: impl Fn(usize, &mut [T]) -> R + Sync,
) -> Vec<R> {
    let threads = threads();
    let run = items.len().div_ceil(threads * RUNS_PER_THREAD).max(min_run.max(1));
    if items.len() <= run {
        return vec![f(0, items)];
    }
    let work: Vec<_> = items
        .chunks_mut(run)
        .map(|items| std::sync::Mutex::new((items, None)))
        .collect();
    let next = AtomicUsize::new(0);
    with_helpers(threads.min(work.len()) - 1, || {
        loop {
            let n = next.fetch_add(1, Ordering::Relaxed);
            let Some(item) = work.get(n) else { break };
            let mut item = item.lock().unwrap();
            let (items, result) = &mut *item;
            *result = Some(f(n * run, items));
        }
    });
    work.into_iter()
        .map(|item| item.into_inner().unwrap().1.unwrap())
        .collect()
}

/// `runs`, each run also given its own part of `out`, which it becomes: `size` places for each of its items, in order
/// (with the first's index in `out`), to write in place rather than moving the runs' results together after, which
/// zoomed out was much of the time
///
/// # Safety
/// `f` must write every place of its part.
pub(crate) unsafe fn runs_into<T: Sync, U: Send, R: Send>(
    items: &[T],
    out: &mut Vec<U>,
    min_run: usize,
    size: impl Fn(&T) -> usize + Sync,
    f: impl Fn(usize, &[T], usize, &mut [std::mem::MaybeUninit<U>]) -> R + Sync,
) -> Vec<R> {
    let threads = threads();
    let run = items.len().div_ceil(threads * RUNS_PER_THREAD).max(min_run.max(1));
    // Each run's share, across threads too: there can be hundreds of thousands of items
    let lens = runs(items, run, |_, chunk| chunk.iter().map(&size).sum::<usize>());
    let total = lens.iter().sum();
    out.clear();
    out.reserve(total);
    let mut work = Vec::with_capacity(lens.len());
    let (mut rest, mut at) = (&mut out.spare_capacity_mut()[..total], 0);
    for ((n, chunk), len) in items.chunks(run).enumerate().zip(lens) {
        let (part, after) = std::mem::take(&mut rest).split_at_mut(len);
        work.push(std::sync::Mutex::new((n * run, chunk, at, part, None)));
        (rest, at) = (after, at + len);
    }
    let next = AtomicUsize::new(0);
    with_helpers(threads.min(work.len()).saturating_sub(1), || {
        while let Some(item) = work.get(next.fetch_add(1, Ordering::Relaxed)) {
            let mut item = item.lock().unwrap();
            let (first, chunk, at, part, result) = &mut *item;
            *result = Some(f(*first, chunk, *at, part));
        }
    });
    let results = work
        .into_iter()
        .map(|item| item.into_inner().unwrap().4.unwrap())
        .collect();
    // The caller's promise: every place was written
    unsafe { out.set_len(total) };
    results
}

/// `f` of each item, across threads, which take the next as they finish (in order, so the first start first)
pub(crate) fn for_each<T: Send>(items: Vec<T>, f: impl Fn(T) + Sync) {
    let helpers = threads().min(items.len()).saturating_sub(1);
    let items = std::sync::Mutex::new(items.into_iter());
    with_helpers(helpers, || {
        loop {
            // Taken and the lock let go before the work
            let next = items.lock().unwrap().next();
            match next {
                Some(item) => f(item),
                None => break,
            }
        }
    });
}

/// Runs a thread has on average
const RUNS_PER_THREAD: usize = 4;

#[cfg(test)]
mod tests {
    #[test]
    fn runs_keep_the_order() {
        let items: Vec<u32> = (0..100_000).collect();
        let sums = super::runs(&items, 100, |first, run| {
            assert_eq!(run[0] as usize, first);
            run.len()
        });
        assert_eq!(sums.iter().sum::<usize>(), items.len());
        let mut changed = items.clone();
        let firsts = super::runs_mut(&mut changed, 100, |first, run| {
            run.iter_mut().for_each(|item| *item *= 2);
            first
        });
        assert!(firsts.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(changed.iter().zip(&items).all(|(a, b)| *a == b * 2));
    }

    #[test]
    fn runs_write_their_parts_in_order() {
        // Each item i takes i % 3 places, written with i
        let items: Vec<u32> = (0..50_000).collect();
        let mut out = vec![7u32; 3];
        let counts = unsafe {
            super::runs_into(
                &items,
                &mut out,
                100,
                |&item| item as usize % 3,
                |_, run, _, places| {
                    let mut places = places.iter_mut();
                    for &item in run {
                        for _ in 0..item % 3 {
                            places.next().unwrap().write(item);
                        }
                    }
                    run.len()
                },
            )
        };
        assert_eq!(counts.iter().sum::<usize>(), items.len());
        let expected: Vec<u32> = items
            .iter()
            .flat_map(|&item| std::iter::repeat_n(item, item as usize % 3))
            .collect();
        assert_eq!(out, expected);
        let mut empty = Vec::<u32>::new();
        unsafe { super::runs_into(&items[..0], &mut empty, 100, |_| 1, |_, _, _, _| ()) };
        assert!(empty.is_empty());
    }
}
