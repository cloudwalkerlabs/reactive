use super::Platform;
use reactive_core::{Component, SetupContext, Signal, StoredSignal};
use std::marker::PhantomData;
use std::rc::Rc;

/// Semantic role for an [`Alert`] action button.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum AlertActionRole {
    #[default]
    Default,
    Cancel,
    Destructive,
}

/// One action button in an [`Alert`].
#[derive(Clone)]
pub struct AlertAction {
    pub title: String,
    pub role: AlertActionRole,
    pub on_press: Rc<dyn Fn()>,
}

/// A native alert dialog controlled by an app-owned boolean signal.
///
/// Setting `open` to `true` presents the dialog; picking an action or
/// dismissing the dialog sets `open` back to `false` and invokes the chosen
/// action's callback.
pub struct Alert<P> {
    pub(crate) open: StoredSignal<bool>,
    pub(crate) title: Box<dyn Signal<Value = String>>,
    pub(crate) message: Box<dyn Signal<Value = String>>,
    pub(crate) actions: Vec<AlertAction>,
    platform: PhantomData<P>,
}

impl<P> Alert<P> {
    pub fn new(
        open: StoredSignal<bool>,
        title: impl Signal<Value = String> + 'static,
        message: impl Signal<Value = String> + 'static,
    ) -> Self {
        Self {
            open,
            title: Box::new(title),
            message: Box::new(message),
            actions: Vec::new(),
            platform: PhantomData,
        }
    }

    pub fn action(
        mut self,
        title: impl Into<String>,
        role: AlertActionRole,
        on_press: impl Fn() + 'static,
    ) -> Self {
        self.actions.push(AlertAction {
            title: title.into(),
            role,
            on_press: Rc::new(on_press),
        });
        self
    }

    #[cfg_attr(
        not(any(
            test,
            feature = "android",
            feature = "appkit",
            feature = "gtk",
            feature = "uikit",
            feature = "winui",
            feature = "test-utils"
        )),
        allow(dead_code)
    )]
    pub(crate) fn resolved_actions(&self) -> Vec<AlertAction> {
        if self.actions.is_empty() {
            vec![AlertAction {
                title: "OK".to_string(),
                role: AlertActionRole::Default,
                on_press: Rc::new(|| {}),
            }]
        } else {
            self.actions.clone()
        }
    }
}

/// Native host implementation for [`Alert`].
pub trait AlertPlatform: Platform {
    fn mount_alert(ctx: &mut SetupContext, alert: Alert<Self>)
    where
        Self: Sized;
}

impl<P: AlertPlatform> Component for Alert<P> {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        P::mount_alert(ctx, *self);
    }
}
