//! `Flex` as a [`ViewGroupLayout`] that runs Taffy over the children of a
//! `ReactiveLayout`.
//!
//! Taffy works in dp so modifier values mean the same on every platform; the
//! conversion to and from pixels happens only at this boundary.

use super::layout::{
    ViewGroupLayout, attach, attached_layout, force_layout_view, layout_view, measure_spec,
    measure_view, new_layout_view, resolve_size,
};
use super::{FlexLayout, VIEW_REGISTRY_KEY};
use crate::android::JavaObject;
use crate::widgets::taffy::FlexTaffyContainer;
use crate::widgets::{
    CommonFlex, CommonModifiers, Modifier, NativeView, NativeViewRegistry, SizeSpec,
};
use jni::objects::JValue;
use reactive_core::{Component, ComponentId, FunctionTracker, SetupContext, Signal};
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use taffy::{AvailableSpace, RequestedAxis, RunMode, Size};

pub type Flex = CommonFlex<JavaObject>;

type ViewTree = FlexTaffyContainer<JavaObject>;

struct FlexState {
    tree: RefCell<ViewTree>,
    /// Pixels per dp.
    density: f32,
    /// Requests a new layout when a signal read while laying out (a child's
    /// modifier, say) changes.
    tracker: FunctionTracker,
    /// Set by `ReactiveLayout.requestLayout()` when this view or a descendant
    /// may have changed size; cleared before the next cached Taffy query.
    dirty: Cell<bool>,
    /// Set by the child measurer whenever a child view is probed via
    /// `measure_child` (a Taffy cache miss).
    measured_child: Rc<Cell<bool>>,
}

impl FlexState {
    fn to_px(&self, dp: f32) -> i32 {
        (dp * self.density).round() as i32
    }

    fn to_dp(&self, px: i32) -> f32 {
        px as f32 / self.density
    }
}

// --- Measuring children ------------------------------------------------------

/// Measures a child, all values in dp. A nested Flex runs Taffy directly,
/// inside its padding, which taffy adds around a leaf: `View.measure` would
/// return its whole size, padding included, so the padding would count twice.
/// Any other view is asked through `View.measure`.
///
/// The View system has no min-content query, so min-content is approximated
/// by offering zero width (`AT_MOST 0`): views then report their minimum,
/// e.g. a button its `minWidth`, a text view zero.
fn measure_child(
    view: &JavaObject,
    density: f32,
    known: Size<Option<f32>>,
    available: Size<AvailableSpace>,
) -> Size<f32> {
    if let Some(flex) = attached_layout(view)
        .and_then(|layout| (layout as Rc<dyn Any>).downcast::<FlexState>().ok())
    {
        return flex.measure_as_leaf(known, available);
    }

    use measure_spec::{AT_MOST, EXACTLY, UNSPECIFIED};
    let spec = |known: Option<f32>, available: AvailableSpace| match (known, available) {
        (Some(size), _) => measure_spec::make((size * density).round() as i32, EXACTLY),
        (None, AvailableSpace::Definite(size)) => {
            measure_spec::make((size * density).round() as i32, AT_MOST)
        }
        (None, AvailableSpace::MinContent) => measure_spec::make(0, AT_MOST),
        (None, AvailableSpace::MaxContent) => measure_spec::make(0, UNSPECIFIED),
    };

    let (width, height) = measure_view(
        view,
        spec(known.width, available.width),
        spec(known.height, available.height),
    );

    Size {
        width: known.width.unwrap_or(width as f32 / density),
        height: known.height.unwrap_or(height as f32 / density),
    }
}

// --- Measure and layout passes -------------------------------------------------

impl ViewGroupLayout for FlexState {
    fn invalidate(&self) {
        self.dirty.set(true);
    }

    fn measure(&self, width_spec: i32, height_spec: i32) -> (i32, i32) {
        if measure_spec::mode(width_spec) == measure_spec::EXACTLY
            && measure_spec::mode(height_spec) == measure_spec::EXACTLY
        {
            return (
                measure_spec::size(width_spec),
                measure_spec::size(height_spec),
            );
        }
        self.tracker
            .run_tracking(|| self.measure_tracked(width_spec, height_spec))
    }

    fn layout(&self, width: i32, height: i32) {
        // Collect placements first so no borrow is held while calling back
        // into the View system.
        let placements: Vec<_> = self.tracker.run_tracking(|| {
            let mut tree = self.tree.borrow_mut();
            if self.dirty.replace(false) {
                tree.clear_cache();
            }
            let size = Size {
                width: self.to_dp(width),
                height: self.to_dp(height),
            };
            tree.compute_layout_cached(
                RunMode::PerformLayout,
                size.map(Some),
                size.map(AvailableSpace::Definite),
                RequestedAxis::Both,
            );

            tree.iter()
                .filter_map(|(view, layout)| {
                    let layout = layout?;
                    // Round edges rather than sizes so adjacent children never
                    // leave a gap or overlap by a pixel.
                    let left = self.to_px(layout.location.x);
                    let top = self.to_px(layout.location.y);
                    let right = self.to_px(layout.location.x + layout.size.width);
                    let bottom = self.to_px(layout.location.y + layout.size.height);
                    Some((view.clone(), left, top, right, bottom))
                })
                .collect()
        });

        for (view, left, top, right, bottom) in placements {
            // Re-measure at the final size: views such as TextView lay out
            // their content during measure.
            measure_view(
                &view,
                measure_spec::make(right - left, measure_spec::EXACTLY),
                measure_spec::make(bottom - top, measure_spec::EXACTLY),
            );
            layout_view(&view, left, top, right, bottom);
        }
    }
}

impl FlexState {
    /// This Flex's size inside its padding, as a leaf of a parent Flex.
    fn measure_as_leaf(
        &self,
        known: Size<Option<f32>>,
        available: Size<AvailableSpace>,
    ) -> Size<f32> {
        // Probing children through `View.measure` (e.g. `AT_MOST 0` for
        // `MinContent`) mutates their internal measure state (such as
        // `TextView.mLayout`) while bypassing `View.measure` on this
        // `ReactiveLayout` itself. If this query misses Taffy's cache and
        // probes any child, force layout on this view so the parent's
        // subsequent `measure(EXACTLY)` + `layout()` cannot cache-skip our
        // `onLayout`, which must re-measure children at their final sizes.
        let root_view = self.tree.borrow().root_view().cloned();
        let prev_measured = self.measured_child.replace(false);
        let size = self.tracker.run_tracking(|| {
            let mut tree = self.tree.borrow_mut();
            if self.dirty.replace(false) {
                tree.clear_cache();
            }
            tree.measure_as_leaf_cached(known, available)
        });
        let did_measure = self.measured_child.replace(prev_measured);
        if did_measure && let Some(view) = root_view {
            force_layout_view(&view);
        }
        size
    }

    fn measure_tracked(&self, width_spec: i32, height_spec: i32) -> (i32, i32) {
        let mut tree = self.tree.borrow_mut();
        if self.dirty.replace(false) {
            tree.clear_cache();
        }

        let (fixed_width, fixed_height) = tree.root_modifier().unwrap().get_size().read();
        let axis = |spec: i32, fixed: SizeSpec| {
            let known = match (measure_spec::mode(spec), fixed) {
                (measure_spec::EXACTLY, _) => Some(self.to_dp(measure_spec::size(spec))),
                (_, SizeSpec::Fixed(size)) => Some(size as f32),
                _ => None,
            };
            let available = match measure_spec::mode(spec) {
                measure_spec::UNSPECIFIED => AvailableSpace::MaxContent,
                _ => AvailableSpace::Definite(self.to_dp(measure_spec::size(spec))),
            };
            (known, available)
        };

        let (known_width, available_width) = axis(width_spec, fixed_width);
        let (known_height, available_height) = axis(height_spec, fixed_height);

        let output = tree.compute_layout_cached(
            RunMode::ComputeSize,
            Size {
                width: known_width,
                height: known_height,
            },
            Size {
                width: available_width,
                height: available_height,
            },
            RequestedAxis::Both,
        );

        (
            resolve_size(self.to_px(output.size.width), width_spec),
            resolve_size(self.to_px(output.size.height), height_spec),
        )
    }
}

// --- Component -------------------------------------------------------------------

struct ViewRegistry {
    state: Rc<FlexState>,
    layout: FlexLayout,
}

impl NativeViewRegistry<JavaObject> for ViewRegistry {
    fn update_view(&self, component_id: ComponentId, view: JavaObject, modifier: Modifier) {
        let next = self
            .state
            .tree
            .borrow_mut()
            .insert_child(view.clone(), modifier, component_id);

        // Child order is drawing order and accessibility order: keep it in
        // component order by adding the view just before its next sibling.
        let parent = view.call_object("getParent", "()Landroid/view/ViewParent;", &[]);
        if parent.is_some_and(|parent| self.layout.is_same(parent.as_obj())) {
            self.layout.call_void(
                "removeView",
                "(Landroid/view/View;)V",
                &[JValue::Object(view.as_obj())],
            );
        }
        let index = next.map_or(-1, |next| {
            self.layout
                .call(
                    "indexOfChild",
                    "(Landroid/view/View;)I",
                    &[JValue::Object(next.as_obj())],
                )
                .i()
                .expect("int return")
        });
        self.layout.call_void(
            "addView",
            "(Landroid/view/View;I)V",
            &[JValue::Object(view.as_obj()), JValue::Int(index)],
        );
        self.layout.call_void("requestLayout", "()V", &[]);
    }

    fn clear_view(&self, _component_id: ComponentId, view: JavaObject) {
        self.state.tree.borrow_mut().remove_child(&view);
        self.layout.call_void(
            "removeView",
            "(Landroid/view/View;)V",
            &[JValue::Object(view.as_obj())],
        );
    }
}

pub(crate) fn display_density(ctx: &SetupContext) -> f32 {
    super::activity(ctx)
        .call_object("getResources", "()Landroid/content/res/Resources;", &[])
        .and_then(|r| r.call_object("getDisplayMetrics", "()Landroid/util/DisplayMetrics;", &[]))
        .expect("display metrics")
        .get_float_field("density")
}

impl Component for Flex {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        let Self {
            surface,
            props,
            children,
            modifier,
            ..
        } = *self;

        let layout = FlexLayout(new_layout_view(ctx));
        let density = display_density(ctx);
        let measured_child = Rc::new(Cell::new(false));
        let mut tree = ViewTree::new(ctx.scope(), props.read(), {
            let measured_child = measured_child.clone();
            move |view, known, available| {
                measured_child.set(true);
                measure_child(view, density, known, available)
            }
        });
        tree.set_root(layout.0.clone(), modifier.clone(), ctx.component_id());

        let tracker = ctx.create_fn_tracking({
            let layout = layout.clone();
            move || layout.call_void("requestLayout", "()V", &[])
        });
        let state = Rc::new(FlexState {
            tree: RefCell::new(tree),
            density,
            tracker,
            dirty: Cell::new(true),
            measured_child,
        });

        attach(ctx, &layout, state.clone());

        NativeView::from_parts(
            {
                let layout = layout.clone();
                move |_| layout
            },
            Into::into,
            |_, _| {},
            modifier,
            &VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);

        if let Some(surface) = surface {
            super::surface::bind(ctx, layout.0.clone(), surface);
        }

        let layout_direction = ctx.use_context(&crate::widgets::LAYOUT_DIRECTION);
        ctx.create_effect({
            let state = state.clone();
            let layout = layout.clone();
            move |_, _| {
                let direction = layout_direction.read().unwrap_or_default();
                {
                    let mut tree = state.tree.borrow_mut();
                    tree.set_props(props.read());
                    tree.set_direction(direction);
                }
                layout.call_void("requestLayout", "()V", &[]);
            }
        });

        for child in children {
            let registry: Rc<dyn NativeViewRegistry<_>> = Rc::new(ViewRegistry {
                state: state.clone(),
                layout: layout.clone(),
            });
            ctx.child(move |child_ctx: &mut SetupContext| {
                child_ctx.set_static_context(&VIEW_REGISTRY_KEY, registry);
                child_ctx.boxed_child(child);
            });
        }
    }
}
