//! Scoped-thread map. Results are placed by index, so they never depend on the thread count.
use std::sync::atomic::{AtomicUsize, Ordering};

pub fn pmap<T: Send, F: Fn(usize) -> T + Sync>(n: usize, threads: usize, f: F) -> Vec<T> {
    let threads = threads.clamp(1, n.max(1));
    if threads == 1 {
        return (0..n).map(&f).collect();
    }
    const CHUNK: usize = 4;
    let next = AtomicUsize::new(0);
    let parts: Vec<Vec<(usize, T)>> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..threads)
            .map(|_| {
                s.spawn(|| {
                    let mut part = Vec::new();
                    loop {
                        let i = next.fetch_add(CHUNK, Ordering::Relaxed);
                        if i >= n {
                            break;
                        }
                        for j in i..(i + CHUNK).min(n) {
                            part.push((j, f(j)));
                        }
                    }
                    part
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().expect("worker panicked"))
            .collect()
    });
    let mut out: Vec<Option<T>> = (0..n).map(|_| None).collect();
    for (i, t) in parts.into_iter().flatten() {
        out[i] = Some(t);
    }
    out.into_iter().map(|o| o.expect("missing item")).collect()
}
