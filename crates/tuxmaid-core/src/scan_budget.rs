//! The process-wide budget of worker threads and directory descriptors that every engine walk
//! (and any hashing pool) draws from.
//!
//! A request asks for up to `wanted` workers, each of which may hold `per_worker` descriptors.
//! Requests are served strictly in arrival order (FIFO): the request at the head of the queue
//! takes as many workers as are free and fit the free descriptors — at least one, at most what it
//! asked for — and only then can the next request be served. A grant is returned when it is
//! dropped. So:
//!
//! - the number of engine workers in the process never exceeds [`Capacity::workers`], and the
//!   descriptors they may hold never exceed [`Capacity::descriptors`], however many requests run;
//! - there is no deadlock: a grant never waits for another grant (callers must not request a
//!   second grant while holding one), and every grant is released when its walk ends;
//! - there is no starvation: requests are served in order and a request never waits for more
//!   than one free worker;
//! - a waiting request can be cancelled, and is then removed from the queue without ever starting;
//! - a request that could not run even alone (the budget is smaller than one worker's
//!   descriptors) is refused at once with [`BudgetError::Insufficient`] instead of waiting forever.
//!
//! The capacity leaves one CPU of the process's affinity mask to the interface and keeps a
//! reserve of descriptors for everything else the application opens. That makes it unlikely the
//! scan competes with the interface for every CPU; it does not give the interface a core of its
//! own — the kernel schedules threads, not this budget.

use std::collections::VecDeque;
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::Duration;

use crate::cancellation::CancellationToken;

/// Descriptors kept back for the rest of the application (windows, fonts, sockets, files it
/// opens later) when the process budget is set up.
pub const DESCRIPTOR_RESERVE: u64 = 128;

/// How long a waiting request sleeps before it looks at its cancellation token again.
const CANCELLATION_POLL: Duration = Duration::from_millis(20);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capacity {
    pub workers: usize,
    pub descriptors: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BudgetError {
    /// The request was cancelled before it got its workers.
    Cancelled,
    /// Not even one worker fits: `needed` descriptors per worker, `capacity` in the budget.
    Insufficient { needed: u64, capacity: u64 },
}

struct State {
    workers: usize,
    descriptors: u64,
    waiting: VecDeque<u64>,
    next_ticket: u64,
    peak_workers_in_use: usize,
}

pub struct ResourceBudget {
    capacity: Capacity,
    state: Mutex<State>,
    changed: Condvar,
}

impl ResourceBudget {
    pub fn new(capacity: Capacity) -> Self {
        Self {
            capacity,
            state: Mutex::new(State {
                workers: capacity.workers,
                descriptors: capacity.descriptors,
                waiting: VecDeque::new(),
                next_ticket: 0,
                peak_workers_in_use: 0,
            }),
            changed: Condvar::new(),
        }
    }

    pub fn capacity(&self) -> Capacity {
        self.capacity
    }

    /// The most workers granted at the same time since the budget was created.
    pub fn peak_workers_in_use(&self) -> usize {
        self.lock().peak_workers_in_use
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Wait (in arrival order) for up to `wanted` workers of `per_worker` descriptors each.
    pub fn acquire(
        &self,
        wanted: usize,
        per_worker: u64,
        cancellation: Option<&CancellationToken>,
    ) -> Result<Grant<'_>, BudgetError> {
        let per_worker = per_worker.max(1);
        if self.capacity.workers == 0 || per_worker > self.capacity.descriptors {
            return Err(BudgetError::Insufficient {
                needed: per_worker,
                capacity: self.capacity.descriptors,
            });
        }
        let mut state = self.lock();
        let ticket = state.next_ticket;
        state.next_ticket += 1;
        state.waiting.push_back(ticket);
        loop {
            if cancellation.is_some_and(CancellationToken::is_cancelled) {
                state.waiting.retain(|waiting| *waiting != ticket);
                drop(state);
                self.changed.notify_all();
                return Err(BudgetError::Cancelled);
            }
            if state.waiting.front() == Some(&ticket)
                && state.workers >= 1
                && state.descriptors >= per_worker
            {
                let fitting = (state.descriptors / per_worker) as usize;
                let workers = wanted.max(1).min(state.workers).min(fitting);
                state.workers -= workers;
                state.descriptors -= workers as u64 * per_worker;
                state.waiting.pop_front();
                let in_use = self.capacity.workers - state.workers;
                state.peak_workers_in_use = state.peak_workers_in_use.max(in_use);
                drop(state);
                self.changed.notify_all();
                return Ok(Grant {
                    budget: self,
                    workers,
                    descriptors: workers as u64 * per_worker,
                });
            }
            state = self
                .changed
                .wait_timeout(state, CANCELLATION_POLL)
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .0;
        }
    }
}

/// Workers and descriptors taken from a [`ResourceBudget`]; returned when dropped.
pub struct Grant<'a> {
    budget: &'a ResourceBudget,
    workers: usize,
    descriptors: u64,
}

impl Grant<'_> {
    /// The workers this request may run (at least one).
    pub fn workers(&self) -> usize {
        self.workers
    }
}

impl Drop for Grant<'_> {
    fn drop(&mut self) {
        let mut state = self.budget.lock();
        state.workers += self.workers;
        state.descriptors += self.descriptors;
        drop(state);
        self.budget.changed.notify_all();
    }
}

/// The CPUs this process may run on (its affinity mask, which `available_parallelism` reads).
pub fn available_cpus() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get())
}

/// The worker count a scan asks for, before the budget caps it: `TUXMAID_SCAN_WORKERS` (a number,
/// `half` for half the available CPUs or `all-but-one`) when set, for measurements and testers;
/// otherwise `default`. Always at least one; never more than the CPUs available to the process.
pub fn requested_workers(cpus: usize, default: usize) -> usize {
    let cpus = cpus.max(1);
    let wanted = match std::env::var("TUXMAID_SCAN_WORKERS").ok().as_deref() {
        Some("half") => cpus / 2,
        Some("all-but-one") => cpus.saturating_sub(1),
        Some(number) => number.parse().unwrap_or(default),
        None => default,
    };
    wanted.clamp(1, cpus)
}

/// Lower the scheduling priority of the calling scan or hashing worker thread, if
/// `TUXMAID_SCAN_NICE` (1–19) or `TUXMAID_SCAN_IOPRIO` (`low`: best-effort level 7, `idle`) ask
/// for it. Only this thread changes (Linux applies `setpriority` and `ioprio_set` per thread id);
/// lowering one's own priority needs no privilege, and a refusal is ignored: the scan then runs
/// at normal priority. Never called on the interface thread.
pub fn lower_worker_priority() {
    // SAFETY: gettid has no preconditions.
    let thread = unsafe { libc::syscall(libc::SYS_gettid) } as libc::id_t;
    if let Some(nice) = std::env::var("TUXMAID_SCAN_NICE")
        .ok()
        .and_then(|value| value.parse::<i32>().ok())
        .filter(|nice| (1..=19).contains(nice))
    {
        // SAFETY: setpriority on this thread's own id; it only lowers its priority.
        unsafe {
            libc::setpriority(libc::PRIO_PROCESS, thread, nice);
        }
    }
    const IOPRIO_WHO_PROCESS: libc::c_long = 1;
    const IOPRIO_CLASS_SHIFT: libc::c_long = 13;
    let ioprio = match std::env::var("TUXMAID_SCAN_IOPRIO").ok().as_deref() {
        Some("low") => Some((2 << IOPRIO_CLASS_SHIFT) | 7),
        Some("idle") => Some(3 << IOPRIO_CLASS_SHIFT),
        _ => None,
    };
    if let Some(ioprio) = ioprio {
        // SAFETY: ioprio_set on this thread's own id with a best-effort or idle class, which
        // only lowers its I/O priority.
        unsafe {
            libc::syscall(
                libc::SYS_ioprio_set,
                IOPRIO_WHO_PROCESS,
                thread as libc::c_long,
                ioprio,
            );
        }
    }
}

/// The process's soft descriptor limit and the descriptors open right now.
fn descriptor_situation() -> (u64, u64) {
    let mut limit = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: `limit` is a valid out-pointer for getrlimit.
    let soft = if unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) } == 0 {
        limit.rlim_cur
    } else {
        0
    };
    let open = std::fs::read_dir("/proc/self/fd").map_or(soft, |dir| dir.count() as u64);
    (soft, open)
}

/// The capacity for `cpus` CPUs, a soft limit of `soft_limit` descriptors and `open` in use.
pub fn capacity_for(cpus: usize, soft_limit: u64, open: u64) -> Capacity {
    Capacity {
        // One CPU left to the interface; a single-CPU machine still gets one worker.
        workers: cpus.saturating_sub(1).max(1),
        descriptors: soft_limit.saturating_sub(open.saturating_add(DESCRIPTOR_RESERVE)),
    }
}

/// When the budget cannot hold one parallel worker, measurements run the sequential walk, one at
/// a time: two of them together could exhaust what one of them fits in.
static LOW_RESOURCE_GATE: Mutex<()> = Mutex::new(());

/// Wait (cancellably) for the low-resource gate. Holding the returned guard is the right to run
/// one sequential measurement in low-resource mode.
pub fn low_resource_turn(
    cancellation: Option<&CancellationToken>,
) -> Result<std::sync::MutexGuard<'static, ()>, BudgetError> {
    loop {
        if cancellation.is_some_and(CancellationToken::is_cancelled) {
            return Err(BudgetError::Cancelled);
        }
        match LOW_RESOURCE_GATE.try_lock() {
            Ok(guard) => return Ok(guard),
            Err(std::sync::TryLockError::Poisoned(poisoned)) => return Ok(poisoned.into_inner()),
            Err(std::sync::TryLockError::WouldBlock) => std::thread::sleep(CANCELLATION_POLL),
        }
    }
}

static PROCESS_BUDGET: OnceLock<ResourceBudget> = OnceLock::new();

/// The budget every engine walk of this process draws from, set up on first use.
pub fn process_budget() -> &'static ResourceBudget {
    PROCESS_BUDGET.get_or_init(|| {
        let (soft, open) = descriptor_situation();
        ResourceBudget::new(capacity_for(available_cpus(), soft, open))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    fn budget(workers: usize, descriptors: u64) -> ResourceBudget {
        ResourceBudget::new(Capacity {
            workers,
            descriptors,
        })
    }

    #[test]
    fn grants_never_exceed_the_capacity() {
        let b = budget(6, 10_000);
        let first = b.acquire(4, 100, None).unwrap();
        assert_eq!(first.workers(), 4);
        let second = b.acquire(4, 100, None).unwrap();
        assert_eq!(second.workers(), 2, "only what is free");
        drop((first, second));
        assert_eq!(b.acquire(6, 100, None).unwrap().workers(), 6);
        assert_eq!(b.peak_workers_in_use(), 6);
    }

    #[test]
    fn descriptors_limit_the_workers_of_a_grant() {
        let b = budget(8, 350);
        assert_eq!(b.acquire(8, 100, None).unwrap().workers(), 3);
    }

    #[test]
    fn a_request_that_cannot_run_even_alone_is_refused_at_once() {
        let b = budget(8, 50);
        assert_eq!(
            b.acquire(1, 100, None).err(),
            Some(BudgetError::Insufficient {
                needed: 100,
                capacity: 50
            })
        );
    }

    #[test]
    fn an_exhausted_budget_makes_a_request_wait_and_a_cancelled_one_never_start() {
        let b = Arc::new(budget(2, 10_000));
        let held = b.acquire(2, 10, None).unwrap();
        let token = CancellationToken::new();
        let started = Arc::new(AtomicUsize::new(0));
        let waiter = {
            let (b, token, started) = (b.clone(), token.clone(), started.clone());
            std::thread::spawn(move || {
                let result = b.acquire(1, 10, Some(&token));
                if result.is_ok() {
                    started.fetch_add(1, Ordering::SeqCst);
                }
                result.err()
            })
        };
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(started.load(Ordering::SeqCst), 0, "no worker is free");
        token.cancel();
        assert_eq!(waiter.join().unwrap(), Some(BudgetError::Cancelled));
        drop(held);
        // The cancelled request left the queue: the next one is served at once.
        assert_eq!(b.acquire(2, 10, None).unwrap().workers(), 2);
    }

    #[test]
    fn many_concurrent_requests_never_exceed_the_capacity_and_all_finish() {
        let b = Arc::new(budget(3, 10_000));
        let in_use = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let handles: Vec<_> = (0..16)
            .map(|i| {
                let (b, in_use, peak) = (b.clone(), in_use.clone(), peak.clone());
                std::thread::spawn(move || {
                    let grant = b.acquire(1 + i % 4, 10, None).unwrap();
                    let now = in_use.fetch_add(grant.workers(), Ordering::SeqCst) + grant.workers();
                    peak.fetch_max(now, Ordering::SeqCst);
                    std::thread::sleep(Duration::from_millis(5));
                    in_use.fetch_sub(grant.workers(), Ordering::SeqCst);
                })
            })
            .collect();
        for handle in handles {
            handle.join().unwrap();
        }
        assert!(peak.load(Ordering::SeqCst) <= 3);
        assert_eq!(b.peak_workers_in_use(), 3);
    }

    #[test]
    fn requests_are_served_in_arrival_order() {
        let b = Arc::new(budget(1, 10_000));
        let held = b.acquire(1, 10, None).unwrap();
        let order = Arc::new(Mutex::new(Vec::new()));
        let mut handles = Vec::new();
        for i in 0..5 {
            let (b, order) = (b.clone(), order.clone());
            handles.push(std::thread::spawn(move || {
                let _grant = b.acquire(1, 10, None).unwrap();
                order.lock().unwrap().push(i);
            }));
            // Each request enters the queue before the next one is made.
            std::thread::sleep(Duration::from_millis(30));
        }
        drop(held);
        for handle in handles {
            handle.join().unwrap();
        }
        assert_eq!(*order.lock().unwrap(), vec![0, 1, 2, 3, 4]);
    }

    #[test]
    fn capacity_leaves_a_cpu_and_a_descriptor_reserve() {
        assert_eq!(capacity_for(1, 1024, 50).workers, 1);
        assert_eq!(capacity_for(4, 1024, 50).workers, 3);
        assert_eq!(capacity_for(20, 1024, 50).descriptors, 1024 - 50 - 128);
        assert_eq!(capacity_for(4, 128, 50).descriptors, 0);
    }
}
