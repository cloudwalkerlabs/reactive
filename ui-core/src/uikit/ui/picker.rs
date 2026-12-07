use super::flex::invalidate_layout;
use crate::widgets::{self, NativeView};
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, define_class, msg_send};
use objc2_foundation::{NSArray, NSString};
use objc2_ui_kit::{
    UIAction, UIButton, UIControlState, UIMenu, UIMenuElement, UIMenuElementState, UIView,
};
use reactive_core::Signal;
use std::ptr::NonNull;
use std::rc::Rc;

define_class!(
    #[unsafe(super(UIButton))]
    #[thread_kind = objc2::MainThreadOnly]
    #[name = "ReactivePicker"]
    pub struct PickerButton;
);

pub type Picker = NativeView<Retained<UIView>, Retained<PickerButton>>;

impl widgets::Picker for Picker {
    fn new(
        options: impl Signal<Value = Vec<String>> + 'static,
        selected: impl Signal<Value = Option<usize>> + 'static,
        on_select: impl Fn(usize) + 'static,
    ) -> Self {
        NativeView::from_parts(
            move |ctx| {
                let mtm = MainThreadMarker::new().expect("must be on main thread");
                let view: Retained<PickerButton> =
                    unsafe { msg_send![mtm.alloc::<PickerButton>(), init] };
                view.setShowsMenuAsPrimaryAction(true);
                let callback = Rc::new(on_select);
                let current = view.clone();
                ctx.create_effect(move |_, _| {
                    let options = options.read();
                    let selected = selected.read();
                    let actions = options
                        .iter()
                        .enumerate()
                        .map(|(index, title)| {
                            let callback = callback.clone();
                            let handler = RcBlock::new(move |_: NonNull<UIAction>| callback(index));
                            let action = unsafe {
                                UIAction::actionWithTitle_image_identifier_handler(
                                    &NSString::from_str(title),
                                    None,
                                    None,
                                    RcBlock::as_ptr(&handler),
                                    mtm,
                                )
                            };
                            if selected == Some(index) {
                                action.setState(UIMenuElementState::On);
                            }
                            action.into_super()
                        })
                        .collect::<Vec<Retained<UIMenuElement>>>();
                    let menu =
                        UIMenu::menuWithChildren(&NSArray::from_retained_slice(&actions), mtm);
                    current.setMenu(Some(&menu));
                    let displayed = selected
                        .and_then(|index| options.get(index))
                        .map(String::as_str)
                        .unwrap_or("Select");
                    current.setTitle_forState(
                        Some(&NSString::from_str(displayed)),
                        UIControlState::Normal,
                    );
                    current.setEnabled(!options.is_empty());
                    invalidate_layout(&current);
                });
                view
            },
            |view| view.into_super().into_super().into_super(),
            |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        )
    }
}
