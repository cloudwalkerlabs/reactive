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
