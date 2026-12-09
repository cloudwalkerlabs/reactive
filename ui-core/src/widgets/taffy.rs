use crate::widgets::taffy_modifier::ModifierAndFlexProps;
use crate::widgets::{CommonModifiers, FlexProps, LayoutDirection, Modifier};
use reactive_core::{ComponentId, ReactiveScope, Signal};
use std::cell::Cell;
use taffy::{
    AvailableSpace, Cache, CacheTree, CoreStyle, Layout, LayoutFlexboxContainer, LayoutInput,
    LayoutOutput, LayoutPartialTree, Line, NodeId, RequestedAxis, RunMode, Size, SizingMode,
    TraversePartialTree, compute_cached_layout, compute_flexbox_layout, compute_leaf_layout,
};

struct NativeViewData<N> {
    view: N,
    modifier: Modifier,
    component_id: ComponentId,
    node_id: NodeId,
    layout: Option<Layout>,
    cache: Cache,
}

pub struct NativeViewIter<'a, N>(std::slice::Iter<'a, NativeViewData<N>>);

impl<'a, N> Iterator for NativeViewIter<'a, N> {
    type Item = (&'a N, Option<&'a Layout>);

    fn next(&mut self) -> Option<Self::Item> {
        self.0.next().map(|data| (&data.view, data.layout.as_ref()))
    }
}

pub struct FlexTaffyContainer<N> {
    scope: ReactiveScope,
    node_id_seq: u64,
    children: Vec<NativeViewData<N>>,
    pass_generation: Option<u64>,
    root: Option<NativeViewData<N>>,
    props: FlexProps,
    direction: LayoutDirection,
    child_measurer: Box<dyn Fn(&N, Size<Option<f32>>, Size<AvailableSpace>) -> Size<f32>>,
}

pub const ROOT_ID: NodeId = NodeId::new(0);

impl<N: 'static> FlexTaffyContainer<N> {
    fn get_node_by_id(&self, node_id: NodeId) -> Option<&NativeViewData<N>> {
        match self.root.as_ref() {
            Some(root) if root.node_id == node_id => Some(root),
            _ => self.children.iter().find(|child| child.node_id == node_id),
        }
    }

    fn get_mut_node_by_id(&mut self, node_id: NodeId) -> Option<&mut NativeViewData<N>> {
        match self.root.as_mut() {
            Some(root) if root.node_id == node_id => Some(root),
            _ => self
                .children
                .iter_mut()
                .find(|child| child.node_id == node_id),
        }
    }

    fn new_node_id(&mut self) -> NodeId {
        let id = self.node_id_seq;
        self.node_id_seq += 1;
        NodeId::new(id)
    }

    /// Inserts `view` at the slot of `component_id` in component order, or
    /// replaces the view and modifier already held for that component.
    ///
    /// Returns the view of the next child in component order, if any, so the
    /// backend can place the native view before it: native child order sets
    /// z-order and accessibility order, and has to follow component order
    /// rather than insertion order (a Show re-inserting a branch must not land
    /// at the end).
    pub fn insert_child(
        &mut self,
        view: N,
        modifier: Modifier,
        component_id: ComponentId,
    ) -> Option<N>
    where
        N: Clone,
    {
        let index = match self.children.binary_search_by(|child| {
            self.scope
                .compare_components(child.component_id, component_id)
        }) {
            Ok(index) => {
                let child = &mut self.children[index];
                child.view = view;
                child.modifier = modifier;
                index
            }

            Err(index) => {
                let node_id = self.new_node_id();
                self.children.insert(
                    index,
                    NativeViewData {
                        view,
                        modifier,
                        component_id,
                        cache: Default::default(),
                        layout: None,
                        node_id,
                    },
                );
                index
            }
        };
        self.clear_cache();

        self.children.get(index + 1).map(|next| next.view.clone())
    }

    pub fn remove_child(&mut self, view: &N) -> bool
    where
        N: PartialEq,
    {
        let removed = self
            .children
            .iter()
            .position(|child| &child.view == view)
            .map(|index| self.children.remove(index))
            .is_some();
        if removed {
            self.clear_cache();
        }
        removed
    }

    pub fn set_root(&mut self, view: N, modifier: Modifier, component_id: ComponentId) {
        self.root.replace(NativeViewData {
            view,
            modifier,
            node_id: ROOT_ID,
            layout: None,
            cache: Default::default(),
            component_id,
        });
    }

    pub fn set_props(&mut self, props: FlexProps) {
        if self.props == props {
            return;
        }

        self.props = props;
        self.clear_cache();
    }

    pub fn set_direction(&mut self, direction: LayoutDirection) {
        if self.direction == direction {
            return;
        }

        self.direction = direction;
        self.clear_cache();
    }

    pub fn clear_cache(&mut self) {
        if let Some(root) = self.root.as_mut() {
            root.cache.clear();
        }
        for child in &mut self.children {
            child.cache.clear();
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = (&N, Option<&Layout>)> {
        NativeViewIter(self.children.iter())
    }

    pub fn root_layout(&self) -> Option<&Layout> {
        self.root.as_ref().and_then(|root| root.layout.as_ref())
    }

    pub fn root_view(&self) -> Option<&N> {
        self.root.as_ref().map(|root| &root.view)
    }

    pub fn root_modifier(&self) -> Option<&Modifier> {
        self.root.as_ref().map(|root| &root.modifier)
    }

    // Native callbacks can change intrinsic sizes between top-level queries.
    // Share measurements only while the enclosing Taffy query is on the stack.
    fn enter_query(&mut self) -> LayoutPassScope {
        let pass = LayoutPassScope::enter_measure();
        let generation = LayoutPassScope::current_generation();
        if self.pass_generation.replace(generation) != Some(generation) {
            self.clear_cache();
        }
        pass
    }

    pub fn compute_layout(
        &mut self,
        run_mode: RunMode,
        known_dimensions: Size<Option<f32>>,
        available_space: Size<AvailableSpace>,
        axis: RequestedAxis,
    ) -> LayoutOutput {
        let _pass = self.enter_query();
        self.compute_layout_cached(run_mode, known_dimensions, available_space, axis)
    }

    /// Computes layout while reusing Taffy's per-node measurement cache.
    /// Callers must call [`Self::clear_cache`] whenever a child's intrinsic
    /// size or modifier may have changed.
    pub fn compute_layout_cached(
        &mut self,
        run_mode: RunMode,
        known_dimensions: Size<Option<f32>>,
        available_space: Size<AvailableSpace>,
        axis: RequestedAxis,
    ) -> LayoutOutput {
        compute_cached_layout(
            self,
            ROOT_ID,
            LayoutInput {
                run_mode,
                sizing_mode: SizingMode::InherentSize,
                axis,
                known_dimensions,
                parent_size: Default::default(),
                available_space,
                vertical_margins_are_collapsible: Line::FALSE,
            },
            |tree, node_id, inputs| compute_flexbox_layout(tree, node_id, inputs),
        )
    }

    /// Measures this container as a leaf of an enclosing container, which is
    /// how a nested Flex is measured. Taffy hands a leaf's measure function
    /// the space inside the leaf's padding and adds the padding back to the
    /// result. This container applies that same padding (its root modifier's)
    /// itself, so add it to the space and take it off the size, or it counts
    /// twice: once inside, once outside.
    pub fn measure_as_leaf(
        &mut self,
        known_dimensions: Size<Option<f32>>,
        available_space: Size<AvailableSpace>,
    ) -> Size<f32> {
        let _pass = self.enter_query();
        self.measure_as_leaf_cached(known_dimensions, available_space)
    }

    /// Like [`Self::measure_as_leaf`], but reuses Taffy's measurement cache.
    pub fn measure_as_leaf_cached(
        &mut self,
        known_dimensions: Size<Option<f32>>,
        available_space: Size<AvailableSpace>,
    ) -> Size<f32> {
        let inset = self.root_padding();
        let output = self.compute_layout_cached(
            RunMode::ComputeSize,
            known_dimensions,
            Size {
                width: available_space
                    .width
                    .map_definite_value(|w| w + inset.width),
                height: available_space
                    .height
                    .map_definite_value(|h| h + inset.height),
            },
            RequestedAxis::Both,
        );
        Size {
            width: (output.size.width - inset.width).max(0.0),
            height: (output.size.height - inset.height).max(0.0),
        }
    }

    /// The root modifier's padding, summed per axis.
    pub fn root_padding(&self) -> Size<f32> {
        self.root
            .as_ref()
            .and_then(|root| root.modifier.get_paddings().read())
            .map(|paddings| Size {
                width: (paddings.left + paddings.right) as f32,
                height: (paddings.top + paddings.bottom) as f32,
            })
            .unwrap_or(Size::ZERO)
    }

    pub fn new(
        reactive_scope: ReactiveScope,
        props: FlexProps,
        child_measurer: impl Fn(&N, Size<Option<f32>>, Size<AvailableSpace>) -> Size<f32> + 'static,
    ) -> Self {
        Self {
            scope: reactive_scope,
            children: Default::default(),
            pass_generation: None,
            root: None,
            node_id_seq: 1,
            props,
            direction: LayoutDirection::Ltr,
            child_measurer: Box::new(child_measurer),
        }
    }
}

pub struct TreeChildIter<'a, N>(std::slice::Iter<'a, NativeViewData<N>>);

impl<'a, N> Iterator for TreeChildIter<'a, N> {
    type Item = NodeId;

    fn next(&mut self) -> Option<Self::Item> {
        self.0.next().map(|d| d.node_id)
    }
}

impl<N: 'static> TraversePartialTree for FlexTaffyContainer<N> {
    type ChildIter<'a> = TreeChildIter<'a, N>;

    fn child_ids(&self, parent_node_id: NodeId) -> Self::ChildIter<'_> {
        if ROOT_ID == parent_node_id {
            TreeChildIter(self.children.iter())
        } else {
            TreeChildIter([].iter())
        }
    }

    fn child_count(&self, parent_node_id: NodeId) -> usize {
        if ROOT_ID == parent_node_id {
            self.children.len()
        } else {
            0
        }
    }

    fn get_child_id(&self, parent_node_id: NodeId, child_index: usize) -> NodeId {
        if ROOT_ID == parent_node_id {
            self.children[child_index].node_id
        } else {
            panic!("Invalid parent node id")
        }
    }
}

impl<N: 'static> CacheTree for FlexTaffyContainer<N> {
    fn cache_get(&self, node_id: NodeId, input: &LayoutInput) -> Option<LayoutOutput> {
        self.get_node_by_id(node_id)?.cache.get(input)
    }

    fn cache_store(&mut self, node_id: NodeId, input: &LayoutInput, layout_output: LayoutOutput) {
        self.get_mut_node_by_id(node_id)
            .expect("Invalid node id")
            .cache
            .store(input, layout_output);
    }

    fn cache_clear(&mut self, node_id: NodeId) {
        self.get_mut_node_by_id(node_id)
            .expect("Invalid node id")
            .cache
            .clear();
    }
}

impl<N: 'static> LayoutPartialTree for FlexTaffyContainer<N> {
    type CoreContainerStyle<'a> = &'a Modifier;
    type CustomIdent = <Modifier as CoreStyle>::CustomIdent;

    fn get_core_container_style(&self, node_id: NodeId) -> Self::CoreContainerStyle<'_> {
        if ROOT_ID == node_id {
            &self.root.as_ref().unwrap().modifier
        } else {
            panic!("Invalid node id")
        }
    }

    fn set_unrounded_layout(&mut self, node_id: NodeId, layout: &Layout) {
        self.get_mut_node_by_id(node_id)
            .expect("Invalid node id")
            .layout
            .replace(layout.clone());
    }

    fn compute_child_layout(&mut self, node_id: NodeId, inputs: LayoutInput) -> LayoutOutput {
        compute_cached_layout(self, node_id, inputs, |tree, node_id, inputs| {
            let node = tree
                .children
                .iter()
                .find(|c| c.node_id == node_id)
                .expect("Invalid node id");

            compute_leaf_layout(
                inputs,
                &node.modifier,
                |_, value| value,
                |known_dimensions, available_space| {
                    (tree.child_measurer)(&node.view, known_dimensions, available_space)
                },
            )
        })
    }
}

impl<N: 'static> LayoutFlexboxContainer for FlexTaffyContainer<N> {
    type FlexboxContainerStyle<'a> = ModifierAndFlexProps<'a>;

    type FlexboxItemStyle<'a> = &'a Modifier;

    fn get_flexbox_container_style(&self, node_id: NodeId) -> Self::FlexboxContainerStyle<'_> {
        if ROOT_ID == node_id {
            ModifierAndFlexProps(
                &self.root.as_ref().unwrap().modifier,
                &self.props,
                self.direction,
            )
        } else {
            panic!("Invalid node id")
        }
    }

    fn get_flexbox_child_style(&self, child_node_id: NodeId) -> Self::FlexboxItemStyle<'_> {
        assert_ne!(child_node_id, ROOT_ID, "Root node cannot be a child");

        &self
            .get_node_by_id(child_node_id)
            .expect("Invalid child node id")
            .modifier
    }
}

/// Guards a nested measure/layout pass on the UI thread so Taffy's cache can
/// be reused across probes within a single measure pass and its matching
/// layout pass, while still invalidating whenever a new top-level measure pass
/// begins (even if the platform suppressed `requestLayout()` propagation
/// because a layout request was already pending).
pub(crate) struct LayoutPassScope;

thread_local! {
    static PASS_DEPTH: Cell<u32> = const { Cell::new(0) };
    static PASS_GENERATION: Cell<u64> = const { Cell::new(0) };
}

impl LayoutPassScope {
    /// Enters a measure pass. When no enclosing pass is active, advances the
    /// pass generation so stale caches are cleared even if an ancestor already
    /// had a pending layout request.
    pub fn enter_measure() -> Self {
        PASS_DEPTH.with(|depth| {
            let current = depth.get();
            if current == 0 {
                PASS_GENERATION.with(|generation| generation.set(generation.get().wrapping_add(1)));
            }
            depth.set(current + 1);
        });
        Self
    }

    /// Enters a layout pass, keeping the current pass generation so layout can
    /// reuse measurements computed during the preceding measure pass.
    #[cfg(any(test, feature = "android"))]
    pub fn enter_layout() -> Self {
        PASS_DEPTH.with(|depth| depth.set(depth.get() + 1));
        Self
    }

    fn current_generation() -> u64 {
        PASS_GENERATION.with(Cell::get)
    }
}

impl Drop for LayoutPassScope {
    fn drop(&mut self) {
        PASS_DEPTH.with(|depth| depth.set(depth.get().saturating_sub(1)));
    }
}

/// Per-container cache invalidation state paired with [`LayoutPassScope`].
#[cfg(any(test, feature = "android"))]
pub(crate) struct LayoutPassCache {
    dirty: Cell<bool>,
    last_generation: Cell<u64>,
}

#[cfg(any(test, feature = "android"))]
impl LayoutPassCache {
    pub fn new() -> Self {
        Self {
            dirty: Cell::new(true),
            last_generation: Cell::new(0),
        }
    }

    pub fn invalidate(&self) {
        self.dirty.set(true);
    }

    /// Clears `tree`'s Taffy cache if this container was invalidated or if a
    /// new top-level measure pass has started since its last cached query.
    pub fn prepare<N: 'static>(&self, tree: &mut FlexTaffyContainer<N>) {
        let generation = LayoutPassScope::current_generation();
        let was_dirty = self.dirty.replace(false);
        let prev_generation = self.last_generation.replace(generation);
        if was_dirty || prev_generation != generation {
            tree.clear_cache();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widgets::CommonModifiers;
    use futures::task::noop_waker_ref;
    use reactive_core::{SetupContext, Signal};
    use std::cell::Cell;
    use std::rc::Rc;
    use std::task::Context;

    /// A layout pass run under a `FunctionTracker`, as the platform Flex views
    /// do, is invalidated when a child's modifier signal changes.
    #[test]
    fn child_modifier_change_invalidates_tracked_layout() {
        let scope = ReactiveScope::new();
        let root = SetupContext::new_root(&scope);
        let child = root.new_child();

        let width = scope.create_signal(40usize);
        let invalidated = Rc::new(Cell::new(0));
        let tracker = root.create_fn_tracking({
            let invalidated = Rc::clone(&invalidated);
            move || invalidated.set(invalidated.get() + 1)
        });

        let mut tree =
            FlexTaffyContainer::new(scope.clone(), FlexProps::default(), |_: &u32, _, _| {
                Size::ZERO
            });
        tree.set_root(0, Modifier::new(), root.component_id());
        tree.insert_child(
            1,
            Modifier::new().sized(
                {
                    let width = width.clone();
                    move || width.read()
                },
                10usize,
            ),
            child.component_id(),
        );

        let layout = |tree: &mut FlexTaffyContainer<u32>| {
            tracker.run_tracking(|| {
                tree.compute_layout(
                    RunMode::PerformLayout,
                    Size {
                        width: Some(200.0),
                        height: Some(100.0),
                    },
                    Size {
                        width: AvailableSpace::Definite(200.0),
                        height: AvailableSpace::Definite(100.0),
                    },
                    RequestedAxis::Both,
                );
            });
            tree.iter().next().unwrap().1.unwrap().size.width
        };
        let tick = || scope.tick(&mut Context::from_waker(noop_waker_ref()));

        assert_eq!(layout(&mut tree), 40.0);
        tick();
        assert_eq!(invalidated.get(), 0);

        width.update(60usize);
        tick();
        assert_eq!(invalidated.get(), 1);
        assert_eq!(layout(&mut tree), 60.0);
    }

    #[test]
    fn compute_layout_cached_reuses_measurements_until_cleared() {
        let scope = ReactiveScope::new();
        let root = SetupContext::new_root(&scope);
        let child = root.new_child();

        let calls = Rc::new(Cell::new(0));
        let mut tree = FlexTaffyContainer::new(scope.clone(), FlexProps::default(), {
            let calls = Rc::clone(&calls);
            move |_: &u32, _, _| {
                calls.set(calls.get() + 1);
                Size {
                    width: 80.0,
                    height: 24.0,
                }
            }
        });
        tree.set_root(0, Modifier::new(), root.component_id());
        tree.insert_child(1, Modifier::new(), child.component_id());

        let known = Size {
            width: Some(200.0),
            height: None,
        };
        let available = Size {
            width: AvailableSpace::Definite(200.0),
            height: AvailableSpace::MaxContent,
        };

        let first =
            tree.compute_layout_cached(RunMode::ComputeSize, known, available, RequestedAxis::Both);
        let after_first = calls.get();
        assert!(after_first > 0);
        assert_eq!(first.size.height, 24.0);

        // Repeated query with the same inputs hits Taffy's cache without re-measuring.
        let second =
            tree.compute_layout_cached(RunMode::ComputeSize, known, available, RequestedAxis::Both);
        assert_eq!(second.size, first.size);
        assert_eq!(calls.get(), after_first);

        // Clearing the cache forces re-measurement on the next query.
        tree.clear_cache();
        tree.compute_layout_cached(RunMode::ComputeSize, known, available, RequestedAxis::Both);
        assert!(calls.get() > after_first);

        let pass = LayoutPassScope::enter_measure();
        let measured = tree.measure_as_leaf(known, available);
        let count = calls.get();
        assert_eq!(tree.measure_as_leaf(known, available), measured);
        assert_eq!(calls.get(), count);
        drop(pass);
        tree.measure_as_leaf(known, available);
        assert!(calls.get() > count);
    }

    #[test]
    fn layout_pass_cache_revalidates_on_second_measure_before_layout() {
        let scope = ReactiveScope::new();
        let root = SetupContext::new_root(&scope);
        let child = root.new_child();

        let child_width = Rc::new(Cell::new(40.0_f32));
        let calls = Rc::new(Cell::new(0));
        let mut tree = FlexTaffyContainer::new(scope.clone(), FlexProps::default(), {
            let child_width = Rc::clone(&child_width);
            let calls = Rc::clone(&calls);
            move |_: &u32, _, _| {
                calls.set(calls.get() + 1);
                Size {
                    width: child_width.get(),
                    height: 24.0,
                }
            }
        });
        tree.set_root(0, Modifier::new(), root.component_id());
        tree.insert_child(1, Modifier::new(), child.component_id());

        let cache = LayoutPassCache::new();
        let at_most = Size {
            width: AvailableSpace::Definite(200.0),
            height: AvailableSpace::Definite(200.0),
        };

        // First measure pass with narrow child.
        let first = {
            let _pass = LayoutPassScope::enter_measure();
            cache.prepare(&mut tree);
            let a = tree.compute_layout_cached(
                RunMode::ComputeSize,
                Size::NONE,
                at_most,
                RequestedAxis::Both,
            );
            // Nested probe within the same measure pass reuses the cache.
            let after_a = calls.get();
            cache.prepare(&mut tree);
            let b = tree.compute_layout_cached(
                RunMode::ComputeSize,
                Size::NONE,
                at_most,
                RequestedAxis::Both,
            );
            assert_eq!(calls.get(), after_a);
            assert_eq!(a.size, b.size);
            a
        };
        assert_eq!(first.size.width, 40.0);

        // Child grows before layout(), without `cache.invalidate()` firing
        // (matching Android stopping `requestLayout()` propagation when the
        // parent already has `isLayoutRequested() == true`).
        child_width.set(120.0);

        // Second measure pass before layout() must re-measure and observe 120.
        let second = {
            let _pass = LayoutPassScope::enter_measure();
            cache.prepare(&mut tree);
            tree.compute_layout_cached(
                RunMode::ComputeSize,
                Size::NONE,
                at_most,
                RequestedAxis::Both,
            )
        };
        assert_eq!(second.size.width, 120.0);

        // Matching layout pass immediately after keeps the cache valid for
        // repeated queries within the pass, while `cache.invalidate()` forces
        // re-measurement.
        {
            let _pass = LayoutPassScope::enter_layout();
            cache.prepare(&mut tree);
            tree.compute_layout_cached(
                RunMode::PerformLayout,
                Size {
                    width: Some(120.0),
                    height: Some(24.0),
                },
                Size {
                    width: AvailableSpace::Definite(120.0),
                    height: AvailableSpace::Definite(24.0),
                },
                RequestedAxis::Both,
            );
            let after_layout = calls.get();
            cache.prepare(&mut tree);
            tree.compute_layout_cached(
                RunMode::PerformLayout,
                Size {
                    width: Some(120.0),
                    height: Some(24.0),
                },
                Size {
                    width: AvailableSpace::Definite(120.0),
                    height: AvailableSpace::Definite(24.0),
                },
                RequestedAxis::Both,
            );
            assert_eq!(calls.get(), after_layout);

            child_width.set(150.0);
            cache.invalidate();
            cache.prepare(&mut tree);
            let updated = tree.compute_layout_cached(
                RunMode::ComputeSize,
                Size::NONE,
                at_most,
                RequestedAxis::Both,
            );
            assert_eq!(updated.size.width, 150.0);
        }
    }
}
