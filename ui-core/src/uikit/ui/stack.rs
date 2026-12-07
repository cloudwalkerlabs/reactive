//! `Stack` as a `UIView` subclass whose `layoutSubviews` and `sizeThatFits:`
//! run the shared [`StackLayout`]: children overlap in component order, each
//! placed by the stack's alignment.

use super::flex::{invalidate_layout, measure_view};
use crate::widgets::{self, Alignment, Modifier, NativeView, NativeViewRegistry, StackLayout};
use objc2::rc::{Retained, Weak};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_core_foundation::{CGFloat, CGPoint, CGRect, CGSize};
use objc2_foundation::NSObjectProtocol;
use objc2_ui_kit::UIView;
use reactive_core::{
    BoxedComponent, Component, ComponentId, FunctionTracker, SetupContext, Signal,
};
use std::cell::RefCell;
use std::rc::Rc;
use taffy::{AvailableSpace, Size};

type Layout = StackLayout<Retained<UIView>>;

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
    // SAFETY: UIView has no subclassing requirements and this class does not
    // implement Drop.
    #[unsafe(super(UIView))]
    #[thread_kind = MainThreadOnly]
    #[name = "ReactiveStackView"]
    #[ivars = StackViewIvars]
    pub(crate) struct ReactiveStackView;

    unsafe impl NSObjectProtocol for ReactiveStackView {}

    impl ReactiveStackView {
        #[unsafe(method(layoutSubviews))]
        fn layout_subviews(&self) {
            unsafe {
                let _: () = msg_send![super(self), layoutSubviews];
            }
            self.layout_children();
        }

        #[unsafe(method(sizeThatFits:))]
        fn size_that_fits(&self, proposed: CGSize) -> CGSize {
            self.measure((limit(proposed.width), limit(proposed.height)))
        }

        #[unsafe(method(intrinsicContentSize))]
        fn intrinsic_content_size(&self) -> CGSize {
            self.measure((None, None))
        }
    }
);

/// `sizeThatFits:` callers commonly pass zero or a huge value for "no limit".
fn limit(value: CGFloat) -> Option<f32> {
    (value > 0.0 && value < f32::MAX as CGFloat).then_some(value as f32)
}

fn measure_child(view: &Retained<UIView>, limit: (Option<f32>, Option<f32>)) -> (f32, f32) {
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

    pub(crate) fn measure(&self, limit: (Option<f32>, Option<f32>)) -> CGSize {
        let Some(layout) = self.ivars().layout.upgrade() else {
            return CGSize::ZERO;
        };
        let (width, height) = self.run_tracking(|| layout.borrow().measure(limit, measure_child));
        CGSize::new(width.ceil() as CGFloat, height.ceil() as CGFloat)
    }

    fn layout_children(&self) {
        let Some(layout) = self.ivars().layout.upgrade() else {
            return;
        };
        let bounds = self.bounds().size;
        let mut frames = Vec::new();
        self.run_tracking(|| {
            layout.borrow().layout(
                (bounds.width as f32, bounds.height as f32),
                measure_child,
                |view, (x, y, width, height)| {
                    frames.push((
                        view.clone(),
                        CGRect::new(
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

    fn mark_dirty(&self) {
        self.invalidateIntrinsicContentSize();
        self.setNeedsLayout();
        invalidate_layout(self);
    }
}

struct ViewRegistry {
    layout: Rc<RefCell<Layout>>,
    view: Retained<ReactiveStackView>,
}

impl NativeViewRegistry<Retained<UIView>> for ViewRegistry {
    fn update_view(&self, component_id: ComponentId, view: Retained<UIView>, modifier: Modifier) {
        let next = self
            .layout
            .borrow_mut()
            .insert(component_id, view.clone(), modifier);
        // Subview order is z-order: keep it in component order.
        match next {
            Some(next) => self.view.insertSubview_belowSubview(&view, &next),
            None => self.view.addSubview(&view),
        }
        self.view.mark_dirty();
    }

    fn clear_view(&self, _component_id: ComponentId, view: Retained<UIView>) {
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
            |view: Retained<ReactiveStackView>| view.into_super(),
            |_, _| {},
            Modifier::default(),
            &super::VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);

        if let Some(surface) = surface {
            super::surface::bind(ctx, view.clone().into_super(), surface);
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
                view.setNeedsLayout();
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
