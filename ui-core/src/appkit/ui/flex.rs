use crate::widgets::taffy::FlexTaffyContainer;
use crate::widgets::{
    CommonFlex, CommonModifiers, Modifier, NativeView, NativeViewRegistry, SizeSpec,
};
use objc2::rc::{Retained, Weak};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSControl, NSTextField, NSView, NSWindowOrderingMode};
use objc2_core_foundation::{CGFloat, CGPoint, CGSize};
use objc2_foundation::{NSObjectNSScriptClassDescription, NSObjectProtocol, NSRect, NSSize};
use reactive_core::{Component, ComponentId, FunctionTracker, SetupContext, Signal};
use std::cell::RefCell;
use std::rc::Rc;
use taffy::{AvailableSpace, LayoutOutput, RequestedAxis, RunMode, Size};
use tracing::instrument;

type ViewTree = FlexTaffyContainer<Retained<NSView>>;

struct ViewRegistry {
    tree: Rc<RefCell<ViewTree>>,
}

impl NativeViewRegistry<Retained<NSView>> for ViewRegistry {
    fn update_view(&self, component_id: ComponentId, view: Retained<NSView>, modifier: Modifier) {
        // Release the tree before calling AppKit: invalidating may measure this
        // Flex again synchronously, which borrows the tree.
        let (next, root_view) = {
            let mut tree = self.tree.borrow_mut();
            let next = tree.insert_child(view.clone(), modifier, component_id);
            (next, tree.root_view().unwrap().clone())
        };
        // Subview order is z-order and accessibility order: keep it in
        // component order by placing the view below its next sibling, or on
        // top when it is last. `.Below` relative to nil would put it below
        // every subview instead. Both calls move an existing subview.
        // Flex owns its children's frames. Keep them out of Auto Layout's
        // intrinsic sizing pass, even when a child is itself a Flex.
        view.setTranslatesAutoresizingMaskIntoConstraints(true);
        match next {
            Some(next) => root_view.addSubview_positioned_relativeTo(
                &view,
                NSWindowOrderingMode::Below,
                Some(&next),
            ),
            None => root_view.addSubview(&view),
        }
        root_view.setNeedsLayout(true);
        root_view.setNeedsUpdateConstraints(true);
        root_view.invalidateIntrinsicContentSize();
        invalidate_layout(&root_view);
    }

    fn clear_view(&self, _component_id: ComponentId, view: Retained<NSView>) {
        // See `update_view`: no tree borrow across AppKit calls.
        let root_view = {
            let mut tree = self.tree.borrow_mut();
            tree.remove_child(&view);
            tree.root_view().unwrap().clone()
        };
        view.removeFromSuperview();
        root_view.setNeedsLayout(true);
        root_view.setNeedsUpdateConstraints(true);
        root_view.invalidateIntrinsicContentSize();
        invalidate_layout(&root_view);
    }
}

struct FlexViewIvars {
    tree: Rc<RefCell<ViewTree>>,
    tracker: RefCell<Option<FunctionTracker>>,
}

define_class!(
    #[unsafe(super(NSControl))]
    #[thread_kind = MainThreadOnly]
    #[name = "ReactiveFlexView"]
    #[ivars = FlexViewIvars]
    struct ReactiveFlexView;

    unsafe impl NSObjectProtocol for ReactiveFlexView {}

    impl ReactiveFlexView {
        #[unsafe(method(layout))]
        fn layout(&self) {
            unsafe {
                let _: () = msg_send![super(self), layout];
            }
            self.layout_flex_subviews(self.frame().size);
        }

        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(intrinsicContentSize))]
        fn intrinsic_content_size(&self) -> NSSize {
            self.measure_intrinsic_size()
        }

        #[unsafe(method(sizeThatFits:))]
        fn size_that_fits(&self, proposed_size: NSSize) -> NSSize {
            self.measure_size_that_fits(proposed_size)
        }

        #[unsafe(method(setFrameSize:))]
        fn set_frame_size(&self, new_size: NSSize) {
            unsafe {
                let _: () = msg_send![super(self), setFrameSize: new_size];
            }
            // A frame change affects the layout proposal, not the intrinsic size.
            self.setNeedsLayout(true);
        }
    }
);

impl ReactiveFlexView {
    fn new(tree: Rc<RefCell<ViewTree>>) -> Retained<Self> {
        let this = Self::alloc(MainThreadMarker::new().unwrap()).set_ivars(FlexViewIvars {
            tree,
            tracker: Default::default(),
        });
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        this
    }

    fn mark_layout_dirty(&self) {
        self.invalidateIntrinsicContentSize();
        self.setNeedsUpdateConstraints(true);
        self.setNeedsLayout(true);
    }

    fn set_layout_tracker(&self, tracker: FunctionTracker) {
        self.ivars().tracker.borrow_mut().replace(tracker);
    }

    fn run_tracking<T>(&self, f: impl FnOnce() -> T) -> T {
        match self.ivars().tracker.borrow().as_ref() {
            Some(tracker) => tracker.run_tracking(f),
            None => f(),
        }
    }

    fn get_known_dimensions(modifier: &Modifier) -> Size<Option<f32>> {
        let size_spec_fixed = |spec: SizeSpec| match spec {
            SizeSpec::Fixed(s) => Some(s as f32),
            SizeSpec::Unspecified => None,
        };

        let (width, height) = modifier.get_size().read();

        Size {
            width: size_spec_fixed(width),
            height: size_spec_fixed(height),
        }
    }

    #[instrument(skip(self), ret, level = "debug")]
    fn measure_intrinsic_size(&self) -> NSSize {
        let mut tree = self.ivars().tree.borrow_mut();
        let output = self.run_tracking(|| {
            let known_dimensions = Self::get_known_dimensions(tree.root_modifier().unwrap());
            tree.compute_layout(
                RunMode::ComputeSize,
                known_dimensions,
                Size {
                    width: AvailableSpace::MaxContent,
                    height: AvailableSpace::MaxContent,
                },
                RequestedAxis::Both,
            )
        });

        NSSize {
            width: CGFloat::from(output.size.width),
            height: CGFloat::from(output.size.height),
        }
    }

    #[instrument(skip(self), ret, level = "debug")]
    fn measure_size_that_fits(&self, proposed_size: NSSize) -> NSSize {
        let mut tree = self.ivars().tree.borrow_mut();
        let output = self.run_tracking(|| {
            let known_dimensions = Self::get_known_dimensions(tree.root_modifier().unwrap());
            tree.compute_layout(
                RunMode::ComputeSize,
                known_dimensions,
                Size {
                    width: AvailableSpace::Definite(proposed_size.width as f32),
                    height: AvailableSpace::Definite(proposed_size.height as f32),
                },
                RequestedAxis::Both,
            )
        });

        NSSize {
            width: CGFloat::from(output.size.width),
            height: CGFloat::from(output.size.height),
        }
    }

    #[instrument(skip(self), level = "debug")]
    fn layout_flex_subviews(&self, my_size: CGSize) {
        let mut tree = self.ivars().tree.borrow_mut();
        self.run_tracking(|| {
            tree.compute_layout(
                RunMode::PerformLayout,
                Size {
                    width: Some(my_size.width as f32),
                    height: Some(my_size.height as f32),
                },
                Size {
                    width: AvailableSpace::Definite(my_size.width as f32),
                    height: AvailableSpace::Definite(my_size.height as f32),
                },
                RequestedAxis::Both,
            );
        });

        for (n, output) in tree.iter() {
            let rect = output
                .map(|layout| {
                    NSRect::new(
                        CGPoint::new(layout.location.x.into(), layout.location.y.into()),
                        CGSize::new(layout.size.width.into(), layout.size.height.into()),
                    )
                })
                .unwrap_or_default();

            if n.frame() != rect {
                tracing::debug!(?rect, view = view_debug_name(n), "Layout output");
                n.setFrame(rect);
            }
        }
    }

    /// This view's size, padding included.
    fn measure(
        &self,
        known_dimensions: Size<Option<f32>>,
        available_space: Size<AvailableSpace>,
    ) -> LayoutOutput {
        let mut tree = self.ivars().tree.borrow_mut();
        self.run_tracking(|| {
            tree.compute_layout(
                RunMode::ComputeSize,
                known_dimensions,
                available_space,
                RequestedAxis::Both,
            )
        })
    }

    /// This view's size inside its padding, as a leaf of a parent Flex.
    fn measure_as_leaf(
        &self,
        known_dimensions: Size<Option<f32>>,
        available_space: Size<AvailableSpace>,
    ) -> Size<f32> {
        let mut tree = self.ivars().tree.borrow_mut();
        self.run_tracking(|| tree.measure_as_leaf(known_dimensions, available_space))
    }
}

pub type Flex = CommonFlex<Retained<NSView>>;

/// Dirties every view up to and including the first one that is not a Flex
/// or a Stack, since their sizes can depend on `view`'s. Call it when a prop changes a
/// view's natural size: the frames Flex sets are not recomputed by
/// `invalidateIntrinsicContentSize` alone. A list cell is the usual non-Flex
/// end, and it resizes itself when its intrinsic size is invalidated.
pub(crate) fn invalidate_layout(view: &NSView) {
    // SAFETY: called on the main thread; `superview` returns a retained
    // reference, so it stays valid while we walk up.
    let mut current = unsafe { view.superview() };
    while let Some(parent) = current {
        if let Some(stack) = parent.downcast_ref::<super::stack::ReactiveStackView>() {
            stack.mark_layout_dirty();
            current = unsafe { parent.superview() };
            continue;
        }
        match parent.downcast_ref::<ReactiveFlexView>() {
            Some(flex) => flex.mark_layout_dirty(),
            None => {
                parent.invalidateIntrinsicContentSize();
                parent.setNeedsLayout(true);
                if parent
                    .downcast_ref::<super::pressable::PressableButton>()
                    .is_some()
                {
                    current = unsafe { parent.superview() };
                    continue;
                }
                if let Some(scroll) = parent.enclosingScrollView()
                    && let Some(scroll) =
                        scroll.downcast_ref::<super::scroll_view::ReactiveScrollView>()
                {
                    scroll.setNeedsLayout(true);
                }
                break;
            }
        }
        current = unsafe { parent.superview() };
    }
}

fn propose_size(v: AvailableSpace) -> CGFloat {
    match v {
        AvailableSpace::Definite(width) => width as CGFloat,
        AvailableSpace::MinContent => 0.5, // 0 is special - it means no constraint, so we use a very small number to get the min content size
        AvailableSpace::MaxContent => CGFloat::INFINITY,
    }
}

fn view_debug_name(v: &Retained<NSView>) -> String {
    if let Some(v) = v.downcast_ref::<NSTextField>() {
        format!("{}(text = {})", v.className(), v.stringValue())
    } else {
        v.className().to_string()
    }
}

#[instrument(skip(v), ret, level = "debug", fields(view = view_debug_name(v)))]
fn measure_native_view(
    v: &Retained<NSView>,
    known_dimensions: Size<Option<f32>>,
    available_space: Size<AvailableSpace>,
) -> Size<f32> {
    // A nested Flex applies its own padding, which taffy also adds around a
    // leaf: measure it inside its padding.
    if let Some(v) = v.downcast_ref::<ReactiveFlexView>() {
        return v.measure_as_leaf(known_dimensions, available_space);
    }

    match (
        known_dimensions.width,
        known_dimensions.height,
        available_space.width,
        available_space.height,
    ) {
        (Some(width), Some(height), _, _) => Size { width, height },

        // Given no fixed size, want to know natural size
        (None, None, available_width, available_height) => size_that_fits(
            v,
            propose_size(available_width),
            propose_size(available_height),
        ),

        // Given a fixed width, and wanting to know a height
        (Some(width), None, _, _) => {
            let height = size_that_fits(v, width.into(), CGFloat::INFINITY).height;
            Size { width, height }
        }

        // Given a fixed height, wanting to know a width (this should be rare)
        (None, Some(height), _, _) => {
            let width = size_that_fits(v, CGFloat::INFINITY, height.into()).width;
            Size { width, height }
        }
    }
}

/// `view`'s whole size, padding included, for a container that isn't a Flex
/// (a list item, say).
pub(crate) fn measure_view(
    view: &Retained<NSView>,
    known_dimensions: Size<Option<f32>>,
    available_space: Size<AvailableSpace>,
) -> Size<f32> {
    match view.downcast_ref::<ReactiveFlexView>() {
        Some(flex) => flex.measure(known_dimensions, available_space).size,
        None => measure_native_view(view, known_dimensions, available_space),
    }
}

fn finite_or_fallback(measured: CGFloat, fallback: CGFloat) -> f32 {
    let measured = measured as f32;
    if measured.is_finite() {
        return measured.max(0.0);
    }
    let fallback = fallback as f32;
    if fallback.is_finite() {
        fallback.max(0.0)
    } else {
        0.0
    }
}

fn size_that_fits(v: &NSView, width: CGFloat, height: CGFloat) -> Size<f32> {
    if let Some(control) = v.downcast_ref::<NSControl>() {
        // Some AppKit controls (such as NSSlider) echo back an unconstrained
        // `CGFloat::INFINITY` from `sizeThatFits:`; fall back to `fittingSize`
        // on any non-finite axis so Auto Layout never receives an infinite size.
        let size = control.sizeThatFits(NSSize::new(width, height));
        if (size.width as f32).is_finite() && (size.height as f32).is_finite() {
            return Size {
                width: (size.width as f32).max(0.0),
                height: (size.height as f32).max(0.0),
            };
        }
        let fitting = v.fittingSize();
        return Size {
            width: finite_or_fallback(size.width, fitting.width),
            height: finite_or_fallback(size.height, fitting.height),
        };
    }

    let fitting = v.fittingSize();
    Size {
        width: finite_or_fallback(fitting.width, 0.0),
        height: finite_or_fallback(fitting.height, 0.0),
    }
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

        let tree = Rc::new(RefCell::new(ViewTree::new(
            ctx.scope(),
            props.read(),
            measure_native_view,
        )));

        let my_view = {
            let tree = tree.clone();
            let component_id = ctx.component_id();
            NativeView::from_parts(
                {
                    let modifier = modifier.clone();
                    move |_| {
                        let view = ReactiveFlexView::new(tree.clone());
                        tree.borrow_mut().set_root(
                            view.clone().into_super().into_super(),
                            modifier,
                            component_id,
                        );
                        view.setTranslatesAutoresizingMaskIntoConstraints(false);
                        view
                    }
                },
                |view: Retained<ReactiveFlexView>| view.into_super().into_super(),
                |_, _| {},
                modifier,
                &super::VIEW_REGISTRY_KEY,
            )
            .setup_in_component(ctx)
        };

        if let Some(surface) = surface {
            super::surface::bind(ctx, my_view.clone().into_super().into_super(), surface);
        }

        let my_view_weak = Weak::from_retained(&my_view);
        // Re-layout when a signal read during layout (e.g. a modifier) changes.
        let tracker = ctx.create_fn_tracking(move || {
            if let Some(my_view) = my_view_weak.load() {
                my_view.mark_layout_dirty();
                invalidate_layout(&my_view);
            }
        });
        my_view.set_layout_tracker(tracker);

        let layout_direction = ctx.use_context(&crate::widgets::LAYOUT_DIRECTION);
        ctx.create_effect({
            let tree = tree.clone();
            move |_, _| {
                let props = props.read();
                let direction = layout_direction.read().unwrap_or_default();
                let root_view = tree.borrow().root_view().cloned();
                {
                    let mut tree = tree.borrow_mut();
                    tree.set_props(props);
                    tree.set_direction(direction);
                }
                if let Some(root_view) = root_view {
                    root_view.invalidateIntrinsicContentSize();
                    root_view.setNeedsUpdateConstraints(true);
                    root_view.setNeedsLayout(true);
                }
            }
        });

        for child in children {
            let tree = tree.clone();
            ctx.child(move |child_ctx: &mut SetupContext| {
                child_ctx
                    .set_static_context(&super::VIEW_REGISTRY_KEY, Rc::new(ViewRegistry { tree }));
                child_ctx.boxed_child(child);
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_finite_measured_axis_falls_back_to_fitting_size() {
        assert_eq!(finite_or_fallback(120.0, 0.0), 120.0);
        assert_eq!(finite_or_fallback(CGFloat::INFINITY, 24.0), 24.0);
        assert_eq!(finite_or_fallback(CGFloat::MAX, 0.0), 0.0);
        assert_eq!(finite_or_fallback(CGFloat::INFINITY, -1.0), 0.0);
        assert_eq!(finite_or_fallback(CGFloat::NAN, CGFloat::INFINITY), 0.0);
    }
}
