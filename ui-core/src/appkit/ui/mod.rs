use crate::widgets::NativeViewRegistry;
use objc2::rc::Retained;
use objc2_app_kit::NSView;
use reactive_core::ContextKey;
use std::rc::Rc;

mod accessibility;
pub mod button;
pub mod divider;
pub mod flex;
pub mod image_codec;
pub mod image_view;
pub mod label;
pub mod list_view;
mod navigation_stack;
mod overlay;
pub mod picker;
pub mod platform;
pub mod pressable;
pub mod progress_indicator;
pub mod scroll_view;
pub mod secure_input;
pub mod slider;
pub mod stack;
mod surface;
mod tab_view;
pub mod text_view;
pub mod toggle;
pub mod window;

static VIEW_REGISTRY_KEY: ContextKey<Rc<dyn NativeViewRegistry<Retained<NSView>>>> =
    ContextKey::new();
