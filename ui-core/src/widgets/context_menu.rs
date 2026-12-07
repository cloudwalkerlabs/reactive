use super::{Modifier, Platform, WithModifier};
use reactive_core::{BoxedComponent, Component, SetupContext};
use std::marker::PhantomData;
use std::rc::Rc;

/// Semantic role for a [`ContextMenu`] item.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum MenuItemRole {
    #[default]
    Default,
    Destructive,
}

/// One selectable entry in a [`ContextMenu`].
#[derive(Clone)]
pub struct MenuItem {
    pub title: String,
    pub role: MenuItemRole,
    pub on_press: Rc<dyn Fn()>,
}

/// Attaches a native context menu to its child view (right-click on desktop,
/// long-press on mobile).
pub struct ContextMenu<P> {
    pub(crate) child: BoxedComponent,
    pub(crate) items: Vec<MenuItem>,
    pub(crate) modifier: Modifier,
    platform: PhantomData<P>,
}

impl<P> ContextMenu<P> {
    pub fn new<C: Component + 'static>(child: C) -> Self {
        Self {
            child: Box::new(child),
            items: Vec::new(),
            modifier: Modifier::default(),
            platform: PhantomData,
        }
    }

    pub fn item(self, title: impl Into<String>, on_press: impl Fn() + 'static) -> Self {
        self.item_with_role(title, MenuItemRole::Default, on_press)
    }

    pub fn item_with_role(
        mut self,
        title: impl Into<String>,
        role: MenuItemRole,
        on_press: impl Fn() + 'static,
    ) -> Self {
        self.items.push(MenuItem {
            title: title.into(),
            role,
            on_press: Rc::new(on_press),
        });
        self
    }

    pub fn view_modifier(&self) -> Modifier {
        self.modifier.clone()
    }
}

impl<P> WithModifier for ContextMenu<P> {
    fn modifier(mut self, modifier: Modifier) -> Self {
        self.modifier = modifier;
        self
    }
}

/// Native host implementation for [`ContextMenu`].
pub trait ContextMenuPlatform: Platform {
    fn mount_context_menu(ctx: &mut SetupContext, menu: ContextMenu<Self>)
    where
        Self: Sized;
}

impl<P: ContextMenuPlatform> Component for ContextMenu<P> {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        P::mount_context_menu(ctx, *self);
    }
}
