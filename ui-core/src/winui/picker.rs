use crate::widgets::{self, NativeView};
use naui_winui3::Microsoft::UI::Xaml::Controls::{ComboBox, SelectionChangedEventHandler};
use reactive_core::Signal;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use windows::Foundation::PropertyValue;
use windows_core::Interface;

pub type Picker = NativeView<super::NativeViewHandle, ComboBox>;

thread_local! {
    static SELECT_HANDLERS: RefCell<HashMap<usize, Rc<dyn Fn(usize)>>> = RefCell::new(HashMap::new());
}
static NEXT_HANDLER: AtomicUsize = AtomicUsize::new(0);

impl widgets::Picker for Picker {
    fn new(
        options: impl Signal<Value = Vec<String>> + 'static,
        selected: impl Signal<Value = Option<usize>> + 'static,
        on_select: impl Fn(usize) + 'static,
    ) -> Self {
        NativeView::from_parts(
            move |ctx| {
                let view = ComboBox::new().expect("failed to create WinUI ComboBox");
                let updating = Rc::new(Cell::new(false));
                let id = NEXT_HANDLER.fetch_add(1, Ordering::Relaxed);
                SELECT_HANDLERS.with(|handlers| {
                    let updating = updating.clone();
                    handlers.borrow_mut().insert(
                        id,
                        Rc::new(move |index| {
                            if !updating.get() {
                                on_select(index);
                            }
                        }),
                    );
                });
                let token =
                    view.SelectionChanged(&SelectionChangedEventHandler::new(move |sender, _| {
                        if let Some(sender) = sender.as_ref()
                            && let Ok(view) = sender.cast::<ComboBox>()
                            && let Ok(index) = view.SelectedIndex()
                            && let Ok(index) = usize::try_from(index)
                        {
                            let handler = SELECT_HANDLERS
                                .with(|handlers| handlers.borrow().get(&id).cloned());
                            if let Some(handler) = handler {
                                handler(index);
                            }
                        }
                        Ok(())
                    }));
                let cleanup = view.clone();
                ctx.on_cleanup(move || {
                    if let Ok(token) = token {
                        super::ignore_error(cleanup.RemoveSelectionChanged(token));
                    }
                    SELECT_HANDLERS.with(|handlers| handlers.borrow_mut().remove(&id));
                });
                let current = view.clone();
                ctx.create_effect(move |_, previous: Option<Vec<String>>| {
                    let options = options.read();
                    let index = selected.read().filter(|&index| index < options.len());
                    let was_updating = updating.replace(true);
                    if previous.as_ref() != Some(&options)
                        && let Ok(items) = current.Items()
                    {
                        super::ignore_error(items.Clear());
                        for title in &options {
                            if let Ok(title) = PropertyValue::CreateString(&super::hstring(title)) {
                                super::ignore_error(items.Append(&title));
                            }
                        }
                    }
                    super::ignore_error(
                        current.SetSelectedIndex(
                            index
                                .and_then(|index| i32::try_from(index).ok())
                                .unwrap_or(-1),
                        ),
                    );
                    updating.set(was_updating);
                    options
                });
                view
            },
            |view| super::to_element(&view),
            |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        )
    }
}
