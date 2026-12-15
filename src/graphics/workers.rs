//! One set of workers for complete groups of scanlines. The caller also
//! processes work. On a constrained system it can do all the work alone.
use std::sync::{mpsc, Arc, Condvar, Mutex, OnceLock};

// On Windows available_parallelism can return the system-wide count
// even when the process was started on a restricted set of CPUs.
#[cfg(windows)]
fn process_limit() -> Option<usize> {
    use std::ffi::c_void;
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> *mut c_void;
        fn GetProcessAffinityMask(
            process: *mut c_void,
            process_mask: *mut usize,
            system_mask: *mut usize,
        ) -> i32;
    }
    let (mut mask, mut system) = (0, 0);
    // SAFETY: the pseudo-handle is local to this process. Both writable
    // ULONG_PTR arguments point to separate, live usize values.
    let ok = unsafe { GetProcessAffinityMask(GetCurrentProcess(), &mut mask, &mut system) };
    (ok != 0 && mask != 0).then_some(mask.count_ones() as usize)
}

pub(super) fn available() -> usize {
    shadow_limit().min(8)
}

// The more expensive per-pixel shadow filter amortizes additional workers
// on large triangles. Keep the existing limit for all lighter kernels.
pub(super) fn shadow_limit() -> usize {
    static COUNT: OnceLock<usize> = OnceLock::new();
    *COUNT.get_or_init(|| {
        let n = std::thread::available_parallelism().map_or(1, usize::from);
        #[cfg(windows)]
        let n = n.min(process_limit().unwrap_or(n));
        n.clamp(1, 16)
    })
}

#[derive(Default)]
struct Group {
    pending: Mutex<usize>,
    done: Condvar,
    failed: std::sync::atomic::AtomicBool,
}

struct Join<'a>(&'a Group);
impl Drop for Join<'_> {
    fn drop(&mut self) {
        let pending = self.0.pending.lock().unwrap();
        let _done = self.0.done.wait_while(pending, |n| *n != 0).unwrap();
    }
}

struct Ticket {
    callback: unsafe fn(*const ()),
    data: *const (),
    group: Arc<Group>,
}

// SAFETY: dispatch only shares &F for F: Sync. Every ticket counts as
// pending until dropped, and the Join guard keeps F alive until then.
unsafe impl Send for Ticket {}
impl Drop for Ticket {
    fn drop(&mut self) {
        let mut pending = self.group.pending.lock().unwrap();
        *pending -= 1;
        if *pending == 0 {
            self.group.done.notify_one();
        }
    }
}

fn pool() -> &'static [mpsc::Sender<Ticket>] {
    static POOL: OnceLock<Vec<mpsc::Sender<Ticket>>> = OnceLock::new();
    POOL.get_or_init(|| {
        (1..shadow_limit())
            .filter_map(|i| {
                let (tx, rx) = mpsc::channel::<Ticket>();
                std::thread::Builder::new()
                    .name(format!("avl-raster-{i}"))
                    .spawn(move || {
                        while let Ok(ticket) = rx.recv() {
                            // SAFETY: only dispatch constructs a ticket. The callback
                            // borrows the matching closure for at most its lifetime.
                            if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
                                (ticket.callback)(ticket.data);
                            }))
                            .is_err()
                            {
                                ticket
                                    .group
                                    .failed
                                    .store(true, std::sync::atomic::Ordering::Relaxed);
                            }
                        }
                    })
                    .ok()?;
                Some(tx)
            })
            .collect()
    })
}

// A shared callback may borrow the frame. The main thread participates,
// then joins all tickets even if the caller unwinds. The workers execute
// only raster kernels, never BASIC code or another parallel dispatch.
pub(super) fn dispatch<F: Fn() + Sync>(workers: usize, work: F) {
    if workers < 2 {
        return work();
    }
    unsafe fn invoke<F: Fn() + Sync>(ptr: *const ()) {
        // SAFETY: paired with from_ref(&work) and invoke::<F> below.
        unsafe { (&*ptr.cast::<F>())() }
    }
    let group = Arc::new(Group::default());
    let join = Join(&group);
    for sender in pool().iter().take(workers - 1) {
        *group.pending.lock().unwrap() += 1;
        // A failed send drops its ticket immediately. A worker drops its
        // ticket after invocation, including during unwinding.
        let _ = sender.send(Ticket {
            callback: invoke::<F>,
            data: std::ptr::from_ref(&work).cast(),
            group: group.clone(),
        });
    }
    work();
    drop(join);
    assert!(
        !group.failed.load(std::sync::atomic::Ordering::Relaxed),
        "raster worker panicked"
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn concurrent_frames_wait_for_their_own_workers() {
        std::thread::scope(|scope| {
            for frame in 1..=4 {
                scope.spawn(move || {
                    for _ in 0..12 {
                        let next = AtomicUsize::new(0);
                        let totals: [AtomicUsize; 73] =
                            std::array::from_fn(|_| AtomicUsize::new(0));
                        dispatch(4, || {
                            while let Some(total) = totals.get(next.fetch_add(1, Ordering::Relaxed))
                            {
                                total.fetch_add(frame, Ordering::Relaxed);
                            }
                        });
                        for value in totals {
                            assert_eq!(value.into_inner(), frame);
                        }
                    }
                });
            }
        });
    }

    #[test]
    fn caller_unwind_joins_before_releasing_borrows() {
        let caller = std::thread::current().id();
        let finished = AtomicUsize::new(0);
        let workers = pool().len().min(2);
        let result = std::panic::catch_unwind(|| {
            dispatch(3, || {
                if std::thread::current().id() == caller {
                    panic!("caller");
                }
                finished.fetch_add(1, Ordering::Relaxed);
            })
        });
        assert!(result.is_err());
        assert_eq!(finished.into_inner(), workers);
    }

    #[test]
    fn worker_unwind_releases_borrows_and_the_pool_stays_live() {
        let caller = std::thread::current().id();
        let workers = pool().len().min(2);
        if workers == 0 {
            return;
        }
        let result = std::panic::catch_unwind(|| {
            dispatch(3, || {
                if std::thread::current().id() != caller {
                    panic!("worker");
                }
            })
        });
        assert!(result.is_err());
        let next = AtomicUsize::new(0);
        dispatch(3, || {
            next.fetch_add(1, Ordering::Relaxed);
        });
        assert_eq!(next.into_inner(), workers + 1);
    }
}
