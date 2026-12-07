use super::button::Button;
use super::divider::Divider;
use super::flex::Flex;
use super::image::{BitmapCodec, Image};
use super::label::Label;
use super::list::ListView;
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
use crate::android::JavaObject;
use crate::widgets::{NativeViewRegistry, Platform};
use reactive_core::{ContextKey, SetupContext};
use std::rc::Rc;

pub struct Android;

impl Platform for Android {
    type NativeViewHandle = JavaObject;

    type ImageCodec = BitmapCodec;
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

    /// The Android main loop belongs to the activity: declare the entry point
    /// with [`android_main!`](crate::android_main) instead.
    fn run_app(_setup: impl FnOnce(&mut SetupContext) + 'static) {
        panic!("use ui_core::android_main! to start an Android app");
    }

    fn register_back_handler(on_back: impl FnMut() -> bool + 'static) {
        super::super::app::register_back_handler(on_back);
    }
}
