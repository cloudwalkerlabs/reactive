use super::flex::measure_view;
use crate::widgets::scroll_view::host_content;
use crate::widgets::{self, NativeView, ScrollDirection};
use objc2::rc::{Retained, Weak};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use objc2_ui_kit::{UIScrollView, UIScrollViewContentInsetAdjustmentBehavior, UIView};
use reactive_core::{Component, FunctionTracker, SetupContext};
use std::cell::OnceCell;
use taffy::Size;

pub type ScrollView = NativeView<Retained<UIView>, Retained<ReactiveScrollView>>;

pub struct ScrollLayout {
    direction: ScrollDirection,
    tracker: OnceCell<FunctionTracker>,
    child: OnceCell<Retained<UIView>>,
}

define_class!(
    #[unsafe(super(UIScrollView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = ScrollLayout]
    #[name = "ReactiveScrollView"]
    pub struct ReactiveScrollView;

    impl ReactiveScrollView {
        #[unsafe(method(layoutSubviews))]
        fn layout(&self) {
            unsafe { let _: () = msg_send![super(self), layoutSubviews]; }
            let layout = self.ivars();
            let (Some(child), Some(tracker)) = (layout.child.get(), layout.tracker.get()) else { return };
            let viewport = self.bounds().size;
            tracker.run_tracking(|| {
                let size = layout.direction.measure_content(
                    Size { width: viewport.width as f32, height: viewport.height as f32 },
                    |known, space| measure_view(child, known, space),
                );
                let size = NSSize::new(size.width.into(), size.height.into());
                let frame = NSRect::new(NSPoint::ZERO, size);
                if child.frame() != frame {
                    child.setFrame(frame);
                }
                if self.contentSize() != size {
                    self.setContentSize(size);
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
                    child: OnceCell::new(),
                });
                let view: Retained<ReactiveScrollView> = unsafe { msg_send![super(view), init] };
                let weak = Weak::new(&*view);
                let _ = view.ivars().tracker.set(ctx.create_fn_tracking(move || {
                    if let Some(view) = weak.load() {
                        view.setNeedsLayout();
                    }
                }));
                let horizontal = direction == ScrollDirection::Horizontal;
                view.setShowsHorizontalScrollIndicator(horizontal);
                view.setShowsVerticalScrollIndicator(!horizontal);
                view.setContentInsetAdjustmentBehavior(
                    UIScrollViewContentInsetAdjustmentBehavior::Never,
                );
                host_content::<super::platform::UIKit, C>(ctx, content, |child| {
                    view.addSubview(&child);
                    let _ = view.ivars().child.set(child);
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
