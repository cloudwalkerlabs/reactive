use crate::component_scope::{ComponentId, Effect, FnTracking};
use crate::reactive_scope::ReactiveScopeData;
use crate::signal::stored::SignalId;
use crate::sorted_vec::SortedVec;
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::task::{Context, Poll, Wake, Waker};
// ---------------------------------------------------------------------------
// Per-future waker
// ---------------------------------------------------------------------------

struct FutureWaker {
    flag: Weak<AtomicBool>,
    outer: Waker,
    owner: ComponentId,
    ready: Arc<Mutex<HashSet<ComponentId>>>,
}

impl Wake for FutureWaker {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        // If the Arc is gone the EffectState was dropped (component disposed) — do nothing.
        if let Some(flag) = self.flag.upgrade() {
            flag.store(true, Ordering::Release);
            self.ready.lock().unwrap().insert(self.owner);
            self.outer.wake_by_ref();
        }
    }
}

fn make_waker(
    flag: Weak<AtomicBool>,
    outer: &Waker,
    owner: ComponentId,
    ready: Arc<Mutex<HashSet<ComponentId>>>,
) -> Waker {
    Waker::from(Arc::new(FutureWaker {
        flag,
        outer: outer.clone(),
        owner,
        ready,
    }))
}

// ---------------------------------------------------------------------------
// Traversal + effect collection (operates on ReactiveScopeData directly,
// no user closures called — safe to hold borrow throughout)
// ---------------------------------------------------------------------------

struct EffectUpdate {
    component_id: ComponentId,
    effect: Effect,
    dirty: bool,
}

fn collect_component(
    data: &mut ReactiveScopeData,
    start: ComponentId,
    dirty: &SortedVec<SignalId>,
    updates: &mut Vec<EffectUpdate>,
    fn_trackings: &mut Vec<(ComponentId, Rc<FnTracking>)>,
) {
    let Some(scope) = data.components.get_mut(start) else {
        return;
    };

    fn_trackings.extend(
        scope
            .fn_trackings
            .iter()
            .filter(|t| t.signals.borrow().intersects(dirty))
            .map(|t| (start, Rc::clone(t))),
    );

    updates.extend(
        scope
            .active_effects
            .extract_if(.., |effect| {
                effect.signal_accessed.intersects(dirty)
                    || effect
                        .in_flight
                        .as_ref()
                        .is_some_and(|f| f.woken.load(Ordering::Acquire))
            })
            .map(|effect| EffectUpdate {
                component_id: start,
                dirty: effect.signal_accessed.intersects(dirty),
                effect,
            }),
    );
}

// ---------------------------------------------------------------------------
// Tick
// ---------------------------------------------------------------------------

use super::ReactiveScope;

impl ReactiveScope {
    pub fn tick(&self, future_ctx: &mut Context) {
        // Phase 1: collect dirty effects while holding the borrow.
        // No user closures are called here, so it is safe to hold borrow_mut.
        let mut updates: Vec<EffectUpdate> = Vec::new();
        let mut fn_trackings: Vec<(ComponentId, Rc<FnTracking>)> = Vec::new();
        let (dirty_signals, ready_futures) = {
            let mut data = self.0.borrow_mut();
            data.dirty_signals.set_waker(future_ctx.waker().clone());
            let dirty = data.dirty_signals.take();
            let mut owners = data.dirty_signals.affected_components(&dirty);
            owners.extend(std::mem::take(&mut *data.ready_futures.lock().unwrap()));
            let mut owners: Vec<_> = owners
                .into_iter()
                .filter_map(|id| data.order_path(id).map(|order| (order, id)))
                .collect();
            owners.sort_unstable_by(|(left, _), (right, _)| left.cmp(right));
            for (_, owner) in owners {
                collect_component(&mut data, owner, &dirty, &mut updates, &mut fn_trackings);
            }
            (data.dirty_signals.clone(), data.ready_futures.clone())
        };

        // Phase 2: execute effects with no borrow held.
        // Effects receive &ReactiveScope and may freely call any scope method.
        for mut update in updates {
            let owner = update.component_id;
            if !self.0.borrow().components.contains_key(owner) {
                dirty_signals.update_subscriptions(
                    owner,
                    &update.effect.signal_accessed,
                    &Default::default(),
                );
                continue;
            }
            if update.dirty {
                let (signal_accessed, in_flight) = (update.effect.effect_fn)(self);
                dirty_signals.update_subscriptions(
                    owner,
                    &update.effect.signal_accessed,
                    &signal_accessed,
                );
                update.effect.signal_accessed = signal_accessed;
                update.effect.in_flight = in_flight;
            }

            // Single poll path: fresh futures start with woken=true, in-flight futures
            // have woken set by their waker.
            if let Some(ref mut in_flight) = update.effect.in_flight {
                // Reset before polling so any wake() concurrent with the poll is
                // visible on the next tick's Acquire load.
                in_flight.woken.store(false, Ordering::SeqCst);
                let waker = make_waker(
                    Arc::downgrade(&in_flight.woken),
                    future_ctx.waker(),
                    owner,
                    ready_futures.clone(),
                );
                let mut ctx = Context::from_waker(&waker);
                if let Poll::Ready(()) = in_flight.future.as_mut().poll(&mut ctx) {
                    update.effect.in_flight = None;
                }
            }

            // Phase 3: push the effect back — brief borrow.
            if let Some(c) = self.0.borrow_mut().components.get_mut(update.component_id) {
                c.push_effect(update.effect);
            } else {
                dirty_signals.update_subscriptions(
                    owner,
                    &update.effect.signal_accessed,
                    &Default::default(),
                );
            }
        }

        // Clear before calling back, so a pass the callback runs straight away
        // starts a fresh set. An effect above, or an earlier callback, may have
        // disposed the owner since collection: skip its tracker then, as the
        // queued `Rc` would otherwise keep it alive just long enough to fire.
        for (owner, tracking) in fn_trackings {
            if !self.0.borrow().components.contains_key(owner) {
                continue;
            }
            dirty_signals.update_subscriptions(
                owner,
                &tracking.signals.take(),
                &Default::default(),
            );
            (tracking.on_signal_changed.borrow_mut())();
        }
    }
}
