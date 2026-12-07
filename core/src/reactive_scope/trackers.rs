use crate::ComponentId;
use crate::signal::stored::SignalId;
use crate::sorted_vec::SortedVec;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::task::Waker;
// ---------------------------------------------------------------------------
// DirtySignalSet
// ---------------------------------------------------------------------------

#[derive(Clone, Default)]
pub(crate) struct DirtySignalSet {
    pub(super) signals: Rc<RefCell<SortedVec<SignalId>>>,
    pub(super) waker: Rc<RefCell<Option<Waker>>>,
    subscribers: Rc<RefCell<HashMap<SignalId, HashMap<ComponentId, usize>>>>,
}

impl DirtySignalSet {
    pub fn mark_dirty(&self, signal_id: SignalId, is_being_tracked: bool) {
        if self.subscribers.borrow().contains_key(&signal_id) || is_being_tracked {
            self.signals.borrow_mut().insert(signal_id);
            self.wake();
        }
    }

    pub(super) fn affected_components(
        &self,
        signals: &SortedVec<SignalId>,
    ) -> HashSet<ComponentId> {
        let subscribers = self.subscribers.borrow();
        signals
            .iter()
            .filter_map(|id| subscribers.get(id))
            .flat_map(|owners| owners.keys().copied())
            .collect()
    }

    pub(super) fn update_subscriptions(
        &self,
        owner: ComponentId,
        old: &SortedVec<SignalId>,
        new: &SortedVec<SignalId>,
    ) {
        let mut subscribers = self.subscribers.borrow_mut();
        for id in old.iter().filter(|id| new.binary_search(id).is_err()) {
            let owners = subscribers.get_mut(id).expect("subscribed signal");
            let count = owners.get_mut(&owner).expect("subscribed component");
            *count -= 1;
            if *count == 0 {
                owners.remove(&owner);
            }
            if owners.is_empty() {
                subscribers.remove(id);
            }
        }
        for id in new.iter().filter(|id| old.binary_search(id).is_err()) {
            *subscribers
                .entry(*id)
                .or_default()
                .entry(owner)
                .or_default() += 1;
        }
    }

    /// Fire the stored waker without marking any signal dirty.
    ///
    /// Use this to ensure a tick is scheduled after component-tree
    /// manipulation that happens outside an existing reactive effect
    /// (e.g. inside an AppKit data-source callback).
    pub(super) fn wake(&self) {
        if let Some(waker) = self.waker.borrow().as_ref() {
            waker.wake_by_ref();
        }
    }

    pub fn set_waker(&self, waker: Waker) {
        *self.waker.borrow_mut() = Some(waker);
    }

    pub fn take(&self) -> SortedVec<SignalId> {
        std::mem::take(&mut *self.signals.borrow_mut())
    }
}

// ---------------------------------------------------------------------------
// ActiveSignalTracker
// ---------------------------------------------------------------------------

#[derive(Clone, Default)]
pub(crate) struct ActiveSignalTracker {
    pub(super) active_tracking: Rc<RefCell<Vec<SortedVec<SignalId>>>>,
}

impl ActiveSignalTracker {
    pub fn is_tracking(&self, id: SignalId) -> bool {
        self.active_tracking
            .borrow()
            .iter()
            .any(|tracking| tracking.binary_search(&id).is_ok())
    }
    pub fn on_accessed(&self, signal_id: SignalId) {
        if let Some(tracking) = self.active_tracking.borrow_mut().last_mut() {
            tracking.insert(signal_id);
        }
    }

    pub fn run_tracking<T>(&self, f: impl FnOnce() -> T) -> (T, SortedVec<SignalId>) {
        self.active_tracking.borrow_mut().push(Default::default());
        let result = f();
        let accessed = self.active_tracking.borrow_mut().pop().unwrap();
        (result, accessed)
    }
}
