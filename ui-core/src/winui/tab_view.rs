use crate::widgets::{NativeView, TabPlatform, TabView, bind_tabs};
use naui_winui3::Microsoft::UI::Xaml::Controls::{
    NavigationView, NavigationViewBackButtonVisible, NavigationViewItem,
    NavigationViewPaneDisplayMode, NavigationViewSelectionChangedEventArgs,
};
use reactive_core::{SetupContext, StoredSignal};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use windows::Foundation::{PropertyValue, TypedEventHandler};
use windows_core::IInspectable;

type Items = Vec<(IInspectable, super::NativeViewHandle)>;
type Selection = (StoredSignal<usize>, Rc<RefCell<Items>>);
thread_local! {
    static SELECTIONS: RefCell<HashMap<usize, Selection>> = RefCell::new(HashMap::new());
}
static NEXT_ID: AtomicUsize = AtomicUsize::new(0);

impl TabPlatform for super::WinUI {
    fn mount_tabs(ctx: &mut SetupContext, tabs: TabView<Self>) {
        let modifier = tabs.view_modifier();
        NativeView::from_parts(
            move |ctx| {
                let native = NavigationView::new().expect("failed to create WinUI tab host");
                super::ignore_error(native.SetPaneDisplayMode(NavigationViewPaneDisplayMode::Top));
                super::ignore_error(
                    native.SetIsBackButtonVisible(NavigationViewBackButtonVisible::Collapsed),
                );
                super::ignore_error(native.SetIsSettingsVisible(false));
                let selected = tabs.selected.clone();
                let items = Rc::new(RefCell::new(Items::new()));
                bind_tabs(
                    ctx,
                    tabs,
                    |ctx, content| {
                        ctx.boxed_child(content);
                    },
                    |title, view| {
                        let item = NavigationViewItem::new().expect("failed to create WinUI tab");
                        if let Ok(title) = PropertyValue::CreateString(&super::hstring(title)) {
                            super::ignore_error(item.SetContent(&title));
                        }
                        let item: IInspectable = item.into();
                        if let Ok(menu) = native.MenuItems() {
                            super::ignore_error(menu.Append(&item));
                        }
                        items.borrow_mut().push((item, view));
                    },
                    {
                        let items = items.clone();
                        let native = native.clone();
                        move |index| {
                            let (item, view) = items.borrow()[index].clone();
                            super::ignore_error(native.SetContent(&view));
                            if native.SelectedItem().ok().as_ref() != Some(&item) {
                                super::ignore_error(native.SetSelectedItem(&item));
                            }
                        }
                    },
                );
                let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
                SELECTIONS.with(|selections| selections.borrow_mut().insert(id, (selected, items)));
                let token = native.SelectionChanged(&TypedEventHandler::<
                    NavigationView,
                    NavigationViewSelectionChangedEventArgs,
                >::new(move |_, args| {
                    if let Some(args) = args.as_ref()
                        && let Ok(item) = args.SelectedItem()
                        && let Some((selected, items)) =
                            SELECTIONS.with(|selections| selections.borrow().get(&id).cloned())
                        && let Some(index) = items
                            .borrow()
                            .iter()
                            .position(|(candidate, _)| candidate == &item)
                    {
                        selected.update_if_changes(index);
                    }
                    Ok(())
                }));
                ctx.on_cleanup({
                    let native = native.clone();
                    move || {
                        if let Ok(token) = token {
                            super::ignore_error(native.RemoveSelectionChanged(token));
                        }
                        SELECTIONS.with(|selections| selections.borrow_mut().remove(&id));
                    }
                });
                native
            },
            |view| super::to_element(&view),
            |_, _| {},
            modifier,
            &super::VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);
    }
}
