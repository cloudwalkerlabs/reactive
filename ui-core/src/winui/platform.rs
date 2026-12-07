use super::NativeViewHandle;
use super::button::Button;
use super::divider::Divider;
use super::flex::Flex;
use super::image::{Image, WinImageCodec};
use super::label::Label;
use super::list::List;
use super::picker::Picker;
use super::pressable::Pressable;
use super::progress_indicator::ProgressIndicator;
use super::scroll_view::ScrollView;
use super::secure_input::SecureInput;
use super::slider::Slider;
use super::stack::Stack;
use super::text_input::TextInput;
use super::toggle::Toggle;
use super::window::Window;
use crate::widgets::{NativeViewRegistry, Platform};
use reactive_core::{ContextKey, SetupContext};
use std::rc::Rc;

pub struct WinUI;

impl Platform for WinUI {
    type NativeViewHandle = NativeViewHandle;

    type ImageCodec = WinImageCodec;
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
    type List = List;
    type Flex = Flex;

    fn native_view_registry_key()
    -> &'static ContextKey<Rc<dyn NativeViewRegistry<Self::NativeViewHandle>>> {
        &super::VIEW_REGISTRY_KEY
    }

    fn run_app(setup: impl FnOnce(&mut SetupContext) + 'static) {
        super::run_app(setup);
    }

    fn register_back_handler(_on_back: impl FnMut() -> bool + 'static) {}
}
