//! Headless tests for `FlexTaffyContainer`: a fake view and measurer stand in
//! for a platform backend, so the bridge can be checked without a UI toolkit.

use crate::widgets::taffy::FlexTaffyContainer;
use crate::widgets::{
    AlignItems, CommonModifiers, EdgeInsets, FlexDirection, FlexProps, FlexUnit, FlexWrap,
    JustifyContent, KEY_FLEX_GROW, KEY_FLEX_SHRINK, Modifier,
};
use reactive_core::{ReactiveScope, SetupContext};
use std::cell::RefCell;
use std::rc::Rc;
use taffy::{AvailableSpace, LayoutOutput, RequestedAxis, RunMode, Size};

/// A leaf that behaves like wrapping text: it is never narrower than
/// `min_width` (its widest word) or wider than `max_width` (one line), and
/// grows by `line_height` for every line it wraps onto. A box of fixed size has
/// `min_width == max_width`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct FakeView {
    id: u32,
    min_width: f32,
    max_width: f32,
    line_height: f32,
}

impl FakeView {
    fn fixed(id: u32, width: f32, height: f32) -> Self {
        Self {
            id,
            min_width: width,
            max_width: width,
            line_height: height,
        }
    }

    fn text(id: u32, min_width: f32, max_width: f32, line_height: f32) -> Self {
        Self {
            id,
            min_width,
            max_width,
            line_height,
        }
    }

    fn measure(&self, known: Size<Option<f32>>, available: Size<AvailableSpace>) -> Size<f32> {
        let width = known.width.unwrap_or(match available.width {
            AvailableSpace::MinContent => self.min_width,
            AvailableSpace::MaxContent => self.max_width,
            AvailableSpace::Definite(space) => space.min(self.max_width).max(self.min_width),
        });
        let lines = if width > 0.0 {
            (self.max_width / width).ceil().max(1.0)
        } else {
            1.0
        };
        Size {
            width,
            height: known.height.unwrap_or(lines * self.line_height),
        }
    }
}

type MeasureCall = (u32, Size<Option<f32>>, Size<AvailableSpace>);

#[derive(Clone, Copy, Debug, PartialEq)]
struct Frame {
    id: u32,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

fn frame(id: u32, x: f32, y: f32, width: f32, height: f32) -> Frame {
    Frame {
        id,
        x,
        y,
        width,
        height,
    }
}

struct Harness {
    root: SetupContext,
    tree: FlexTaffyContainer<FakeView>,
    measure_calls: Rc<RefCell<Vec<MeasureCall>>>,
}

impl Harness {
    fn new(props: FlexProps) -> Self {
        Self::with_root_modifier(props, Modifier::new())
    }

    fn with_root_modifier(props: FlexProps, modifier: Modifier) -> Self {
        let scope = ReactiveScope::new();
        let root = SetupContext::new_root(&scope);
        let measure_calls = Rc::new(RefCell::new(Vec::new()));
        let mut tree = FlexTaffyContainer::new(scope, props, {
            let measure_calls = Rc::clone(&measure_calls);
            move |view: &FakeView, known, available| {
                measure_calls.borrow_mut().push((view.id, known, available));
                view.measure(known, available)
            }
        });
        tree.set_root(FakeView::fixed(0, 0.0, 0.0), modifier, root.component_id());

        Self {
            root,
            tree,
            measure_calls,
        }
    }

    /// Adds a child component under the flex root, in component order, and
    /// returns it without inserting a view for it.
    fn new_component(&self) -> SetupContext {
        self.root.new_child()
    }

    /// Inserts a view and returns the id of the view it lands before.
    fn insert(
        &mut self,
        component: &SetupContext,
        view: FakeView,
        modifier: Modifier,
    ) -> Option<u32> {
        self.tree
            .insert_child(view, modifier, component.component_id())
            .map(|next| next.id)
    }

    /// Lays out into a container of the given size, as a platform view's
    /// layout pass does.
    fn layout(&mut self, width: f32, height: f32) -> LayoutOutput {
        self.tree.compute_layout(
            RunMode::PerformLayout,
            Size {
                width: Some(width),
                height: Some(height),
            },
            Size {
                width: AvailableSpace::Definite(width),
                height: AvailableSpace::Definite(height),
            },
            RequestedAxis::Both,
        )
    }

    /// Measures the container, as a platform view's size query does.
    fn measure(&mut self, known: Size<Option<f32>>, available: Size<AvailableSpace>) -> Size<f32> {
        self.measure_calls.borrow_mut().clear();
        self.tree
            .compute_layout(RunMode::ComputeSize, known, available, RequestedAxis::Both)
            .size
    }

    fn ids(&self) -> Vec<u32> {
        self.tree.iter().map(|(view, _)| view.id).collect()
    }

    fn frames(&self) -> Vec<Frame> {
        self.tree
            .iter()
            .map(|(view, layout)| {
                let layout = layout.expect("child was not laid out");
                frame(
                    view.id,
                    layout.location.x,
                    layout.location.y,
                    layout.size.width,
                    layout.size.height,
                )
            })
            .collect()
    }
}

fn row() -> FlexProps {
    FlexProps::default()
}

fn column() -> FlexProps {
    FlexProps {
        direction: FlexDirection::Column,
        ..Default::default()
    }
}

fn unconstrained() -> Size<Option<f32>> {
    Size {
        width: None,
        height: None,
    }
}

// Ordering

#[test]
fn children_are_kept_in_component_order_whatever_the_insertion_order() {
    let mut h = Harness::new(row());
    let a = h.new_component();
    let b = h.new_component();
    let c = h.new_component();

    h.insert(&c, FakeView::fixed(3, 10.0, 10.0), Modifier::new());
    h.insert(&a, FakeView::fixed(1, 10.0, 10.0), Modifier::new());
    h.insert(&b, FakeView::fixed(2, 10.0, 10.0), Modifier::new());

    assert_eq!(h.ids(), [1, 2, 3]);

    h.layout(100.0, 10.0);
    assert_eq!(
        h.frames(),
        [
            frame(1, 0.0, 0.0, 10.0, 10.0),
            frame(2, 10.0, 0.0, 10.0, 10.0),
            frame(3, 20.0, 0.0, 10.0, 10.0),
        ]
    );
}

#[test]
fn a_view_from_a_nested_component_sorts_by_its_ancestor() {
    // Show/Switch put their content one or more components below the flex
    // child, so the view's component is a descendant of the flex child.
    let mut h = Harness::new(row());
    let a = h.new_component();
    let b = h.new_component();
    let c = h.new_component();
    let b_content = b.new_child().new_child();

    assert_eq!(
        h.insert(&a, FakeView::fixed(1, 10.0, 10.0), Modifier::new()),
        None
    );
    assert_eq!(
        h.insert(&c, FakeView::fixed(3, 10.0, 10.0), Modifier::new()),
        None
    );
    assert_eq!(
        h.insert(&b_content, FakeView::fixed(2, 10.0, 10.0), Modifier::new()),
        Some(3)
    );

    assert_eq!(h.ids(), [1, 2, 3]);
}

#[test]
fn removed_then_reinserted_child_returns_to_its_slot() {
    let mut h = Harness::new(row());
    let a = h.new_component();
    let b = h.new_component();
    let c = h.new_component();
    let view_b = FakeView::fixed(2, 20.0, 10.0);

    h.insert(&a, FakeView::fixed(1, 10.0, 10.0), Modifier::new());
    h.insert(&b, view_b, Modifier::new());
    h.insert(&c, FakeView::fixed(3, 10.0, 10.0), Modifier::new());

    assert!(h.tree.remove_child(&view_b));
    assert!(!h.tree.remove_child(&view_b));
    assert_eq!(h.ids(), [1, 3]);

    h.layout(100.0, 10.0);
    assert_eq!(
        h.frames(),
        [
            frame(1, 0.0, 0.0, 10.0, 10.0),
            frame(3, 10.0, 0.0, 10.0, 10.0),
        ]
    );

    // The backend places the native view before the returned sibling.
    assert_eq!(h.insert(&b, view_b, Modifier::new()), Some(3));
    assert_eq!(h.ids(), [1, 2, 3]);

    h.layout(100.0, 10.0);
    assert_eq!(
        h.frames(),
        [
            frame(1, 0.0, 0.0, 10.0, 10.0),
            frame(2, 10.0, 0.0, 20.0, 10.0),
            frame(3, 30.0, 0.0, 10.0, 10.0),
        ]
    );
}

#[test]
fn inserting_for_an_existing_component_replaces_its_view_and_modifier() {
    let mut h = Harness::new(row());
    let a = h.new_component();
    let b = h.new_component();

    h.insert(&a, FakeView::fixed(1, 10.0, 10.0), Modifier::new());
    h.insert(&b, FakeView::fixed(2, 10.0, 10.0), Modifier::new());
    h.layout(100.0, 10.0);

    assert_eq!(
        h.insert(
            &a,
            FakeView::fixed(4, 10.0, 10.0),
            Modifier::new().width(30usize),
        ),
        Some(2)
    );
    assert_eq!(h.ids(), [4, 2]);

    h.layout(100.0, 10.0);
    assert_eq!(
        h.frames(),
        [
            frame(4, 0.0, 0.0, 30.0, 10.0),
            frame(2, 30.0, 0.0, 10.0, 10.0),
        ]
    );
}

// Measurement

#[test]
fn intrinsic_size_of_a_row_follows_the_requested_content_size() {
    let props = FlexProps {
        gap: FlexUnit::Absolute(5),
        ..row()
    };
    let mut h = Harness::with_root_modifier(props, Modifier::new().paddings(EdgeInsets::all(2)));
    let a = h.new_component();
    let b = h.new_component();
    h.insert(&a, FakeView::text(1, 30.0, 100.0, 10.0), Modifier::new());
    h.insert(&b, FakeView::fixed(2, 20.0, 15.0), Modifier::new());

    // Max-content: each child on one line, side by side.
    let max = h.measure(
        unconstrained(),
        Size {
            width: AvailableSpace::MaxContent,
            height: AvailableSpace::MaxContent,
        },
    );
    assert_eq!(max.width, 2.0 + 100.0 + 5.0 + 20.0 + 2.0);
    assert_eq!(max.height, 2.0 + 15.0 + 2.0);
    assert!(
        h.measure_calls
            .borrow()
            .iter()
            .any(|(id, _, available)| *id == 1 && available.width == AvailableSpace::MaxContent)
    );

    // Min-content: the text wraps to its widest word.
    let min = h.measure(
        unconstrained(),
        Size {
            width: AvailableSpace::MinContent,
            height: AvailableSpace::MaxContent,
        },
    );
    assert_eq!(min.width, 2.0 + 30.0 + 5.0 + 20.0 + 2.0);
    assert!(
        h.measure_calls
            .borrow()
            .iter()
            .any(|(id, _, available)| *id == 1 && available.width == AvailableSpace::MinContent)
    );
}

#[test]
fn height_for_width_of_a_column_wraps_text_to_the_known_width() {
    let mut h = Harness::new(column());
    let a = h.new_component();
    let b = h.new_component();
    h.insert(&a, FakeView::text(1, 30.0, 100.0, 10.0), Modifier::new());
    h.insert(&b, FakeView::fixed(2, 20.0, 15.0), Modifier::new());

    // A platform asking "how tall are you at 50 wide?" (GTK
    // height-for-width, UIKit sizeThatFits:).
    let size = h.measure(
        Size {
            width: Some(50.0),
            height: None,
        },
        Size {
            width: AvailableSpace::Definite(50.0),
            height: AvailableSpace::MaxContent,
        },
    );
    assert_eq!(size.width, 50.0);
    // 100 wide text at 50 wide takes two lines, then the 15 tall box.
    assert_eq!(size.height, 20.0 + 15.0);
}

#[test]
fn a_fixed_width_modifier_constrains_every_measurement_to_that_width() {
    let mut h = Harness::new(column());
    let a = h.new_component();
    h.insert(
        &a,
        FakeView::text(1, 30.0, 100.0, 10.0),
        Modifier::new().width(25usize),
    );

    h.layout(200.0, 200.0);

    // 100 wide text at 25 wide takes four lines.
    assert_eq!(h.frames(), [frame(1, 0.0, 0.0, 25.0, 40.0)]);
    // Sizing passes give the width as a known dimension. The final layout
    // pass gives none and passes it as definite available space instead,
    // which is how taffy's leaf layout works, so a backend measurer must
    // honour both.
    let calls = h.measure_calls.borrow();
    assert!(!calls.is_empty());
    for (id, known, available) in calls.iter() {
        assert_eq!(*id, 1);
        assert!(
            known.width == Some(25.0) || available.width == AvailableSpace::Definite(25.0),
            "measured without the fixed width: {known:?} {available:?}"
        );
    }
}

#[test]
fn a_fully_sized_child_takes_its_modifier_size_over_its_measured_size() {
    let mut h = Harness::new(row());
    let a = h.new_component();
    h.insert(
        &a,
        FakeView::fixed(1, 10.0, 10.0),
        Modifier::new().sized(30usize, 40usize),
    );

    h.layout(200.0, 200.0);

    assert_eq!(h.frames(), [frame(1, 0.0, 0.0, 30.0, 40.0)]);
}

// Gap and padding

#[test]
fn padding_insets_children_and_gap_separates_them() {
    let props = FlexProps {
        gap: FlexUnit::Absolute(8),
        align_items: AlignItems::Start,
        ..row()
    };
    let padding = EdgeInsets {
        top: 5,
        right: 7,
        bottom: 9,
        left: 11,
    };
    let mut h = Harness::with_root_modifier(props, Modifier::new().paddings(padding));
    let a = h.new_component();
    let b = h.new_component();
    let c = h.new_component();
    h.insert(&a, FakeView::fixed(1, 10.0, 10.0), Modifier::new());
    h.insert(&b, FakeView::fixed(2, 20.0, 20.0), Modifier::new());
    h.insert(&c, FakeView::fixed(3, 30.0, 30.0), Modifier::new());

    h.layout(200.0, 100.0);

    assert_eq!(
        h.frames(),
        [
            frame(1, 11.0, 5.0, 10.0, 10.0),
            frame(2, 29.0, 5.0, 20.0, 20.0),
            frame(3, 57.0, 5.0, 30.0, 30.0),
        ]
    );
}

#[test]
fn a_percent_gap_resolves_against_the_container() {
    let props = FlexProps {
        gap: FlexUnit::Percent(10),
        ..row()
    };
    let mut h = Harness::new(props);
    let a = h.new_component();
    let b = h.new_component();
    h.insert(&a, FakeView::fixed(1, 10.0, 10.0), Modifier::new());
    h.insert(&b, FakeView::fixed(2, 10.0, 10.0), Modifier::new());

    h.layout(200.0, 10.0);

    assert_eq!(
        h.frames(),
        [
            frame(1, 0.0, 0.0, 10.0, 10.0),
            frame(2, 30.0, 0.0, 10.0, 10.0),
        ]
    );
}

#[test]
fn a_column_stacks_children_and_stretches_them_across() {
    let props = FlexProps {
        gap: FlexUnit::Absolute(4),
        ..column()
    };
    let mut h = Harness::new(props);
    let a = h.new_component();
    let b = h.new_component();
    h.insert(&a, FakeView::fixed(1, 10.0, 10.0), Modifier::new());
    h.insert(&b, FakeView::fixed(2, 20.0, 20.0), Modifier::new());

    h.layout(100.0, 200.0);

    assert_eq!(
        h.frames(),
        [
            frame(1, 0.0, 0.0, 100.0, 10.0),
            frame(2, 0.0, 14.0, 100.0, 20.0),
        ]
    );
}

// Flex item props

#[test]
fn free_space_is_shared_by_flex_grow() {
    let mut h = Harness::new(row());
    let a = h.new_component();
    let b = h.new_component();
    let c = h.new_component();
    h.insert(
        &a,
        FakeView::fixed(1, 20.0, 10.0),
        Modifier::new().with(&KEY_FLEX_GROW, || 1.0f32),
    );
    h.insert(&b, FakeView::fixed(2, 20.0, 10.0), Modifier::new());
    h.insert(
        &c,
        FakeView::fixed(3, 20.0, 10.0),
        Modifier::new().with(&KEY_FLEX_GROW, || 3.0f32),
    );

    h.layout(140.0, 10.0);

    // 80 free: a gets 20, c gets 60.
    assert_eq!(
        h.frames(),
        [
            frame(1, 0.0, 0.0, 40.0, 10.0),
            frame(2, 40.0, 0.0, 20.0, 10.0),
            frame(3, 60.0, 0.0, 80.0, 10.0),
        ]
    );
}

#[test]
fn children_do_not_shrink_unless_asked_to() {
    let mut h = Harness::new(row());
    let a = h.new_component();
    let b = h.new_component();
    h.insert(&a, FakeView::fixed(1, 60.0, 10.0), Modifier::new());
    h.insert(
        &b,
        FakeView::text(2, 20.0, 60.0, 10.0),
        Modifier::new().with(&KEY_FLEX_SHRINK, || 1.0f32),
    );

    h.layout(100.0, 30.0);

    // Only the text gives up space, and wraps to two lines to do it.
    let frames = h.frames();
    assert_eq!(frames[0], frame(1, 0.0, 0.0, 60.0, 30.0));
    assert_eq!((frames[1].x, frames[1].width), (60.0, 40.0));
}

#[test]
fn justify_content_and_align_items_place_children() {
    let props = FlexProps {
        justify_content: JustifyContent::Center,
        align_items: AlignItems::End,
        ..row()
    };
    let mut h = Harness::new(props);
    let a = h.new_component();
    let b = h.new_component();
    h.insert(&a, FakeView::fixed(1, 20.0, 10.0), Modifier::new());
    h.insert(&b, FakeView::fixed(2, 20.0, 20.0), Modifier::new());

    h.layout(100.0, 50.0);

    assert_eq!(
        h.frames(),
        [
            frame(1, 30.0, 40.0, 20.0, 10.0),
            frame(2, 50.0, 30.0, 20.0, 20.0),
        ]
    );
}

#[test]
fn rtl_layout_direction_mirrors_row_order() {
    let mut h = Harness::new(FlexProps {
        align_items: AlignItems::Start,
        ..row()
    });
    let a = h.new_component();
    let b = h.new_component();
    h.insert(&a, FakeView::fixed(1, 20.0, 10.0), Modifier::new());
    h.insert(&b, FakeView::fixed(2, 30.0, 10.0), Modifier::new());

    h.tree.set_direction(crate::widgets::LayoutDirection::Rtl);
    h.layout(100.0, 40.0);

    // In RTL, the first child starts at the right edge (x = 80), followed by the second (x = 50).
    assert_eq!(
        h.frames(),
        [
            frame(1, 80.0, 0.0, 20.0, 10.0),
            frame(2, 50.0, 0.0, 30.0, 10.0),
        ]
    );
}

// Wrap

#[test]
fn wrap_moves_overflowing_children_to_a_new_line() {
    let props = FlexProps {
        wrap: FlexWrap::Wrap,
        gap: FlexUnit::Absolute(5),
        align_items: AlignItems::Start,
        ..row()
    };
    let mut h = Harness::new(props);
    let views = [
        FakeView::fixed(1, 40.0, 20.0),
        FakeView::fixed(2, 40.0, 10.0),
        FakeView::fixed(3, 40.0, 20.0),
    ];
    for view in views {
        let component = h.new_component();
        h.insert(&component, view, Modifier::new());
    }

    let size = h.measure(
        Size {
            width: Some(100.0),
            height: None,
        },
        Size {
            width: AvailableSpace::Definite(100.0),
            height: AvailableSpace::MaxContent,
        },
    );
    assert_eq!(size.height, 20.0 + 5.0 + 20.0);

    h.layout(100.0, size.height);
    assert_eq!(
        h.frames(),
        [
            frame(1, 0.0, 0.0, 40.0, 20.0),
            frame(2, 45.0, 0.0, 40.0, 10.0),
            frame(3, 0.0, 25.0, 40.0, 20.0),
        ]
    );
}

#[test]
fn without_wrap_children_overflow_on_one_line() {
    let mut h = Harness::new(row());
    for id in 1..=3 {
        let component = h.new_component();
        h.insert(&component, FakeView::fixed(id, 40.0, 20.0), Modifier::new());
    }

    h.layout(100.0, 20.0);

    let xs: Vec<f32> = h.frames().iter().map(|f| f.x).collect();
    assert_eq!(xs, [0.0, 40.0, 80.0]);
}

// Props

#[test]
fn changing_props_changes_the_next_layout() {
    let mut h = Harness::new(row());
    let a = h.new_component();
    let b = h.new_component();
    h.insert(&a, FakeView::fixed(1, 10.0, 10.0), Modifier::new());
    h.insert(&b, FakeView::fixed(2, 10.0, 10.0), Modifier::new());

    h.layout(100.0, 100.0);
    assert_eq!(h.frames()[1].x, 10.0);

    h.tree.set_props(FlexProps {
        align_items: AlignItems::Start,
        ..column()
    });
    h.layout(100.0, 100.0);
    assert_eq!(
        h.frames(),
        [
            frame(1, 0.0, 0.0, 10.0, 10.0),
            frame(2, 0.0, 10.0, 10.0, 10.0),
        ]
    );
}

// Nesting

/// A Flex nested in another is a leaf of the outer tree, measured by running
/// its own tree. Both trees see its padding: the inner one lays children out
/// inside it, and taffy adds it around the leaf. `measure_as_leaf` measures
/// inside the padding so it counts once.
#[test]
fn a_nested_container_counts_its_padding_once() {
    let padding = Modifier::new().paddings(EdgeInsets::all(10));

    // The inner container: a column (so the text is as wide as it) holding
    // wrapping text that takes 200 on one line.
    let mut inner = Harness::with_root_modifier(column(), padding.clone());
    let text = inner.new_component();
    inner.insert(&text, FakeView::text(1, 20.0, 200.0, 20.0), Modifier::new());
    let inner = Rc::new(RefCell::new(inner.tree));

    // The outer container holds it as a leaf whose measurer runs it.
    let scope = ReactiveScope::new();
    let root = SetupContext::new_root(&scope);
    let mut outer = FlexTaffyContainer::new(scope, column(), {
        let inner = Rc::clone(&inner);
        move |_: &FakeView, known, available| inner.borrow_mut().measure_as_leaf(known, available)
    });
    outer.set_root(
        FakeView::fixed(0, 0.0, 0.0),
        Modifier::new(),
        root.component_id(),
    );
    outer.insert_child(
        FakeView::fixed(9, 0.0, 0.0),
        padding,
        root.new_child().component_id(),
    );

    // At 120 wide the text gets 100, so it wraps onto two lines: 40 high,
    // plus 10 of padding above and below.
    let size = outer.compute_layout(
        RunMode::ComputeSize,
        Size {
            width: Some(120.0),
            height: None,
        },
        Size {
            width: AvailableSpace::Definite(120.0),
            height: AvailableSpace::MaxContent,
        },
        RequestedAxis::Both,
    );
    assert_eq!(
        size.size,
        Size {
            width: 120.0,
            height: 60.0
        }
    );

    // Unconstrained, it is one line: 200 + 20 by 20 + 20.
    let size = outer.compute_layout(
        RunMode::ComputeSize,
        unconstrained(),
        Size {
            width: AvailableSpace::MaxContent,
            height: AvailableSpace::MaxContent,
        },
        RequestedAxis::Both,
    );
    assert_eq!(
        size.size,
        Size {
            width: 220.0,
            height: 40.0
        }
    );
}

#[test]
fn list_viewport_fits_beside_a_fixed_sibling_in_both_axes() {
    use crate::widgets::ListOrientation;
    use taffy::prelude::TaffyMaxContent;
    for (props, axis, expected) in [
        (
            column(),
            ListOrientation::Vertical,
            frame(2, 0., 20., 100., 80.),
        ),
        (
            row(),
            ListOrientation::Horizontal,
            frame(2, 20., 0., 80., 100.),
        ),
    ] {
        let mut harness = Harness::new(props);
        let header = harness.new_component();
        let list = harness.new_component();
        harness.insert(&header, FakeView::fixed(1, 20., 20.), Modifier::new());
        harness.insert(
            &list,
            FakeView::fixed(2, 1000., 1000.),
            axis.viewport_modifier(Modifier::new().with(&KEY_FLEX_GROW, 1.0_f32)),
        );
        // A containing page Flex first asks this column/row for its intrinsic
        // size. It must not expand to fit the scrollable content at that point.
        let intrinsic = harness.measure(unconstrained(), Size::MAX_CONTENT);
        match axis {
            ListOrientation::Vertical => assert_eq!(intrinsic.height, 20.),
            ListOrientation::Horizontal => assert_eq!(intrinsic.width, 20.),
        }
        harness.layout(100., 100.);
        assert_eq!(harness.frames()[1], expected);
    }
}
