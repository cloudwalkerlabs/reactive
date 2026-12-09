use super::{Modifier, Platform, WithModifier};
use reactive_core::{BoxedComponent, Component, SetupContext, StoredSignal};
use std::marker::PhantomData;

/// Native tabs with app-owned selection. Each tab's component stays mounted
/// for the lifetime of the tab view, including while another tab is selected.
pub struct TabView<P> {
    pub(crate) selected: StoredSignal<usize>,
    tabs: Vec<(String, BoxedComponent)>,
    modifier: Modifier,
    pub(crate) edge_to_edge: bool,
    platform: PhantomData<P>,
}

impl<P> TabView<P> {
    pub fn new(selected: StoredSignal<usize>) -> Self {
        Self {
            selected,
            tabs: Vec::new(),
            modifier: Modifier::default(),
            edge_to_edge: false,
            platform: PhantomData,
        }
    }

    pub fn tab<C: Component + 'static>(
        mut self,
        title: impl Into<String>,
        content: impl FnOnce(&mut SetupContext) -> C + 'static,
    ) -> Self {
        self.tabs.push((
            title.into(),
            Box::new(move |ctx: &mut SetupContext| {
                let content = content(ctx);
                ctx.child(content);
            }),
        ));
        self
    }

    /// Allows the hosted pages to extend beneath system bars where the parent
    /// offers that space. Read [`super::CONTENT_INSETS`] inside a page for
    /// its remaining overlap with system UI.
    pub fn edge_to_edge(mut self, enabled: bool) -> Self {
        self.edge_to_edge = enabled;
        self
    }

    pub fn view_modifier(&self) -> Modifier {
        self.modifier.clone()
    }
}

impl<P> WithModifier for TabView<P> {
    fn modifier(mut self, modifier: Modifier) -> Self {
        self.modifier = modifier;
        self
    }
}

pub trait TabPlatform: Platform {
    fn mount_tabs(ctx: &mut SetupContext, tabs: TabView<Self>)
    where
        Self: Sized;
}

impl<P: TabPlatform> Component for TabView<P> {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        P::mount_tabs(ctx, *self);
    }
}

#[cfg(any(
    test,
    feature = "android",
    feature = "appkit",
    feature = "gtk",
    feature = "uikit",
    feature = "winui",
    feature = "test-utils"
))]
pub(crate) fn bind_tabs<P: Platform>(
    ctx: &SetupContext,
    tabs: TabView<P>,
    host_page: impl Fn(&mut SetupContext, BoxedComponent),
    mut add: impl FnMut(String, P::NativeViewHandle),
    mut select: impl FnMut(usize) + 'static,
) {
    use super::HostedView;
    use super::hosted_view::page_content;
    use reactive_core::Signal;
    let count = tabs.tabs.len();
    for (title, content) in tabs.tabs {
        let host = HostedView::new(
            &ctx.scope(),
            ctx.component_id(),
            P::native_view_registry_key(),
            |ctx| {
                host_page(ctx, page_content::<P>(content));
            },
        );
        add(
            title,
            host.view().expect("tab Flex must register a root view"),
        );
        ctx.on_cleanup(move || drop(host));
    }
    if count > 0 {
        let selected = tabs.selected;
        ctx.create_effect(move |_, _| {
            let value = selected.read();
            let index = value.min(count - 1);
            if index != value {
                selected.update(index);
            }
            select(index);
        });
    }
}
