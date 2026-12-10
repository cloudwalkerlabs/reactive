// Backends without a viewport probe use the compact layout.
#[cfg(not(any(target_os = "android", all(target_os = "macos", not(feature = "gtk")))))]
pub fn probe(_report: impl Fn(f32) + 'static) -> impl reactive::prelude::Component {}

#[cfg(all(target_os = "macos", not(feature = "gtk")))]
mod appkit {
    use std::cell::Cell;

    use objc2::{
        DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, rc::Retained,
        runtime::AnyObject, sel,
    };
    use objc2_app_kit::NSView;
    use objc2_foundation::{NSArray, NSRunLoop, NSRunLoopCommonModes, NSSize};
    use reactive::prelude::*;
    use reactive::widgets::NativeView;

    struct Probe {
        report: Box<dyn Fn(f32)>,
        pending: Cell<Option<f32>>,
    }

    define_class!(
        #[unsafe(super(NSView))]
        #[thread_kind = MainThreadOnly]
        #[ivars = Probe]
        struct MailWidthProbe;

        impl MailWidthProbe {
            #[unsafe(method(setFrameSize:))]
            fn set_frame_size(&self, size: NSSize) {
                unsafe { let _: () = msg_send![super(self), setFrameSize: size]; }
                if size.width > 0.0
                    && self.ivars().pending.replace(Some(size.width as f32)).is_none()
                {
                    // A recycled row can tick the reactive scope synchronously during
                    // collection layout. Defer publishing the width itself so that
                    // this tick cannot replace the collection inside its layout pass.
                    // SAFETY: The registered selector takes one object argument.
                    unsafe {
                        NSRunLoop::currentRunLoop().performSelector_target_argument_order_modes(
                            sel!(publishMeasuredWidth:),
                            self.as_ref(),
                            None,
                            0,
                            &NSArray::from_slice(&[NSRunLoopCommonModes]),
                        );
                    }
                }
            }

            #[unsafe(method(publishMeasuredWidth:))]
            fn publish_measured_width(&self, _: Option<&AnyObject>) {
                if let Some(width) = self.ivars().pending.take() {
                    (self.ivars().report)(width);
                }
            }
        }
    );

    pub fn probe(report: impl Fn(f32) + 'static) -> impl Component {
        NativeView::from_parts(
            move |ctx| {
                let view =
                    MailWidthProbe::alloc(MainThreadMarker::new().unwrap()).set_ivars(Probe {
                        report: Box::new(report),
                        pending: Cell::new(None),
                    });
                let view: Retained<MailWidthProbe> = unsafe { msg_send![super(view), init] };
                ctx.on_cleanup({
                    let view = view.clone();
                    move || {
                        // SAFETY: This cancels the same selector queued on the main thread.
                        unsafe {
                            NSRunLoop::currentRunLoop().cancelPerformSelector_target_argument(
                                sel!(publishMeasuredWidth:),
                                view.as_ref(),
                                None,
                            );
                        }
                    }
                });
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
