use reactive_core::{ReadStoredSignal, SetupContext, Signal, SignalExt, StoredSignal};
use std::rc::Rc;

/// App-owned routes for a stack of screens. A stack always has a root route.
/// Keep the state above the view that hosts the screens to retain routes when
/// that native view is recreated.
pub struct NavStack<R: 'static> {
    routes: StoredSignal<Rc<[Rc<R>]>>,
}

impl<R: 'static> Clone for NavStack<R> {
    fn clone(&self) -> Self {
        Self {
            routes: self.routes.clone(),
        }
    }
}

impl<R: 'static> NavStack<R> {
    pub fn new(ctx: &SetupContext, root: R) -> Self {
        Self {
            routes: ctx.create_signal(Rc::from([Rc::new(root)])),
        }
    }

    /// Routes from root to top. Retained entries preserve their identity across
    /// updates. Pushing equal routes creates distinct entries.
    pub fn routes(&self) -> ReadStoredSignal<Rc<[Rc<R>]>> {
        self.routes.clone().read_only()
    }

    pub fn can_pop(&self) -> impl Signal<Value = bool> + Clone + 'static {
        let routes = self.routes();
        move || routes.read().len() > 1
    }

    pub fn top(&self) -> impl Signal<Value = Rc<R>> + 'static {
        self.routes()
            .map_value(|routes| routes[routes.len() - 1].clone())
    }

    pub fn push(&self, route: R) {
        self.routes.update_with(move |routes| {
            *routes = routes.iter().cloned().chain([Rc::new(route)]).collect();
            true
        });
    }

    /// Pops the current route if another route is underneath it.
    pub fn pop(&self) -> Option<Rc<R>> {
        let mut removed = None;
        self.routes.update_with(|routes| {
            let Some((top, previous)) = routes
                .split_last()
                .filter(|(_, previous)| !previous.is_empty())
            else {
                return false;
            };
            removed = Some(top.clone());
            *routes = Rc::from(previous);
            true
        });
        removed
    }

    /// Replaces the current route, including the root when it is the only entry.
    pub fn replace_top(&self, route: R) {
        self.routes.update_with(move |routes| {
            let previous = &routes[..routes.len() - 1];
            *routes = previous.iter().cloned().chain([Rc::new(route)]).collect();
            true
        });
    }

    #[cfg(feature = "uikit")]
    pub(crate) fn finish_native_pop(&self, displayed: &[Rc<R>], visible: usize) {
        if visible == 0 || visible >= displayed.len() {
            return;
        }
        self.routes.update_with(|routes| {
            if routes.len() != displayed.len()
                || !routes
                    .iter()
                    .zip(displayed)
                    .all(|(current, shown)| Rc::ptr_eq(current, shown))
            {
                return false;
            }
            *routes = Rc::from(&routes[..visible]);
            true
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use reactive_core::ReactiveScope;

    #[test]
    fn route_entries_preserve_identity_and_the_root_cannot_be_popped() {
        let scope = ReactiveScope::new();
        let ctx = SetupContext::new_root(&scope);
        let stack = NavStack::new(&ctx, "home");
        let root = stack.top().read();
        assert!(stack.pop().is_none());
        stack.push("home");
        assert!(stack.can_pop().read());
        let next = stack.top().read();
        assert!(!Rc::ptr_eq(&root, &next));
        stack.replace_top("detail");
        assert!(Rc::ptr_eq(&root, &stack.routes().read()[0]));
        assert_eq!(stack.pop().as_deref(), Some(&"detail"));
        assert!(Rc::ptr_eq(&root, &stack.top().read()));
        assert!(!stack.can_pop().read());
    }
}
