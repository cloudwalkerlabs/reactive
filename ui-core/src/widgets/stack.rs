use crate::widgets::{CommonModifiers, Modifier, SizeSpec};
use reactive_core::{Component, ComponentId, ReactiveScope, Signal};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Alignment {
    TopLeading,
    Top,
    TopTrailing,
    Leading,
    #[default]
    Center,
    Trailing,
    BottomLeading,
    Bottom,
    BottomTrailing,
}

impl Signal for Alignment {
    type Value = Self;

    fn read(&self) -> Self::Value {
        *self
    }
}

pub trait Stack: Component + Sized + 'static {
    fn new() -> Self;
    fn alignment(self, alignment: impl Signal<Value = Alignment> + 'static) -> Self;
    fn child(self, child: impl Component + 'static) -> Self;
    fn surface_style(self, style: impl Signal<Value = super::SurfaceStyle> + 'static) -> Self;
}

impl Alignment {
    /// Where a `child`-sized box sits inside a `container`-sized one, as the
    /// offset of its top-leading corner. Leading is left: right-to-left
    /// layouts are not handled yet.
    pub fn offset(self, container: (f32, f32), child: (f32, f32)) -> (f32, f32) {
        use Alignment::*;
        let free = |container: f32, child: f32| (container - child).max(0.0);
        let x = match self {
            TopLeading | Leading | BottomLeading => 0.0,
            Top | Center | Bottom => free(container.0, child.0) / 2.0,
            TopTrailing | Trailing | BottomTrailing => free(container.0, child.0),
        };
        let y = match self {
            TopLeading | Top | TopTrailing => 0.0,
            Leading | Center | Trailing => free(container.1, child.1) / 2.0,
            BottomLeading | Bottom | BottomTrailing => free(container.1, child.1),
        };
        (x, y)
    }
}

struct StackChild<V> {
    component: ComponentId,
    view: V,
    modifier: Modifier,
}

/// The children of a native Stack and the layout every backend shares: each
/// child gets its fixed size from its modifier, or its own measured size,
/// at most the stack's; the stack is as large as its largest child; and
/// each child is placed by the stack's [`Alignment`]. Children are kept in
/// component order, which is drawing order: later ones are on top.
///
/// Modifier signals are read while measuring, so backends call it under a
/// `FunctionTracker` to relayout when one changes.
pub struct StackLayout<V> {
    scope: ReactiveScope,
    children: Vec<StackChild<V>>,
    alignment: Alignment,
}

impl<V: Clone + PartialEq> StackLayout<V> {
    pub fn new(scope: ReactiveScope) -> Self {
        Self {
            scope,
            children: Vec::new(),
            alignment: Alignment::default(),
        }
    }

    pub fn alignment(&self) -> Alignment {
        self.alignment
    }

    pub fn set_alignment(&mut self, alignment: Alignment) {
        self.alignment = alignment;
    }

    /// Adds `view`, or replaces the view of `component`. Returns the child
    /// it now sits before, if any, so the backend can insert the native view
    /// at the same place.
    pub fn insert(&mut self, component: ComponentId, view: V, modifier: Modifier) -> Option<V> {
        self.children.retain(|c| c.component != component);
        let index = self.children.partition_point(|c| {
            self.scope
                .compare_components(c.component, component)
                .is_lt()
        });
        self.children.insert(
            index,
            StackChild {
                component,
                view,
                modifier,
            },
        );
        self.children.get(index + 1).map(|c| c.view.clone())
    }

    pub fn remove(&mut self, view: &V) {
        self.children.retain(|c| c.view != *view);
    }

    pub fn views(&self) -> impl Iterator<Item = &V> {
        self.children.iter().map(|c| &c.view)
    }

    /// The size of each child, given the most the stack offers on each axis
    /// (`None`: no limit). `measure` gets a child and the same limits.
    fn child_sizes(
        &self,
        limit: (Option<f32>, Option<f32>),
        mut measure: impl FnMut(&V, (Option<f32>, Option<f32>)) -> (f32, f32),
    ) -> Vec<(f32, f32)> {
        let clamp = |size: f32, limit: Option<f32>| limit.map_or(size, |l| size.min(l));
        self.children
            .iter()
            .map(|child| {
                let (width, height) = child.modifier.get_size().read();
                let fixed = |spec, axis_limit| match spec {
                    SizeSpec::Fixed(size) => Some(clamp(size as f32, axis_limit)),
                    SizeSpec::Unspecified => None,
                };
                let (fixed_width, fixed_height) = (fixed(width, limit.0), fixed(height, limit.1));
                let measured = if fixed_width.is_some() && fixed_height.is_some() {
                    (0.0, 0.0)
                } else {
                    measure(
                        &child.view,
                        (fixed_width.or(limit.0), fixed_height.or(limit.1)),
                    )
                };
                (
                    clamp(fixed_width.unwrap_or(measured.0), limit.0),
                    clamp(fixed_height.unwrap_or(measured.1), limit.1),
                )
            })
            .collect()
    }

    /// The stack's natural size: its largest child's on each axis.
    pub fn measure(
        &self,
        limit: (Option<f32>, Option<f32>),
        measure: impl FnMut(&V, (Option<f32>, Option<f32>)) -> (f32, f32),
    ) -> (f32, f32) {
        self.child_sizes(limit, measure)
            .into_iter()
            .fold((0.0, 0.0), |(w, h), (cw, ch)| (w.max(cw), h.max(ch)))
    }

    /// Places every child inside a stack of `size`: `place` gets each view
    /// with its frame as `(x, y, width, height)`.
    pub fn layout(
        &self,
        size: (f32, f32),
        measure: impl FnMut(&V, (Option<f32>, Option<f32>)) -> (f32, f32),
        mut place: impl FnMut(&V, (f32, f32, f32, f32)),
    ) {
        let sizes = self.child_sizes((Some(size.0), Some(size.1)), measure);
        for (child, child_size) in self.children.iter().zip(sizes) {
            let (x, y) = self.alignment.offset(size, child_size);
            place(&child.view, (x, y, child_size.0, child_size.1));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widgets::CommonModifiers;
    use reactive_core::SetupContext;

    #[test]
    fn alignment_offsets() {
        let container = (100.0, 50.0);
        let child = (20.0, 10.0);
        assert_eq!(Alignment::TopLeading.offset(container, child), (0.0, 0.0));
        assert_eq!(Alignment::Center.offset(container, child), (40.0, 20.0));
        assert_eq!(
            Alignment::BottomTrailing.offset(container, child),
            (80.0, 40.0)
        );
        assert_eq!(Alignment::Top.offset(container, child), (40.0, 0.0));
        assert_eq!(Alignment::Trailing.offset(container, child), (80.0, 20.0));
        // A child larger than the stack starts at its corner.
        assert_eq!(Alignment::Center.offset(child, container), (0.0, 0.0));
    }

    /// Three sibling components under one root, in order. The contexts keep
    /// them alive.
    fn components() -> (ReactiveScope, Vec<SetupContext>, Vec<ComponentId>) {
        let scope = ReactiveScope::new();
        let root = SetupContext::new_root(&scope);
        let mut contexts: Vec<_> = (0..3).map(|_| root.new_child()).collect();
        contexts.push(root);
        let ids = contexts[..3].iter().map(|c| c.component_id()).collect();
        (scope, contexts, ids)
    }

    #[test]
    fn children_stay_in_component_order() {
        let (scope, _contexts, ids) = components();
        let mut stack = StackLayout::new(scope);
        assert_eq!(stack.insert(ids[2], "c", Modifier::default()), None);
        assert_eq!(stack.insert(ids[0], "a", Modifier::default()), Some("c"));
        assert_eq!(stack.insert(ids[1], "b", Modifier::default()), Some("c"));
        assert_eq!(stack.views().copied().collect::<Vec<_>>(), ["a", "b", "c"]);

        stack.remove(&"b");
        assert_eq!(stack.insert(ids[1], "b2", Modifier::default()), Some("c"));
        assert_eq!(stack.views().copied().collect::<Vec<_>>(), ["a", "b2", "c"]);
    }

    #[test]
    fn measures_to_the_largest_child_and_places_by_alignment() {
        let (scope, _contexts, ids) = components();
        let mut stack = StackLayout::new(scope);
        stack.insert(ids[0], "big", Modifier::new().sized(80usize, 40usize));
        stack.insert(ids[1], "text", Modifier::default());
        stack.insert(ids[2], "wide", Modifier::new().width(300usize));

        let measure = |view: &&str, limit: (Option<f32>, Option<f32>)| match *view {
            "text" => (30.0, 12.0),
            // Fills what it is offered.
            _ => (limit.0.unwrap_or(10.0), 6.0),
        };
        assert_eq!(stack.measure((None, None), measure), (300.0, 40.0));
        assert_eq!(stack.measure((Some(100.0), None), measure), (100.0, 40.0));

        stack.set_alignment(Alignment::BottomTrailing);
        let mut frames = Vec::new();
        stack.layout((100.0, 40.0), measure, |view, frame| {
            frames.push((*view, frame))
        });
        assert_eq!(
            frames,
            [
                ("big", (20.0, 0.0, 80.0, 40.0)),
                ("text", (70.0, 28.0, 30.0, 12.0)),
                // Its fixed width is clamped to the stack's.
                ("wide", (0.0, 34.0, 100.0, 6.0)),
            ]
        );
    }

    #[test]
    fn clamps_fixed_dimension_before_measuring_wrapping_child() {
        let (scope, _contexts, ids) = components();
        let mut stack = StackLayout::new(scope);
        stack.insert(ids[0], "wrapping", Modifier::new().width(300usize));

        // A wrapping child whose height increases as its width shrinks:
        // 300px wide fits on 1 line (20px), 100px wide wraps to 3 lines (60px).
        let mut seen_widths = Vec::new();
        let mut measure = |_view: &&str, limit: (Option<f32>, Option<f32>)| {
            let width = limit.0.expect("fixed width passed as limit");
            seen_widths.push(width);
            let lines = (300.0 / width).ceil();
            (width, lines * 20.0)
        };

        assert_eq!(
            stack.measure((Some(100.0), None), &mut measure),
            (100.0, 60.0)
        );

        let mut frames = Vec::new();
        stack.layout((100.0, 60.0), &mut measure, |view, frame| {
            frames.push((*view, frame));
        });
        assert_eq!(frames, [("wrapping", (0.0, 0.0, 100.0, 60.0))]);
        assert_eq!(seen_widths, [100.0, 100.0]);
    }
}
