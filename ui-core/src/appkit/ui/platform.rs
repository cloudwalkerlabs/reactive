use super::button::Button;
use super::divider::Divider;
use super::image_codec::AppKitImageCodec;
use super::image_view::ImageView;
use super::label::Label;
use super::list_view::ListView;
use super::picker::Picker;
use super::pressable::Pressable;
use super::progress_indicator::ProgressIndicator;
use super::scroll_view::ScrollView;
use super::secure_input::SecureInput;
use super::slider::Slider;
use super::stack::Stack as AppKitStack;
use super::toggle::Toggle;
use super::window::Window;
use crate::appkit::flex::Flex;
use crate::appkit::text_view::TextView;
use crate::widgets::{NativeViewRegistry, Platform};
use objc2::rc::Retained;
use objc2_app_kit::NSView;
use reactive_core::{ContextKey, SetupContext};
use std::rc::Rc;

pub struct AppKit;

impl Platform for AppKit {
    type NativeViewHandle = Retained<NSView>;

    type ImageCodec = AppKitImageCodec;
    type Button = Button;
    type Pressable = Pressable;
    type Divider = Divider;
    type Label = Label;
    type Image = ImageView;
    type ProgressIndicator = ProgressIndicator;
    type SecureInput = SecureInput;
    type TextInput = TextView;
    type Slider = Slider;
    type ScrollView = ScrollView;
    type Toggle = Toggle;
    type Stack = AppKitStack;
    type Window = Window;
    type Picker = Picker;
    type List = ListView;
    type Flex = Flex;

    fn native_view_registry_key()
    -> &'static ContextKey<Rc<dyn NativeViewRegistry<Self::NativeViewHandle>>> {
        &super::VIEW_REGISTRY_KEY
    }

    fn run_app(setup: impl FnOnce(&mut SetupContext) + 'static) {
        crate::appkit::run_app(setup);
    }

    /// macOS has no system back gesture, so there is nothing to register.
    fn register_back_handler(_on_back: impl FnMut() -> bool + 'static) {}
}
