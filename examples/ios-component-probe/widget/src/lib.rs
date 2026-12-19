#![cfg(target_os = "ios")]

use kale::prelude::*;
use kale::widgets::NativeView;
use objc2::rc::Retained;
use objc2_ui_kit::UIView;

unsafe extern "C" {
    fn kale_probe_create_button(action: extern "C" fn(i32) -> i32) -> *mut UIView;
}

extern "C" fn next_value(clicks: i32) -> i32 {
    clicks.saturating_add(42)
}

pub fn probe_button() -> NativeView<Retained<UIView>, Retained<UIView>> {
    NativeView::from_parts(
        |_| {
            // NativeView creates UIKit views on the main thread. Swift transfers
            // one retained reference to Rust through the C factory.
            unsafe { Retained::from_raw(kale_probe_create_button(next_value)) }
                .expect("Swift component factory returned null")
        },
        |view| view,
        |_, _| {},
        Modifier::new().sized(300usize, 48usize),
        DefaultPlatform::native_view_registry_key(),
    )
}
