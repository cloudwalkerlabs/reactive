//! `Stack` as a widget subclass whose `measure` and `size_allocate` run the
//! shared [`StackLayout`]: children overlap in component order, each placed
//! by the stack's alignment.

use crate::widgets::{Alignment, Modifier, NativeView, NativeViewRegistry, Stack, StackLayout};
use gtk4::prelude::*;
use gtk4::subclass::prelude::*;
use gtk4::{Orientation, Widget, glib, graphene, gsk};
use reactive_core::{
    BoxedComponent, Component, ComponentId, FunctionTracker, SetupContext, Signal,
};
use std::cell::RefCell;
use std::rc::Rc;

type Layout = StackLayout<Widget>;

pub struct GtkStack {
    surface: Option<crate::widgets::surface::SurfaceSignal>,
    children: Vec<BoxedComponent>,
    alignment: Option<Box<dyn Signal<Value = Alignment>>>,
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct ReactiveStackView {
        pub layout: RefCell<Option<Rc<RefCell<Layout>>>>,
        /// Queues a resize when a child's modifier read during layout
        /// changes.
        pub tracker: RefCell<Option<FunctionTracker>>,
    }

    impl ReactiveStackView {
        fn run_tracking<T>(&self, f: impl FnOnce(&Layout) -> T) -> Option<T> {
            let layout = self.layout.borrow().clone()?;
            let layout = layout.borrow();
            Some(match self.tracker.borrow().as_ref() {
                Some(tracker) => tracker.run_tracking(|| f(&layout)),
                None => f(&layout),
            })
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for ReactiveStackView {
        const NAME: &'static str = "ReactiveStackView";
        type Type = super::ReactiveStackView;
        type ParentType = Widget;
    }

    impl ObjectImpl for ReactiveStackView {
        fn dispose(&self) {
            while let Some(child) = self.obj().first_child() {
                child.unparent();
            }
        }
    }

    impl WidgetImpl for ReactiveStackView {
        fn measure(&self, orientation: Orientation, for_size: i32) -> (i32, i32, i32, i32) {
            let for_size = (for_size >= 0).then_some(for_size as f32);
            let limit = match orientation {
                Orientation::Horizontal => (None, for_size),
                _ => (for_size, None),
            };
            let size = self
                .run_tracking(|layout| layout.measure(limit, measure_child))
                .unwrap_or_default();
            let size = match orientation {
                Orientation::Horizontal => size.0,
                _ => size.1,
            };
            let size = size.ceil() as i32;
            (size, size, -1, -1)
        }

        fn size_allocate(&self, width: i32, height: i32, _baseline: i32) {
            let mut frames = Vec::new();
            self.run_tracking(|layout| {
                layout.layout(
                    (width as f32, height as f32),
                    measure_child,
                    |view, frame| frames.push((view.clone(), frame)),
                )
            });
            for (child, (x, y, width, height)) in frames {
                let transform = gsk::Transform::new().translate(&graphene::Point::new(x, y));
                child.allocate(
                    width.round() as i32,
                    height.round() as i32,
                    -1,
                    Some(transform),
                );
            }
        }
    }
}

glib::wrapper! {
    pub struct ReactiveStackView(ObjectSubclass<imp::ReactiveStackView>)
        @extends Widget;
}

/// A child's natural size within `limit`: its width for the height limit,
/// then its height for that width.
fn measure_child(view: &Widget, limit: (Option<f32>, Option<f32>)) -> (f32, f32) {
    let for_size = |size: Option<f32>| size.map_or(-1, |s| s.floor() as i32);
    let (_, natural_width, _, _) = view.measure(Orientation::Horizontal, for_size(limit.1));
    let width = limit
        .0
        .map_or(natural_width as f32, |l| (natural_width as f32).min(l));
    let (_, natural_height, _, _) = view.measure(Orientation::Vertical, width as i32);
    (width, natural_height as f32)
}

struct ViewRegistry {
    layout: Rc<RefCell<Layout>>,
    view: ReactiveStackView,
}

impl NativeViewRegistry<Widget> for ViewRegistry {
    fn update_view(&self, component_id: ComponentId, view: Widget, modifier: Modifier) {
        let next = self
            .layout
            .borrow_mut()
            .insert(component_id, view.clone(), modifier);
        // Child order is drawing order: keep it in component order.
        // `insert_before` also moves an existing child.
        view.insert_before(&self.view, next.as_ref());
        self.view.queue_resize();
    }

    fn clear_view(&self, _component_id: ComponentId, view: Widget) {
        self.layout.borrow_mut().remove(&view);
        if view.parent().as_ref() == Some(self.view.upcast_ref()) {
            view.unparent();
        }
        self.view.queue_resize();
    }
}

impl Stack for GtkStack {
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

    fn child(mut self, child: impl Component + 'static) -> Self {
        self.children.push(Box::new(child));
        self
    }

    fn surface_style(
        mut self,
        style: impl Signal<Value = crate::widgets::SurfaceStyle> + 'static,
    ) -> Self {
        self.surface = Some(Box::new(style));
        self
    }
}

impl Component for GtkStack {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        let GtkStack {
            surface,
            children,
            alignment,
        } = *self;

        let view: ReactiveStackView = glib::Object::new();
        let layout = Rc::new(RefCell::new(Layout::new(ctx.scope())));
        view.imp().layout.replace(Some(layout.clone()));

        let tracker = ctx.create_fn_tracking({
            let view = view.downgrade();
            move || {
                if let Some(view) = view.upgrade() {
                    view.queue_resize();
                }
            }
        });
        view.imp().tracker.replace(Some(tracker));

        NativeView::from_parts(
            {
                let view = view.clone();
                move |_| view
            },
            |view| view.upcast(),
            |_, _| {},
            Modifier::default(),
            &super::VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);

        if let Some(surface) = surface {
            super::surface::bind(ctx, view.clone().upcast(), surface);
        }

        if let Some(alignment) = alignment {
            let layout = layout.clone();
            let view = view.clone();
            ctx.create_effect(move |_, _| {
                layout.borrow_mut().set_alignment(alignment.read());
                view.queue_allocate();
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
