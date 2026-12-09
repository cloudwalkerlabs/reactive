use super::{Modifier, NavStack, Platform, WithModifier};
use reactive_core::{BoxedComponent, Component, SetupContext};
use std::marker::PhantomData;
use std::rc::Rc;

pub type RouteContent<R> = dyn Fn(Rc<R>) -> BoxedComponent;

/// A native screen container driven by an app-owned route stack.
pub struct NavigationStack<P, R: 'static> {
    pub state: NavStack<R>,
    pub content: Box<RouteContent<R>>,
    title: Rc<dyn Fn(&R) -> String>,
    modifier: Modifier,
    pub(crate) edge_to_edge: bool,
    platform: PhantomData<P>,
}

impl<P, R: 'static> NavigationStack<P, R> {
    pub fn new(state: NavStack<R>, screen: impl Fn(Rc<R>) -> BoxedComponent + 'static) -> Self {
        Self {
            state,
            content: Box::new(screen),
            title: Rc::new(|_| String::new()),
            modifier: Modifier::default(),
            edge_to_edge: false,
            platform: PhantomData,
        }
    }

    /// Supplies route titles to platforms that display a native navigation bar.
    pub fn title(mut self, title: impl Fn(&R) -> String + 'static) -> Self {
        self.title = Rc::new(title);
        self
    }

    pub fn title_signal(&self) -> Rc<dyn Fn(&R) -> String> {
        self.title.clone()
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

impl<P, R: 'static> WithModifier for NavigationStack<P, R> {
    fn modifier(mut self, modifier: Modifier) -> Self {
        self.modifier = modifier;
        self
    }
}

/// Native host implementation for [`NavigationStack`].
pub trait NavigationPlatform: Platform {
    fn mount_navigation<R: 'static>(ctx: &mut SetupContext, view: NavigationStack<Self, R>)
    where
        Self: Sized;
}

impl<P: NavigationPlatform, R: 'static> Component for NavigationStack<P, R> {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        P::mount_navigation(ctx, *self);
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
pub(crate) fn bind_routes<P, R, Page>(
    ctx: &SetupContext,
    navigation: NavigationStack<P, R>,
    mut host_page: impl FnMut(&mut SetupContext, BoxedComponent) + 'static,
    mut insert: impl FnMut(&R, P::NativeViewHandle) -> Page + 'static,
    mut display: impl FnMut(&[(Rc<R>, Page)], &[(Rc<R>, Page)]) + 'static,
) where
    P: Platform,
    R: 'static,
    Page: 'static,
{
    use super::HostedView;
    use super::hosted_view::page_content;
    use reactive_core::Signal;

    let parent = ctx.component_id();
    let mut mounted = Vec::<HostedView<P::NativeViewHandle>>::new();
    let mut pages = Vec::<(Rc<R>, Page)>::new();
    let routes = navigation.state.routes();
    ctx.create_effect(move |scope, _| {
        let routes = routes.read();
        let retained = pages
            .iter()
            .zip(routes.iter())
            .take_while(|((current, _), new)| Rc::ptr_eq(current, new))
            .count();
        if retained == routes.len() && retained == pages.len() {
            return;
        }
        let removed = pages.split_off(retained);
        let disposed = mounted.split_off(retained);
        for route in &routes[retained..] {
            let host = HostedView::new(scope, parent, P::native_view_registry_key(), |ctx| {
                host_page(ctx, page_content::<P>((navigation.content)(route.clone())));
            });
            let view = host
                .view()
                .expect("navigation screen Flex must register a root view");
            pages.push((route.clone(), insert(route, view)));
            mounted.push(host);
        }
        display(&pages, &removed);
        drop(disposed);
    });
}
