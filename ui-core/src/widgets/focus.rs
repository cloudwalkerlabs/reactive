use reactive_core::{ReadStoredSignal, SetupContext, Signal, StoredSignal};
use std::cell::Cell;
use std::rc::Rc;

/// App-owned keyboard focus for one mounted widget.
///
/// Requests are applied on the UI tick. The signal reports native focus, so a
/// request can leave it unchanged if the widget cannot take focus.
#[derive(Clone)]
pub struct FocusHandle(Rc<State>);

struct State {
    focused: StoredSignal<bool>,
    requested: StoredSignal<()>,
    request: Cell<Option<bool>>,
    bound: Cell<bool>,
}

impl FocusHandle {
    pub fn new(ctx: &SetupContext) -> Self {
        Self(Rc::new(State {
            focused: ctx.create_signal(false),
            requested: ctx.create_signal(()),
            request: Cell::new(None),
            bound: Cell::new(false),
        }))
    }

    pub fn is_focused(&self) -> ReadStoredSignal<bool> {
        self.0.focused.clone().read_only()
    }

    pub fn request_focus(&self) {
        self.request(true);
    }

    pub fn blur(&self) {
        self.request(false);
    }

    fn request(&self, focused: bool) {
        self.0.request.set(Some(focused));
        self.0.requested.update(());
    }

    /// Connects the handle to a native widget, including custom widgets. The
    /// returned callback should receive its initial and subsequent focus state.
    /// A second widget may bind after the first is disposed.
    #[must_use]
    pub fn bind<F: FnMut(bool) + 'static>(
        &self,
        ctx: &SetupContext,
        mut set_focus: F,
    ) -> Option<impl Fn(bool) + use<F>> {
        if self.0.bound.replace(true) {
            tracing::warn!("FocusHandle is already bound to a widget");
            return None;
        }

        let active = Rc::new(Cell::new(true));
        ctx.on_cleanup({
            let active = active.clone();
            let state = self.0.clone();
            move || {
                active.set(false);
                state.request.take();
                state.bound.set(false);
                state.focused.update_if_changes(false);
            }
        });
        ctx.create_effect({
            let active = active.clone();
            let state = self.0.clone();
            move |_, _| {
                state.requested.read();
                if active.get()
                    && let Some(request) = state.request.take()
                {
                    set_focus(request);
                }
            }
        });

        let state = self.0.clone();
        Some(move |focused| {
            if active.get() {
                state.focused.update_if_changes(focused);
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use reactive_core::ReactiveScope;
    use std::task::{Context, Waker};

    #[test]
    fn focus_reports_native_state_and_ignores_callbacks_after_unmount() {
        let scope = ReactiveScope::new();
        let root = SetupContext::new_root(&scope);
        let focus = FocusHandle::new(&root);
        let requested = Rc::new(Cell::new(None));
        let (id, report) = scope.setup_child(root.component_id(), |ctx| {
            let requested = requested.clone();
            focus
                .bind(ctx, move |value| requested.set(Some(value)))
                .unwrap()
        });

        focus.request_focus();
        scope.tick(&mut Context::from_waker(Waker::noop()));
        assert_eq!(requested.get(), Some(true));
        assert!(!focus.is_focused().read());
        report(true);
        assert!(focus.is_focused().read());

        scope.dispose_component(id);
        report(true);
        assert!(!focus.is_focused().read());

        focus.blur();
        let (_, report_again) = scope.setup_child(root.component_id(), |ctx| {
            let requested = requested.clone();
            focus
                .bind(ctx, move |value| requested.set(Some(value)))
                .unwrap()
        });
        assert_eq!(requested.get(), Some(false));
        report_again(true);
        report(false);
        assert!(focus.is_focused().read());
    }
}
