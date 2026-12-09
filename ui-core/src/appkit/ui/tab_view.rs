use crate::widgets::{NativeView, TabPlatform, TabView, bind_tabs};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSTabView, NSTabViewDelegate, NSTabViewItem};
use objc2_foundation::{NSObject, NSObjectProtocol, NSString};
use reactive_core::{SetupContext, StoredSignal};

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ReactiveTabDelegate"]
    #[ivars = StoredSignal<usize>]
    struct TabDelegate;

    unsafe impl NSObjectProtocol for TabDelegate {}

    unsafe impl NSTabViewDelegate for TabDelegate {
        #[unsafe(method(tabView:didSelectTabViewItem:))]
        fn did_select(&self, view: &NSTabView, item: Option<&NSTabViewItem>) {
            if let Some(item) = item {
                let index = view.indexOfTabViewItem(item);
                if let Ok(index) = usize::try_from(index) {
                    self.ivars().update_if_changes(index);
                }
            }
        }
    }
);

impl TabPlatform for super::platform::AppKit {
    fn mount_tabs(ctx: &mut SetupContext, tabs: TabView<Self>) {
        let modifier = tabs.view_modifier();
        NativeView::from_parts(
            move |ctx| {
                let mtm = MainThreadMarker::new().expect("must run on the main thread");
                let native = NSTabView::new(mtm);
                let selected = tabs.selected.clone();
                bind_tabs(
                    ctx,
                    tabs,
                    |ctx, content| {
                        ctx.boxed_child(content);
                    },
                    |title, view| {
                        view.setTranslatesAutoresizingMaskIntoConstraints(true);
                        let item = unsafe { NSTabViewItem::initWithIdentifier(mtm.alloc(), None) };
                        item.setLabel(&NSString::from_str(&title));
                        item.setView(Some(&view));
                        native.addTabViewItem(&item);
                    },
                    {
                        let native = native.clone();
                        move |index| native.selectTabViewItemAtIndex(index as isize)
                    },
                );
                let delegate = TabDelegate::alloc(mtm).set_ivars(selected);
                let delegate: Retained<TabDelegate> = unsafe { msg_send![super(delegate), init] };
                native.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
                ctx.on_cleanup({
                    let native = native.clone();
                    move || {
                        native.setDelegate(None);
                        drop(delegate);
                    }
                });
                native
            },
            |view| view.into_super(),
            |_, _| {},
            modifier,
            &super::VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);
    }
}
