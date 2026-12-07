use crate::android::JavaObject;
use crate::widgets::scroll_view::host_content;
use crate::widgets::{self, NativeView, ScrollDirection};
use jni::objects::JValue;
use reactive_core::{Component, SetupContext};

#[derive(Clone)]
pub struct Viewport(JavaObject);

pub type ScrollView = NativeView<JavaObject, Viewport>;

impl widgets::ScrollView for ScrollView {
    fn new<C: Component + 'static>(
        direction: ScrollDirection,
        content: impl FnOnce(&mut SetupContext) -> C + 'static,
    ) -> Self {
        NativeView::from_parts(
            move |ctx| {
                const MATCH_PARENT: i32 = -1;
                const WRAP_CONTENT: i32 = -2;
                let (class, width, height) = match direction {
                    ScrollDirection::Vertical => {
                        ("android/widget/ScrollView", MATCH_PARENT, WRAP_CONTENT)
                    }
                    ScrollDirection::Horizontal => (
                        "android/widget/HorizontalScrollView",
                        WRAP_CONTENT,
                        MATCH_PARENT,
                    ),
                };
                let view = super::new_view(ctx, class);
                view.call_void("setFillViewport", "(Z)V", &[JValue::Bool(1)]);
                host_content::<super::platform::Android, C>(ctx, content, |child| {
                    let params = JavaObject::construct(
                        "android/widget/FrameLayout$LayoutParams",
                        "(II)V",
                        &[JValue::Int(width), JValue::Int(height)],
                    );
                    view.call_void(
                        "addView",
                        "(Landroid/view/View;Landroid/view/ViewGroup$LayoutParams;)V",
                        &[
                            JValue::Object(child.as_obj()),
                            JValue::Object(params.as_obj()),
                        ],
                    );
                });
                Viewport(view)
            },
            |view| view.0,
            |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        )
    }
}
