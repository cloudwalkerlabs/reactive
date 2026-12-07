use crate::Prop;
use crate::widgets::{self, NativeView};
use naui_winui3::Microsoft::UI::Xaml::Controls::{Button as XamlButton, TextBlock};
use naui_winui3::Microsoft::UI::Xaml::{RoutedEventArgs, RoutedEventHandler};
use reactive_core::Signal;
use std::cell::RefCell;

pub type Button = NativeView<super::NativeViewHandle, XamlButton>;

pub static PROP_CONTENT: Prop<Button, XamlButton, String> = Prop::new(|button, title| {
    let content = TextBlock::new().expect("failed to create WinUI Button content");
    super::ignore_error(content.SetText(&super::hstring(title)));
    super::ignore_error(button.SetContent(&content));
    super::ignore_error(button.InvalidateMeasure());
});

pub static PROP_ENABLED: Prop<Button, XamlButton, bool> =
    Prop::new(|button, enabled| super::ignore_error(button.SetIsEnabled(enabled)));

thread_local! {
    static CLICK_HANDLERS: RefCell<Vec<Option<Box<dyn Fn()>>>> = const { RefCell::new(Vec::new()) };
}

fn insert_click_handler(handler: impl Fn() + 'static) -> usize {
    CLICK_HANDLERS.with(|handlers| {
        let mut handlers = handlers.borrow_mut();
        if let Some((index, slot)) = handlers
            .iter_mut()
            .enumerate()
            .find(|(_, slot)| slot.is_none())
        {
            *slot = Some(Box::new(handler));
            index
        } else {
            handlers.push(Some(Box::new(handler)));
            handlers.len() - 1
        }
    })
}

fn call_click_handler(id: usize) {
    CLICK_HANDLERS.with(|handlers| {
        if let Some(Some(handler)) = handlers.borrow().get(id) {
            handler();
        }
    });
}

fn remove_click_handler(id: usize) {
    CLICK_HANDLERS.with(|handlers| {
        if let Some(slot) = handlers.borrow_mut().get_mut(id) {
            slot.take();
        }
    });
}

impl widgets::Button for Button {
    fn new(title: impl Signal<Value = String> + 'static, on_click: impl Fn() + 'static) -> Self {
        NativeView::from_parts(
            move |ctx| {
                let button = XamlButton::new().expect("failed to create WinUI Button");
                let handler_id = insert_click_handler(on_click);
                let handler = RoutedEventHandler::new(
                    move |_: windows_core::Ref<windows_core::IInspectable>,
                          _: windows_core::Ref<RoutedEventArgs>| {
                        call_click_handler(handler_id);
                        Ok(())
                    },
                );
                match button.Click(&handler) {
                    Ok(token) => {
                        let button_cleanup = button.clone();
                        ctx.on_cleanup(move || {
                            super::ignore_error(button_cleanup.RemoveClick(token));
                            remove_click_handler(handler_id);
                        });
                    }
                    Err(error) => {
                        tracing::warn!(?error, "failed to subscribe to WinUI Button Click");
                        ctx.on_cleanup(move || remove_click_handler(handler_id));
                    }
                }
                button
            },
            |button| super::to_element(&button),
            |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        )
        .bind(PROP_CONTENT, title)
    }

    fn enabled(self, value: impl Signal<Value = bool> + 'static) -> Self {
        self.bind(PROP_ENABLED, value)
    }
}
