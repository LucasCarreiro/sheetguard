use std::collections::BTreeMap;
use std::num::NonZeroUsize;
use std::ops::ControlFlow;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;

pub fn in_order<T: Send, R: Send, W>(
    threads: NonZeroUsize,
    items: impl Iterator<Item = T> + Send,
    worker: impl Fn() -> W + Sync,
    work: impl Fn(&mut W, T) -> R + Sync,
    mut merge: impl FnMut(R) -> ControlFlow<()> + Send,
) {
    let mut items = items.peekable();
    let Some(first) = items.next() else { return };
    if threads.get() == 1 || items.peek().is_none() {
        let mut worker = worker();
        let _ = std::iter::once(first)
            .chain(items)
            .try_for_each(|item| merge(work(&mut worker, item)));
        return;
    }
    let items = Mutex::new(std::iter::once(first).chain(items).enumerate());
    let queue = Queue::new(threads.get(), merge);
    let run = || {
        let _guard = StopOnPanic(&queue);
        let mut worker = worker();
        while !queue.is_stopped() {
            let Some((turn, item)) = lock(&items).next() else {
                return;
            };
            queue.deliver(turn, work(&mut worker, item));
        }
    };
    thread::scope(|scope| {
        for _ in 1..threads.get() {
            if thread::Builder::new().spawn_scoped(scope, run).is_err() {
                break;
            }
        }
        run();
    });
}

struct Queue<R, M> {
    limit: usize,
    state: Mutex<State<R>>,
    moved: Condvar,
    merge: Mutex<M>,
}

struct State<R> {
    turn: usize,
    waiting: BTreeMap<usize, R>,
    is_merging: bool,
    is_stopped: bool,
}

impl<R, M: FnMut(R) -> ControlFlow<()>> Queue<R, M> {
    fn new(limit: usize, merge: M) -> Self {
        Self {
            limit,
            state: Mutex::new(State {
                turn: 0,
                waiting: BTreeMap::new(),
                is_merging: false,
                is_stopped: false,
            }),
            moved: Condvar::new(),
            merge: Mutex::new(merge),
        }
    }

    fn deliver(&self, turn: usize, result: R) {
        let is_blocked = |state: &mut State<R>| {
            state.waiting.len() >= self.limit && state.turn != turn && !state.is_stopped
        };
        let mut state = self
            .moved
            .wait_while(lock(&self.state), is_blocked)
            .unwrap_or_else(PoisonError::into_inner);
        state.waiting.insert(turn, result);
        if state.is_merging {
            return;
        }
        state.is_merging = true;
        while !state.is_stopped
            && let Some(result) = state.take_next()
        {
            drop(state);
            self.moved.notify_all();
            let flow = lock(&self.merge)(result);
            state = lock(&self.state);
            state.is_stopped |= flow.is_break();
        }
        state.is_merging = false;
        drop(state);
        self.moved.notify_all();
    }
}

impl<R, M> Queue<R, M> {
    fn is_stopped(&self) -> bool {
        lock(&self.state).is_stopped
    }

    fn stop(&self) {
        lock(&self.state).is_stopped = true;
        self.moved.notify_all();
    }
}

impl<R> State<R> {
    fn take_next(&mut self) -> Option<R> {
        let result = self.waiting.remove(&self.turn)?;
        self.turn += 1;
        Some(result)
    }
}

struct StopOnPanic<'a, R, M>(&'a Queue<R, M>);

impl<R, M> Drop for StopOnPanic<'_, R, M> {
    fn drop(&mut self) {
        if thread::panicking() {
            self.0.stop();
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    fn threads(count: usize) -> NonZeroUsize {
        NonZeroUsize::new(count).unwrap()
    }

    fn uneven(_: &mut (), item: u64) -> u64 {
        thread::sleep(Duration::from_micros(item * 7919 % 13 * 40));
        item
    }

    #[test]
    fn merges_in_the_order_of_the_items() {
        for count in [1, 2, 3, 8] {
            for items in [0, 1, 2, 100] {
                let mut merged = Vec::new();
                in_order(
                    threads(count),
                    0..items,
                    || (),
                    uneven,
                    |item| {
                        merged.push(item);
                        ControlFlow::Continue(())
                    },
                );
                assert!(merged.into_iter().eq(0..items), "{count} threads");
            }
        }
    }

    #[test]
    fn stops_where_the_merge_says_so() {
        for count in [1, 2, 8] {
            let mut merged = Vec::new();
            in_order(
                threads(count),
                0..,
                || (),
                uneven,
                |item| {
                    merged.push(item);
                    if item == 40 {
                        ControlFlow::Break(())
                    } else {
                        ControlFlow::Continue(())
                    }
                },
            );
            assert!(merged.into_iter().eq(0..=40), "{count} threads");
        }
    }

    #[test]
    fn keeps_few_results_when_one_item_is_slow() {
        let count = 4;
        let started = AtomicUsize::new(0);
        let work = |_: &mut (), item: usize| {
            started.fetch_add(1, Ordering::SeqCst);
            if item == 0 {
                thread::sleep(Duration::from_millis(100));
            }
        };
        let mut before_the_first = None;
        in_order(
            threads(count),
            0..1_000,
            || (),
            work,
            |()| {
                before_the_first.get_or_insert_with(|| started.load(Ordering::SeqCst));
                ControlFlow::Continue(())
            },
        );
        assert!(before_the_first.unwrap() <= 2 * count + 1);
    }

    #[test]
    fn a_panic_reaches_the_caller_instead_of_blocking_the_others() {
        for bad in [0, 5] {
            let result = catch_unwind(AssertUnwindSafe(|| {
                in_order(
                    threads(3),
                    0..500,
                    || (),
                    |_, item| assert_ne!(item, bad),
                    |()| ControlFlow::Continue(()),
                );
            }));
            assert!(result.is_err());
        }
    }
}
