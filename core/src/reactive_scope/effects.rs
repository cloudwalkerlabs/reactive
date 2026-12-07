use super::{ActiveSignalTracker, ReactiveScope, WeakReactiveScope};
use crate::component_scope::{BoxedEffectFn, ComponentId, Effect, FnTracking};
use crate::signal::StoredSignal;
use crate::signal::stored::ReadStoredSignal;
use std::cell::RefCell;
use std::rc::{Rc, Weak};

/// Tracks the signals read by code that runs outside any effect, such as a
/// platform layout pass, and calls back when one of them changes.
///
/// Wrap that code in [`FunctionTracker::run_tracking`]. The signals read are
/// added to the tracked set, so passes that read different signals (a measure
/// and a layout, say) don't evict each other. When a tracked signal changes,
/// the set is cleared and the callback runs once; the next run starts a new
/// set. Changing the set never calls back by itself.
pub struct FunctionTracker {
    tracker: ActiveSignalTracker,
    state: Weak<FnTracking>,
    scope: WeakReactiveScope,
    owner: ComponentId,
}

impl FunctionTracker {
    pub fn run_tracking<T>(&self, f: impl FnOnce() -> T) -> T {
        let (result, accessed) = self.tracker.run_tracking(f);
        if let (Some(state), Some(scope)) = (self.state.upgrade(), self.scope.upgrade()) {
            let data = scope.0.borrow();
            if data.components.contains_key(self.owner) {
                let mut signals = state.signals.borrow_mut();
                let previous = signals.clone();
                signals.extend(accessed);
                data.dirty_signals
                    .update_subscriptions(self.owner, &previous, &signals);
            }
        }

        result
    }
}

impl ReactiveScope {
    /// The tracker stops calling back once the component is disposed.
    pub(crate) fn create_fn_tracking(
        &self,
        id: ComponentId,
        on_signal_changed: impl FnMut() + 'static,
    ) -> FunctionTracker {
        let state = Rc::new(FnTracking {
            signals: Default::default(),
            on_signal_changed: RefCell::new(Box::new(on_signal_changed)),
        });
        let weak = Rc::downgrade(&state);

        let mut data = self.0.borrow_mut();
        if let Some(component) = data.components.get_mut(id) {
            component.fn_trackings.push(state);
        }

        FunctionTracker {
            tracker: data.active_signal_tracker.clone(),
            state: weak,
            scope: self.downgrade(),
            owner: id,
        }
    }

    pub(crate) fn create_effect<T: 'static>(
        &self,
        component_id: ComponentId,
        mut effect_fn: impl for<'a> FnMut(&ReactiveScope, Option<T>) -> T + 'static,
    ) {
        // Clone the tracker handle before dropping the borrow.
        let signal_tracker = self.0.borrow().active_signal_tracker.clone();
        let mut last_value = None;

        let mut effect_fn: BoxedEffectFn = Box::new(move |scope: &ReactiveScope| {
            let (value, signal_accessed) =
                signal_tracker.run_tracking(|| effect_fn(scope, std::mem::take(&mut last_value)));
            last_value.replace(value);
            (signal_accessed, None)
        });

        // Run once immediately — no borrow held, so the closure may freely call
        // any scope method without risking a RefCell panic.
        let (signal_accessed, in_flight) = effect_fn(self);
        let effect = Effect {
            effect_fn,
            signal_accessed,
            in_flight,
        };

        self.add_effect(component_id, effect);
    }

    pub(crate) fn create_memo<T: 'static>(
        &self,
        component_id: ComponentId,
        mut memo_fn: impl FnMut() -> T + 'static,
    ) -> ReadStoredSignal<T> {
        let signal_tracker = self.0.borrow().active_signal_tracker.clone();
        let (initial_value, signal_accessed) = signal_tracker.run_tracking(|| memo_fn());

        let signal: StoredSignal<T> = self.create_signal(initial_value);
        let signal_tracker = self.0.borrow().active_signal_tracker.clone();

        let signal_for_effect = signal.clone();
        let effect = Effect {
            effect_fn: Box::new(move |_: &ReactiveScope| {
                let (value, signal_accessed) = signal_tracker.run_tracking(|| memo_fn());
                signal_for_effect.update(value);
                (signal_accessed, None)
            }),
            signal_accessed,
            in_flight: None,
        };

        self.add_effect(component_id, effect);

        signal.read_only()
    }

    pub(super) fn add_effect(&self, owner: ComponentId, effect: Effect) {
        let mut data = self.0.borrow_mut();
        if data.components.contains_key(owner) {
            data.dirty_signals.update_subscriptions(
                owner,
                &Default::default(),
                &effect.signal_accessed,
            );
            if effect.in_flight.is_some() {
                data.ready_futures.lock().unwrap().insert(owner);
                data.dirty_signals.wake();
            }
            data.components[owner].push_effect(effect);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::signal::Signal;
    use futures::task::noop_waker_ref;
    use std::cell::Cell;
    use std::rc::Rc;
    use std::sync::{Arc, Mutex};
    use std::task::Context;

    use super::ReactiveScope;

    #[test]
    fn test_signal_and_effect() {
        let scope = ReactiveScope::default();
        let root = scope.create_child_component(None);

        let count = scope.create_signal(0);
        let result = Arc::new(Mutex::new(0));

        scope.create_effect(root, {
            let count = count.clone();
            let result = Arc::clone(&result);
            move |_, last| {
                let count_value = count.read() + last.unwrap_or_default();
                *result.lock().unwrap() = count_value;
                count_value
            }
        });

        assert_eq!(*result.lock().unwrap(), 0);
        count.update_if_changes(1);
        assert_eq!(*result.lock().unwrap(), 0);

        scope.tick(&mut Context::from_waker(noop_waker_ref()));
        assert_eq!(*result.lock().unwrap(), 1);

        scope.tick(&mut Context::from_waker(noop_waker_ref()));
        assert_eq!(*result.lock().unwrap(), 1);

        count.update_if_changes(2);
        scope.tick(&mut Context::from_waker(noop_waker_ref()));
        assert_eq!(*result.lock().unwrap(), 3);
    }

    fn tick(scope: &ReactiveScope) {
        scope.tick(&mut Context::from_waker(noop_waker_ref()));
    }

    #[test]
    fn unread_signals_do_not_wake_after_dependencies_change_or_owner_is_disposed() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::task::{Wake, Waker};

        struct CountWakes(AtomicUsize);
        impl Wake for CountWakes {
            fn wake(self: Arc<Self>) {
                self.0.fetch_add(1, Ordering::Relaxed);
            }
        }

        let scope = ReactiveScope::default();
        let root = scope.create_child_component(None);
        let left = scope.create_signal(0);
        let right = scope.create_signal(0);
        let use_left = scope.create_signal(true);
        scope.create_effect(root, {
            let (left, right, use_left) = (left.clone(), right.clone(), use_left.clone());
            move |_, _| {
                if use_left.read() {
                    left.read()
                } else {
                    right.read()
                }
            }
        });

        let wakes = Arc::new(CountWakes(AtomicUsize::new(0)));
        let waker = Waker::from(wakes.clone());
        let mut cx = Context::from_waker(&waker);
        scope.tick(&mut cx);

        right.update(1);
        assert_eq!(wakes.0.load(Ordering::Relaxed), 0);
        use_left.update(false);
        assert_eq!(wakes.0.load(Ordering::Relaxed), 1);
        scope.tick(&mut cx);

        left.update(1);
        assert_eq!(wakes.0.load(Ordering::Relaxed), 1);
        right.update(2);
        assert_eq!(wakes.0.load(Ordering::Relaxed), 2);
        scope.dispose_component(root);
        right.update(3);
        assert_eq!(wakes.0.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn dirty_parent_disposes_queued_child_before_the_child_runs() {
        let scope = ReactiveScope::default();
        let parent = scope.create_child_component(None);
        let child = scope.create_child_component(Some(parent));
        let signal = scope.create_signal(false);
        let child_runs = Rc::new(Cell::new(0));
        scope.create_effect(child, {
            let (signal, child_runs) = (signal.clone(), child_runs.clone());
            move |_, _| {
                signal.read();
                child_runs.set(child_runs.get() + 1);
            }
        });
        scope.create_effect(parent, {
            let signal = signal.clone();
            move |scope, _| {
                if signal.read() {
                    scope.dispose_component(child);
                }
            }
        });
        signal.update(true);
        tick(&scope);
        assert_eq!(child_runs.get(), 1);
    }

    #[test]
    fn fn_tracking_fires_when_a_tracked_signal_changes() {
        let scope = ReactiveScope::default();
        let root = scope.create_child_component(None);

        let width = scope.create_signal(10);
        let untracked = scope.create_signal(0);
        let fired = Rc::new(Cell::new(0));

        let tracker = scope.create_fn_tracking(root, {
            let fired = Rc::clone(&fired);
            move || fired.set(fired.get() + 1)
        });
        assert_eq!(fired.get(), 0, "not called on creation");

        assert_eq!(tracker.run_tracking(|| width.read()), 10);
        tick(&scope);
        assert_eq!(fired.get(), 0, "tracking alone doesn't call back");

        untracked.update(1);
        tick(&scope);
        assert_eq!(fired.get(), 0, "unread signals are ignored");

        width.update(20);
        tick(&scope);
        assert_eq!(fired.get(), 1);

        // The set was cleared: nothing fires until the next run reads again.
        width.update(25);
        tick(&scope);
        assert_eq!(fired.get(), 1);

        tracker.run_tracking(|| width.read());
        width.update(30);
        tick(&scope);
        assert_eq!(fired.get(), 2);
    }

    #[test]
    fn fn_tracking_accumulates_across_runs() {
        let scope = ReactiveScope::default();
        let root = scope.create_child_component(None);

        let first = scope.create_signal(0);
        let second = scope.create_signal(0);
        let fired = Rc::new(Cell::new(0));

        let tracker = scope.create_fn_tracking(root, {
            let fired = Rc::clone(&fired);
            move || fired.set(fired.get() + 1)
        });

        // E.g. a measure pass, then a layout pass reading something else.
        tracker.run_tracking(|| first.read());
        tracker.run_tracking(|| second.read());
        tick(&scope);
        assert_eq!(fired.get(), 0);

        first.update(1);
        tick(&scope);
        assert_eq!(fired.get(), 1);

        tracker.run_tracking(|| first.read());
        tracker.run_tracking(|| second.read());
        second.update(1);
        tick(&scope);
        assert_eq!(fired.get(), 2);
    }

    #[test]
    fn fn_tracking_stops_when_the_component_is_disposed() {
        let scope = ReactiveScope::default();
        let root = scope.create_child_component(None);

        let width = scope.create_signal(0);
        let fired = Rc::new(Cell::new(0));
        let tracker = scope.create_fn_tracking(root, {
            let fired = Rc::clone(&fired);
            move || fired.set(fired.get() + 1)
        });
        tracker.run_tracking(|| width.read());

        scope.dispose_component(root);
        width.update(1);
        tick(&scope);
        assert_eq!(fired.get(), 0);
        assert_eq!(tracker.run_tracking(|| 7), 7);
    }

    #[test]
    fn fn_tracking_skips_a_component_disposed_in_the_same_tick() {
        let scope = ReactiveScope::default();
        let root = scope.create_child_component(None);
        let child = scope.create_child_component(Some(root));

        // One signal both dirties the tracker and, through an effect that
        // runs first, disposes the tracker's component (like a `Show` hiding
        // a Flex).
        let toggle = scope.create_signal(false);
        let fired = Rc::new(Cell::new(0));
        let tracker = scope.create_fn_tracking(child, {
            let fired = Rc::clone(&fired);
            move || fired.set(fired.get() + 1)
        });
        tracker.run_tracking(|| toggle.read());

        scope.create_effect(root, {
            let toggle = toggle.clone();
            move |scope, _| {
                if toggle.read() {
                    scope.dispose_component(child);
                }
            }
        });

        toggle.update(true);
        tick(&scope);
        assert_eq!(fired.get(), 0);
    }

    #[test]
    fn fn_tracking_does_not_leak_into_an_enclosing_effect() {
        let scope = ReactiveScope::default();
        let root = scope.create_child_component(None);

        let inner = scope.create_signal(0);
        let tracker = Rc::new(scope.create_fn_tracking(root, || {}));
        let outer_runs = Rc::new(Cell::new(0));

        scope.create_effect(root, {
            let tracker = Rc::clone(&tracker);
            let inner = inner.clone();
            let outer_runs = Rc::clone(&outer_runs);
            move |_, _| {
                outer_runs.set(outer_runs.get() + 1);
                tracker.run_tracking(|| inner.read());
            }
        });
        tick(&scope);
        assert_eq!(outer_runs.get(), 1);

        inner.update(1);
        tick(&scope);
        assert_eq!(outer_runs.get(), 1);
    }
}
