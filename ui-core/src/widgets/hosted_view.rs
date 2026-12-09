use crate::widgets::{Modifier, NativeViewRegistry};
use reactive_core::{ComponentId, ContextKey, ReactiveScope, SetupContext, WeakReactiveScope};
use std::cell::RefCell;
use std::rc::Rc;

/// A component subtree mounted for a native container that manages its child
/// directly. The subtree registers its root view in a private registry.
/// Use a stable container such as a Flex if the content can produce multiple
/// views or change which component is at the root.
pub struct HostedView<V: 'static> {
    scope: WeakReactiveScope,
    component: ComponentId,
    registry: Rc<RootRegistry<V>>,
}

impl<V: Clone + 'static> HostedView<V> {
    pub fn new(
        scope: &ReactiveScope,
        parent: ComponentId,
        registry_key: &'static ContextKey<Rc<dyn NativeViewRegistry<V>>>,
        setup: impl FnOnce(&mut SetupContext),
    ) -> Self {
        let registry = Rc::new(RootRegistry(RefCell::new(None)));
        let (component, ()) = scope.setup_child(parent, |ctx| {
            ctx.set_static_context(
                registry_key,
                registry.clone() as Rc<dyn NativeViewRegistry<V>>,
            );
            setup(ctx);
        });
        Self {
            scope: scope.downgrade(),
            component,
            registry,
        }
    }

    /// Returns the root view currently registered by the hosted subtree.
    pub fn view(&self) -> Option<V> {
        self.registry
            .0
            .borrow()
            .as_ref()
            .map(|(_, view)| view.clone())
    }
}

impl<V: 'static> Drop for HostedView<V> {
    fn drop(&mut self) {
        if let Some(scope) = self.scope.upgrade() {
            scope.dispose_component(self.component);
        }
    }
}

struct RootRegistry<V>(RefCell<Option<(ComponentId, V)>>);

impl<V> NativeViewRegistry<V> for RootRegistry<V> {
    fn update_view(&self, component: ComponentId, view: V, _modifier: Modifier) {
        let mut root = self.0.borrow_mut();
        if root
            .as_ref()
            .is_some_and(|(current, _)| *current != component)
        {
            tracing::warn!("A hosted subtree registered multiple root views; keeping the last");
        }
        *root = Some((component, view));
    }

    fn clear_view(&self, component: ComponentId, _view: V) {
        let mut root = self.0.borrow_mut();
        if root
            .as_ref()
            .is_some_and(|(current, _)| *current == component)
        {
            *root = None;
        }
    }
}

/// Wraps a screen or tab page in a column Flex so the hosted container always
/// receives one stable root view, and lets any child without an explicit height
/// or flex-grow fill the page vertically.
#[cfg(any(
    test,
    feature = "android",
    feature = "appkit",
    feature = "gtk",
    feature = "uikit",
    feature = "winui",
    feature = "test-utils"
))]
pub(crate) fn page_content<P: super::Platform>(
    content: reactive_core::BoxedComponent,
) -> reactive_core::BoxedComponent {
    use super::{
        AlignItems, CommonModifiers, Flex, FlexDirection, FlexProps, FlexUnit, KEY_FLEX_BASIS,
        KEY_FLEX_GROW, KEY_FLEX_SHRINK, SizeSpec,
    };
    use reactive_core::{IntoSignal, Signal};

    struct FillRegistry<V>(Rc<dyn NativeViewRegistry<V>>);

    impl<V> NativeViewRegistry<V> for FillRegistry<V> {
        fn update_view(&self, component_id: ComponentId, view: V, modifier: Modifier) {
            let modifier = if modifier.get(&KEY_FLEX_GROW).is_none() {
                let size = modifier.get_size();
                modifier.with(&KEY_FLEX_GROW, move || {
                    if matches!(size.read().1, SizeSpec::Fixed(_)) {
                        0.0_f32
                    } else {
                        1.0_f32
                    }
                })
            } else {
                modifier
            };
            let modifier = if modifier.get(&KEY_FLEX_SHRINK).is_none() {
                let size = modifier.get_size();
                modifier.with(&KEY_FLEX_SHRINK, move || {
                    if matches!(size.read().1, SizeSpec::Fixed(_)) {
                        0.0_f32
                    } else {
                        1.0_f32
                    }
                })
            } else {
                modifier
            };
            let modifier = if modifier.get(&KEY_FLEX_BASIS).is_none()
                && !matches!(modifier.get_size().read().1, SizeSpec::Fixed(_))
            {
                modifier.with(&KEY_FLEX_BASIS, FlexUnit::Absolute(0).into_signal())
            } else {
                modifier
            };
            self.0.update_view(component_id, view, modifier);
        }

        fn clear_view(&self, component_id: ComponentId, view: V) {
            self.0.clear_view(component_id, view);
        }
    }

    let props = FlexProps {
        direction: FlexDirection::Column,
        align_items: AlignItems::Stretch,
        ..Default::default()
    };
    Box::new(P::Flex::new(props.into_signal()).with_child(move |_| {
        move |ctx: &mut SetupContext| {
            let key = P::native_view_registry_key();
            if let Some(inner) = ctx.use_context(key).read() {
                ctx.set_static_context(
                    key,
                    Rc::new(FillRegistry(inner)) as Rc<dyn NativeViewRegistry<_>>,
                );
            }
            content.setup(ctx);
        }
    }))
}
