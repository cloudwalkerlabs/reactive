use super::button::Button;
use super::divider::Divider;
use super::flex::Flex;
use super::image::{Image, UIImageCodec};
use super::label::Label;
use super::list::ListView;
use super::picker::Picker;
use super::pressable::Pressable;
use super::progress_indicator::ProgressIndicator;
use super::scroll_view::ScrollView;
use super::secure_input::SecureInput;
use super::slider::Slider;
use super::stack::Stack;
use super::text_view::TextInput;
use super::toggle::Toggle;
use super::window::Window;
use crate::widgets::{NativeViewRegistry, Platform};
use objc2::rc::Retained;
use objc2_ui_kit::UIView;
use reactive_core::{ContextKey, SetupContext};
use std::rc::Rc;

pub struct UIKit;

impl Platform for UIKit {
    type NativeViewHandle = Retained<UIView>;

    type ImageCodec = UIImageCodec;
    type Button = Button;
    type Pressable = Pressable;
    type Divider = Divider;
    type Label = Label;
    type Image = Image;
    type ProgressIndicator = ProgressIndicator;
    type SecureInput = SecureInput;
    type TextInput = TextInput;
    type Slider = Slider;
    type ScrollView = ScrollView;
    type Toggle = Toggle;
    type Stack = Stack;
    type Window = Window;
    type Picker = Picker;
    type List = ListView;
    type Flex = Flex;

    fn native_view_registry_key()
    -> &'static ContextKey<Rc<dyn NativeViewRegistry<Self::NativeViewHandle>>> {
        &super::VIEW_REGISTRY_KEY
    }

    /// Calls `UIApplicationMain` and never returns; see
    /// [`crate::uikit::run_app`] for the lifecycle and its requirements.
    fn run_app(setup: impl FnOnce(&mut SetupContext) + 'static) {
        crate::uikit::run_app(setup)
    }

    /// iOS has no system back button; swipe-back belongs to navigation
    /// controllers, which this backend does not use yet.
    fn register_back_handler(_on_back: impl FnMut() -> bool + 'static) {}
}
