use crate::Prop;
use crate::widgets::{self, NativeView};
use naui_winui3::Microsoft::UI::Xaml::{Controls::ToggleSwitch, RoutedEventHandler};
use reactive_core::Signal;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use windows_core::Interface;

pub type Toggle = NativeView<super::NativeViewHandle, ToggleSwitch>;

static ENABLED: Prop<Toggle, ToggleSwitch, bool> =
    Prop::new(|view, enabled| super::ignore_error(view.SetIsEnabled(enabled)));

thread_local! {
    static CHANGE_HANDLERS: RefCell<HashMap<usize, Rc<dyn Fn(bool)>>> = RefCell::new(HashMap::new());
}
static NEXT_HANDLER: AtomicUsize = AtomicUsize::new(0);

impl widgets::Toggle for Toggle {
    fn new(
        checked: impl Signal<Value = bool> + 'static,
        on_change: impl Fn(bool) + 'static,
    ) -> Self {
        NativeView::from_parts(
            move |ctx| {
                let view = ToggleSwitch::new().expect("failed to create WinUI ToggleSwitch");
                let updating = Rc::new(Cell::new(false));
                let id = NEXT_HANDLER.fetch_add(1, Ordering::Relaxed);
                CHANGE_HANDLERS.with(|handlers| {
                    let updating = updating.clone();
                    handlers.borrow_mut().insert(
                        id,
                        Rc::new(move |checked| {
                            if !updating.get() {
                                on_change(checked);
                            }
                        }),
                    );
                });
                let token = view.Toggled(&RoutedEventHandler::new(move |sender, _| {
                    if let Some(sender) = sender.as_ref()
                        && let Ok(view) = sender.cast::<ToggleSwitch>()
                        && let Ok(checked) = view.IsOn()
                    {
                        let handler =
                            CHANGE_HANDLERS.with(|handlers| handlers.borrow().get(&id).cloned());
                        if let Some(handler) = handler {
                            handler(checked);
                        }
                    }
                    Ok(())
                }));
                let cleanup_view = view.clone();
                ctx.on_cleanup(move || {
                    if let Ok(token) = token {
                        super::ignore_error(cleanup_view.RemoveToggled(token));
                    }
                    CHANGE_HANDLERS.with(|handlers| handlers.borrow_mut().remove(&id));
                });
                let current = view.clone();
                ctx.create_effect(move |_, _| {
                    let checked = checked.read();
                    let was_updating = updating.replace(true);
                    super::ignore_error(current.SetIsOn(checked));
                    updating.set(was_updating);
                });
                view
            },
            |view| super::to_element(&view),
            |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        )
    }

    fn enabled(self, enabled: impl Signal<Value = bool> + 'static) -> Self {
        self.bind(ENABLED, enabled)
    }
}
