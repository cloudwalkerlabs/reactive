use crate::widgets::{self, NativeView};
use naui_winui3::Microsoft::UI::Xaml::Controls::Primitives::RangeBase;
use naui_winui3::Microsoft::UI::Xaml::Controls::{ProgressBar, ProgressRing};
use reactive_core::Signal;

pub type ProgressIndicator = NativeView<super::NativeViewHandle, super::NativeViewHandle>;

impl widgets::ProgressIndicator for ProgressIndicator {
    fn new_bar(value: impl Signal<Value = usize> + 'static) -> Self {
        NativeView::from_parts(
            move |ctx| {
                let bar = ProgressBar::new().expect("failed to create WinUI ProgressBar");
                super::ignore_error(bar.SetMinimum(0.0));
                super::ignore_error(bar.SetMaximum(100.0));
                super::ignore_error(bar.SetIsIndeterminate(false));

                ctx.create_effect({
                    let bar = bar.clone();
                    move |_, _| {
                        let v = value.read().min(100) as f64;
                        if let (Ok(dp), Ok(val)) = (
                            RangeBase::ValueProperty(),
                            windows::Foundation::PropertyValue::CreateDouble(v),
                        ) {
                            super::ignore_error(bar.SetValue(&dp, &val));
                        }
                    }
                });

                super::to_element(&bar)
            },
            |el| el,
            |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        )
    }

    fn new_spinner() -> Self {
        NativeView::from_parts(
            |_| {
                let ring = ProgressRing::new().expect("failed to create WinUI ProgressRing");
                super::ignore_error(ring.SetIsActive(true));
                super::ignore_error(ring.SetIsIndeterminate(true));
                super::to_element(&ring)
            },
            |el| el,
            |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        )
    }
}
