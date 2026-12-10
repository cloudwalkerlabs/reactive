use super::flex::measure_view;
use crate::widgets::scroll_view::host_content;
use crate::widgets::{self, NativeView, ScrollDirection};
use objc2::rc::{Retained, Weak};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSScrollView, NSView};
use objc2_foundation::NSSize;
use reactive_core::{Component, FunctionTracker, SetupContext};
use std::cell::OnceCell;
use taffy::Size;

pub type ScrollView = NativeView<Retained<NSView>, Retained<ReactiveScrollView>>;

pub struct ScrollLayout {
    direction: ScrollDirection,
    tracker: OnceCell<FunctionTracker>,
}

define_class!(
    #[unsafe(super(NSScrollView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = ScrollLayout]
    #[name = "ReactiveScrollView"]
    pub struct ReactiveScrollView;

    impl ReactiveScrollView {
        #[unsafe(method(layout))]
        fn layout(&self) {
            unsafe { let _: () = msg_send![super(self), layout]; }
            let Some(document) = self.documentView() else { return };
            let Some(tracker) = self.ivars().tracker.get() else { return };
            let viewport = self.contentSize();
            tracker.run_tracking(|| {
                let size = self.ivars().direction.measure_content(
                    Size { width: viewport.width as f32, height: viewport.height as f32 },
                    |known, space| measure_view(&document, known, space),
                );
                let size = NSSize::new(size.width.into(), size.height.into());
                if document.frame().size != size {
                    document.setFrameSize(size);
                }
            });
        }
    }
);

impl widgets::ScrollView for ScrollView {
    fn new<C: Component + 'static>(
        direction: ScrollDirection,
        content: impl FnOnce(&mut SetupContext) -> C + 'static,
    ) -> Self {
        NativeView::from_parts(
            move |ctx| {
                let mtm = MainThreadMarker::new().expect("must be on main thread");
                let view = ReactiveScrollView::alloc(mtm).set_ivars(ScrollLayout {
                    direction,
                    tracker: OnceCell::new(),
                });
                let view: Retained<ReactiveScrollView> = unsafe { msg_send![super(view), init] };
                let weak = Weak::new(&*view);
                let _ = view.ivars().tracker.set(ctx.create_fn_tracking(move || {
                    if let Some(view) = weak.load() {
                        view.setNeedsLayout(true);
                    }
                }));
                let horizontal = direction == ScrollDirection::Horizontal;
                view.setHasHorizontalScroller(horizontal);
                view.setHasVerticalScroller(!horizontal);
                view.setAutohidesScrollers(true);
                host_content::<super::platform::AppKit, C>(ctx, content, |child| {
                    // The scroll view gives the document its frame in layout.
                    // Let the clip view use that frame instead of the Flex's intrinsic size.
                    child.setTranslatesAutoresizingMaskIntoConstraints(true);
                    view.setDocumentView(Some(&child));
                });
                view
            },
            |view| view.into_super().into_super(),
            |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        )
    }
}
