use super::flex::invalidate_layout;
use crate::apple::action_target::ActionTarget;
use crate::widgets::{self, NativeView};
use objc2::rc::Retained;
use objc2::{ClassType, MainThreadMarker, sel};
use objc2_app_kit::{NSPopUpButton, NSView};
use objc2_foundation::NSString;
use reactive_core::Signal;

pub type Picker = NativeView<Retained<NSView>, Retained<NSPopUpButton>>;

impl widgets::Picker for Picker {
    fn new(
        options: impl Signal<Value = Vec<String>> + 'static,
        selected: impl Signal<Value = Option<usize>> + 'static,
        on_select: impl Fn(usize) + 'static,
    ) -> Self {
        NativeView::from_parts(
            move |ctx| {
                let mtm = MainThreadMarker::new().expect("must be on main thread");
                let view = NSPopUpButton::new(mtm);
                let target = ActionTarget::new(
                    move |sender| {
                        if let Some(view) = sender.downcast_ref::<NSPopUpButton>()
                            && let Ok(index) = usize::try_from(view.indexOfSelectedItem())
                        {
                            on_select(index);
                        }
                    },
                    mtm,
                );
                unsafe {
                    view.setTarget(Some(target.as_object()));
                    view.setAction(Some(sel!(performAction:)));
                }
                ActionTarget::attach_to(target, view.as_super().as_super().as_super());
                let current = view.clone();
                ctx.create_effect(move |_, previous: Option<Vec<String>>| {
                    let options = options.read();
                    let index = selected
                        .read()
                        .and_then(|index| (index < options.len()).then(|| index as isize));
                    if previous.as_ref() != Some(&options) {
                        current.removeAllItems();
                        // AppKit deduplicates at insertion by title. Create
                        // distinct items first so repeated labels stay valid.
                        for index in 0..options.len() {
                            current.addItemWithTitle(&NSString::from_str(&index.to_string()));
                        }
                        for (index, title) in options.iter().enumerate() {
                            if let Some(item) = current.itemAtIndex(index as isize) {
                                item.setTitle(&NSString::from_str(title));
                            }
                        }
                    }
                    current.selectItemAtIndex(index.unwrap_or(-1));
                    invalidate_layout(&current);
                    options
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
