//! `Stack` as an `NSControl` subclass (like Flex, so a parent measures it
//! through `sizeThatFits:`) whose `layout` runs the shared [`StackLayout`]:
//! children overlap in component order, each placed by the stack's
//! alignment.

use super::flex::{invalidate_layout, measure_view};
use crate::widgets::{self, Alignment, Modifier, NativeView, NativeViewRegistry, StackLayout};
use objc2::rc::{Retained, Weak};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSControl, NSView, NSWindowOrderingMode};
use objc2_core_foundation::{CGFloat, CGPoint, CGSize};
use objc2_foundation::{NSObjectProtocol, NSRect, NSSize};
use reactive_core::{
    BoxedComponent, Component, ComponentId, FunctionTracker, SetupContext, Signal,
};
use std::cell::RefCell;
use std::rc::Rc;
use taffy::{AvailableSpace, Size};

type Layout = StackLayout<Retained<NSView>>;

pub struct Stack {
    surface: Option<crate::widgets::surface::SurfaceSignal>,
    children: Vec<BoxedComponent>,
    alignment: Option<Box<dyn Signal<Value = Alignment>>>,
}

pub(crate) struct StackViewIvars {
    /// Weak: the component keeps the layout alive until it is disposed.
    layout: std::rc::Weak<RefCell<Layout>>,
    tracker: RefCell<Option<FunctionTracker>>,
}

define_class!(
    #[unsafe(super(NSControl))]
    #[thread_kind = MainThreadOnly]
    #[name = "ReactiveStackView"]
    #[ivars = StackViewIvars]
    pub(crate) struct ReactiveStackView;

    unsafe impl NSObjectProtocol for ReactiveStackView {}

    impl ReactiveStackView {
        #[unsafe(method(layout))]
        fn layout(&self) {
            unsafe {
                let _: () = msg_send![super(self), layout];
            }
            self.layout_children();
        }

        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(intrinsicContentSize))]
        fn intrinsic_content_size(&self) -> NSSize {
            self.measure((None, None))
        }

        #[unsafe(method(sizeThatFits:))]
        fn size_that_fits(&self, proposed: NSSize) -> NSSize {
            self.measure((limit(proposed.width), limit(proposed.height)))
        }
    }
);

/// `sizeThatFits:` callers pass zero or infinity for "no limit".
fn limit(value: CGFloat) -> Option<f32> {
    (value > 0.0 && value < f32::MAX as CGFloat).then_some(value as f32)
}

fn measure_child(view: &Retained<NSView>, limit: (Option<f32>, Option<f32>)) -> (f32, f32) {
    let space =
        |limit: Option<f32>| limit.map_or(AvailableSpace::MaxContent, AvailableSpace::Definite);
    let size = measure_view(
        view,
        Size::NONE,
        Size {
            width: space(limit.0),
            height: space(limit.1),
        },
    );
    (size.width, size.height)
}

impl ReactiveStackView {
    fn new(layout: &Rc<RefCell<Layout>>, mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(StackViewIvars {
            layout: Rc::downgrade(layout),
            tracker: Default::default(),
        });
        unsafe { msg_send![super(this), init] }
    }

    fn run_tracking<T>(&self, f: impl FnOnce() -> T) -> T {
        match self.ivars().tracker.borrow().as_ref() {
            Some(tracker) => tracker.run_tracking(f),
            None => f(),
        }
    }

    fn measure(&self, limit: (Option<f32>, Option<f32>)) -> NSSize {
        let Some(layout) = self.ivars().layout.upgrade() else {
            return NSSize::ZERO;
        };
        let (width, height) = self.run_tracking(|| layout.borrow().measure(limit, measure_child));
        NSSize::new(width.ceil() as CGFloat, height.ceil() as CGFloat)
    }

    fn layout_children(&self) {
        let Some(layout) = self.ivars().layout.upgrade() else {
            return;
        };
        let bounds = self.frame().size;
        let mut frames = Vec::new();
        self.run_tracking(|| {
            layout.borrow().layout(
                (bounds.width as f32, bounds.height as f32),
                measure_child,
                |view, (x, y, width, height)| {
                    frames.push((
                        view.clone(),
                        NSRect::new(
                            CGPoint::new(x as CGFloat, y as CGFloat),
                            CGSize::new(width as CGFloat, height as CGFloat),
                        ),
                    ))
                },
            )
        });
        for (view, frame) in frames {
            view.setFrame(frame);
        }
    }

    pub(crate) fn mark_layout_dirty(&self) {
        self.invalidateIntrinsicContentSize();
        self.setNeedsLayout(true);
    }

    fn mark_dirty(&self) {
        self.mark_layout_dirty();
        invalidate_layout(self);
    }
}

struct ViewRegistry {
    layout: Rc<RefCell<Layout>>,
    view: Retained<ReactiveStackView>,
}

impl NativeViewRegistry<Retained<NSView>> for ViewRegistry {
    fn update_view(&self, component_id: ComponentId, view: Retained<NSView>, modifier: Modifier) {
        // No layout borrow across AppKit calls: they may measure this stack.
        let next = self
            .layout
            .borrow_mut()
            .insert(component_id, view.clone(), modifier);
        // Subview order is z-order: keep it in component order. `.Below`
        // relative to nil would put it below every subview, so the last
        // child is added on top instead.
        match next {
            Some(next) => self.view.addSubview_positioned_relativeTo(
                &view,
                NSWindowOrderingMode::Below,
                Some(&next),
            ),
            None => self.view.addSubview(&view),
        }
        self.view.mark_dirty();
    }

    fn clear_view(&self, _component_id: ComponentId, view: Retained<NSView>) {
        self.layout.borrow_mut().remove(&view);
        view.removeFromSuperview();
        self.view.mark_dirty();
    }
}

impl widgets::Stack for Stack {
    fn new() -> Self {
        Self {
            surface: None,
            children: Vec::new(),
            alignment: None,
        }
    }

    fn alignment(mut self, alignment: impl Signal<Value = Alignment> + 'static) -> Self {
        self.alignment = Some(Box::new(alignment));
        self
    }

    fn surface_style(
        mut self,
        style: impl Signal<Value = crate::widgets::SurfaceStyle> + 'static,
    ) -> Self {
        self.surface = Some(Box::new(style));
        self
    }

    fn child(mut self, child: impl Component + 'static) -> Self {
        self.children.push(Box::new(child));
        self
    }
}

impl Component for Stack {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        let Self {
            surface,
            children,
            alignment,
        } = *self;

        let mtm = MainThreadMarker::new().expect("must be on main thread");
        let layout = Rc::new(RefCell::new(Layout::new(ctx.scope())));
        let view = ReactiveStackView::new(&layout, mtm);

        NativeView::from_parts(
            {
                let view = view.clone();
                move |_| view
            },
            |view: Retained<ReactiveStackView>| view.into_super().into_super(),
            |_, _| {},
            Modifier::default(),
            &super::VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);

        if let Some(surface) = surface {
            super::surface::bind(ctx, view.clone().into_super().into_super(), surface);
        }

        // Re-layout when a child's modifier read during layout changes.
        let weak = Weak::from_retained(&view);
        let tracker = ctx.create_fn_tracking(move || {
            if let Some(view) = weak.load() {
                view.mark_dirty();
            }
        });
        view.ivars().tracker.replace(Some(tracker));

        if let Some(alignment) = alignment {
            let layout = layout.clone();
            let view = view.clone();
            ctx.create_effect(move |_, _| {
                layout.borrow_mut().set_alignment(alignment.read());
                view.setNeedsLayout(true);
            });
        }

        let registry: Rc<dyn NativeViewRegistry<_>> = Rc::new(ViewRegistry { layout, view });
        for child in children {
            let registry = registry.clone();
            ctx.child(move |child_ctx: &mut SetupContext| {
                child_ctx.set_static_context(&super::VIEW_REGISTRY_KEY, registry);
                child_ctx.boxed_child(child);
            });
        }
    }
}
