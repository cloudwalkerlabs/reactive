use super::java::JavaObject;
use crate::widgets::NativeViewRegistry;
use reactive_core::{ContextKey, SetupContext, Signal};
use std::rc::Rc;

mod accessibility;
pub mod button;
pub mod divider;
pub mod flex;
pub mod image;
pub mod label;
pub mod layout;
pub mod list;
mod navigation_stack;
pub(crate) mod overlay;
pub mod picker;
pub mod platform;
pub mod pressable;
pub mod progress_indicator;
pub mod scroll_view;
pub mod secure_input;
pub mod slider;
pub mod stack;
mod surface;
pub(crate) mod tab_view;
pub mod text_input;
pub mod toggle;
pub mod window;

pub(crate) static VIEW_REGISTRY_KEY: ContextKey<Rc<dyn NativeViewRegistry<JavaObject>>> =
    ContextKey::new();

/// The hosting `android.app.Activity`, provided at the root of the tree.
pub static ACTIVITY: ContextKey<JavaObject> = ContextKey::new();

/// Wakes the activity's tick loop; provided at the root next to [`ACTIVITY`].
pub(crate) static TICK_WAKER: ContextKey<std::task::Waker> = ContextKey::new();

pub(crate) fn activity(ctx: &SetupContext) -> JavaObject {
    ctx.use_context(&ACTIVITY)
        .expect("component must be set up under a ReactiveActivity")
        .read()
}

/// Creates a view whose only constructor argument is a `Context`.
pub(crate) fn new_view(ctx: &SetupContext, class: &str) -> JavaObject {
    JavaObject::construct(
        class,
        "(Landroid/content/Context;)V",
        &[jni::objects::JValue::Object(activity(ctx).as_obj())],
    )
}

/// Declares typed wrappers over [`JavaObject`] so each widget is a distinct
/// `NativeView` type, mirroring how other backends use the native view class.
macro_rules! java_view_types {
    ($($(#[$meta:meta])* $name:ident),* $(,)?) => {$(
        $(#[$meta])*
        #[derive(Clone, Debug, PartialEq, Eq)]
        pub struct $name(pub JavaObject);

        impl std::ops::Deref for $name {
            type Target = JavaObject;

            fn deref(&self) -> &JavaObject {
                &self.0
            }
        }

        impl From<$name> for JavaObject {
            fn from(view: $name) -> JavaObject {
                view.0
            }
        }
    )*};
}

java_view_types! {
    /// `android.widget.TextView`
    TextView,
    /// `io.cloudwalkerlabs.reactive.ReactiveEditText` showing a [`text_input::TextInput`].
    EditTextView,
    /// `android.widget.ImageView`
    ImageView,
    /// `android.widget.Button`
    ButtonView,
    /// `io.cloudwalkerlabs.reactive.ReactiveLayout` driven by [`flex::Flex`]
    FlexLayout,
    /// `android.widget.FrameLayout` hosting the activity content.
    ContentFrame,
    /// `androidx.recyclerview.widget.RecyclerView` showing a [`list::ListView`].
    RecyclerView,
    /// `android.widget.SeekBar` showing a [`slider::Slider`].
    SeekBarView,
    /// `android.widget.ProgressBar` showing a [`progress_indicator::ProgressIndicator`].
    ProgressBarView,
    /// `io.cloudwalkerlabs.reactive.ReactiveLayout` driven by [`stack::Stack`]
    StackLayoutView,
}
