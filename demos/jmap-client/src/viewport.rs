// Backends without a viewport probe use the compact layout.
#[cfg(not(any(target_os = "android", all(target_os = "macos", not(feature = "gtk")))))]
pub fn probe(_report: impl Fn(f32) + 'static) -> impl reactive::prelude::Component {}

#[cfg(all(target_os = "macos", not(feature = "gtk")))]
mod appkit {
    use objc2::{
        DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, rc::Retained,
    };
    use objc2_app_kit::NSView;
    use objc2_foundation::NSSize;
    use reactive::prelude::*;
    use reactive::widgets::NativeView;

    define_class!(
        #[unsafe(super(NSView))]
        #[thread_kind = MainThreadOnly]
        #[ivars = Box<dyn Fn(f32)>]
        struct MailWidthProbe;

        impl MailWidthProbe {
            #[unsafe(method(setFrameSize:))]
            fn set_frame_size(&self, size: NSSize) {
                unsafe { let _: () = msg_send![super(self), setFrameSize: size]; }
                if size.width > 0.0 {
                    // Signal writes queue another main-loop tick. The branch is
                    // replaced after the current native layout pass returns.
                    self.ivars()(size.width as f32);
                }
            }
        }
    );

    pub fn probe(report: impl Fn(f32) + 'static) -> impl Component {
        NativeView::from_parts(
            move |_| {
                let view = MailWidthProbe::alloc(MainThreadMarker::new().unwrap())
                    .set_ivars(Box::new(report));
                let view: Retained<MailWidthProbe> = unsafe { msg_send![super(view), init] };
                Retained::into_super(view)
            },
            |view| view,
            |_, _| {},
            Modifier::new().height(1_usize),
            DefaultPlatform::native_view_registry_key(),
        )
    }
}

#[cfg(all(target_os = "macos", not(feature = "gtk")))]
pub use appkit::probe;

#[cfg(target_os = "android")]
mod android {
    use std::rc::Rc;

    use reactive::platform::android::{JavaObject, layout};
    use reactive::prelude::*;
    use reactive::widgets::NativeView;

    struct Probe {
        report: Box<dyn Fn(f32)>,
        density: f32,
    }

    impl layout::ViewGroupLayout for Probe {
        fn measure(&self, width: i32, height: i32) -> (i32, i32) {
            (
                layout::resolve_size(0, width),
                layout::resolve_size(1, height),
            )
        }

        fn layout(&self, width: i32, _height: i32) {
            if width > 0 {
                // The Android looper applies the resulting signal update
                // after this native layout callback has returned.
                (self.report)(width as f32 / self.density);
            }
        }
    }

    fn density(view: &JavaObject) -> f32 {
        view.call_object("getResources", "()Landroid/content/res/Resources;", &[])
            .expect("view resources")
            .call_object("getDisplayMetrics", "()Landroid/util/DisplayMetrics;", &[])
            .expect("display metrics")
            .get_float_field("density")
    }

    pub fn probe(report: impl Fn(f32) + 'static) -> impl Component {
        NativeView::from_parts(
            move |ctx| {
                let view = layout::new_layout_view(ctx);
                layout::attach(
                    ctx,
                    &view,
                    Rc::new(Probe {
                        report: Box::new(report),
                        density: density(&view),
                    }),
                );
                view
            },
            |view| view,
            |_, _| {},
            Modifier::new().height(1_usize),
            DefaultPlatform::native_view_registry_key(),
        )
    }
}

#[cfg(target_os = "android")]
pub use android::probe;
