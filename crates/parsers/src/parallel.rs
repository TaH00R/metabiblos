//! Spreads independent pages over a few threads and returns the results in order.

use std::{
    panic::resume_unwind,
    sync::atomic::{AtomicUsize, Ordering},
    time::Duration,
};

/// More threads would mostly cost memory, which one import has a fixed amount of.
pub const MAX_THREADS: usize = 4;

/// Calls `step` for `0..count`. Each thread has its own state, made by `start`, for caches that cannot
/// be shared. Works on the current thread where no other can be started.
pub(crate) fn ordered<S, T: Send>(
    count: usize,
    start: impl Fn() -> S + Sync,
    step: impl Fn(&mut S, usize) -> T + Sync,
    tick: &mut dyn FnMut(f32),
) -> Vec<T> {
    let threads = std::thread::available_parallelism().map_or(1, usize::from).clamp(1, MAX_THREADS);
    spread(threads.min(count), count, start, step, tick)
}

fn spread<S, T: Send>(
    threads: usize,
    count: usize,
    start: impl Fn() -> S + Sync,
    step: impl Fn(&mut S, usize) -> T + Sync,
    tick: &mut dyn FnMut(f32),
) -> Vec<T> {
    let next = AtomicUsize::new(0);
    let work = || {
        let mut state = start();
        let mut out = vec![];
        loop {
            let at = next.fetch_add(1, Ordering::Relaxed);
            if at >= count {
                return out;
            }
            out.push((at, step(&mut state, at)));
        }
    };
    let mut done: Vec<(usize, T)> = Vec::with_capacity(count);
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..if threads > 1 { threads } else { 0 })
            .filter_map(|_| std::thread::Builder::new().spawn_scoped(scope, work).ok())
            .collect();
        if workers.is_empty() {
            let mut state = start();
            for at in 0..count {
                tick(at as f32 / count as f32);
                done.push((at, step(&mut state, at)));
            }
        }
        while workers.iter().any(|w| !w.is_finished()) {
            tick((next.load(Ordering::Relaxed) as f32 / count as f32).min(1.0));
            std::thread::sleep(Duration::from_millis(5));
        }
        for worker in workers {
            done.append(&mut worker.join().unwrap_or_else(|panic| resume_unwind(panic)));
        }
    });
    done.sort_unstable_by_key(|(at, _)| *at);
    done.into_iter().map(|(_, value)| value).collect()
}

#[cfg(test)]
mod tests {
    use super::spread;

    #[test]
    fn every_result_arrives_in_order_with_any_number_of_threads() {
        for threads in [0, 1, 2, 4] {
            for count in [0, 1, 100] {
                let out = spread(threads, count, || 0, |_, i| i * 2, &mut |_| {});
                assert_eq!(out, (0..count).map(|i| i * 2).collect::<Vec<_>>(), "{threads} threads");
            }
        }
    }
}
