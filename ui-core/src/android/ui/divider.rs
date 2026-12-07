use crate::android::JavaObject;
use crate::android::java::{check, env};
use crate::widgets::{self, DividerOrientation, NativeDivider, NativeView};
use jni::objects::JValue;

#[derive(Clone)]
pub struct Separator(JavaObject);

pub type Divider = NativeDivider<JavaObject, Separator>;

impl widgets::Divider for Divider {
    fn new(orientation: DividerOrientation) -> Self {
        NativeDivider::from_view(
            NativeView::from_parts(
                |ctx| {
                    let view = super::new_view(ctx, "android/view/View");
                    let drawables = super::activity(ctx);
                    let mut env = env();
                    let attr = env
                        .get_static_field("android/R$attr", "listDivider", "I")
                        .and_then(|attr| attr.i());
                    let attr = check(&env, attr, "android.R.attr.listDivider");
                    let attrs = check(&env, env.new_int_array(1), "divider attribute array");
                    check(
                        &env,
                        env.set_int_array_region(&attrs, 0, &[attr]),
                        "set divider attribute",
                    );
                    let typed = drawables
                        .call(
                            "obtainStyledAttributes",
                            "([I)Landroid/content/res/TypedArray;",
                            &[JValue::Object(&attrs)],
                        )
                        .l()
                        .expect("typed array");
                    let drawable = env
                        .call_method(
                            &typed,
                            "getDrawable",
                            "(I)Landroid/graphics/drawable/Drawable;",
                            &[JValue::Int(0)],
                        )
                        .and_then(|drawable| drawable.l());
                    let drawable = check(&env, drawable, "read themed divider");
                    view.call_void(
                        "setBackground",
                        "(Landroid/graphics/drawable/Drawable;)V",
                        &[JValue::Object(&drawable)],
                    );
                    let recycled = env.call_method(&typed, "recycle", "()V", &[]);
                    check(&env, recycled, "recycle divider attributes");
                    for object in [drawable, typed, attrs.into()] {
                        let _ = env.delete_local_ref(object);
                    }
                    Separator(view)
                },
                |divider| divider.0,
                |_, _| {},
                Default::default(),
                &super::VIEW_REGISTRY_KEY,
            ),
            orientation,
        )
    }
}
