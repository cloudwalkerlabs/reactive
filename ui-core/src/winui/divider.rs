use crate::widgets::{self, DividerOrientation, NativeDivider, NativeView};
use naui_winui3::Microsoft::UI::Xaml::{Application, Controls::Border, Media::Brush};
use windows::Foundation::PropertyValue;
use windows_core::Interface;

pub type Divider = NativeDivider<super::NativeViewHandle, Border>;

impl widgets::Divider for Divider {
    fn new(orientation: DividerOrientation) -> Self {
        NativeDivider::from_view(
            NativeView::from_parts(
                |_| {
                    let divider = Border::new().expect("failed to create WinUI Border");
                    if let Ok(brush) = Application::Current()
                        .and_then(|app| app.Resources())
                        .and_then(|resources| {
                            let key = PropertyValue::CreateString(&super::hstring(
                                "DividerStrokeColorDefaultBrush",
                            ))?;
                            resources.Lookup(&key)
                        })
                        .and_then(|brush| brush.cast::<Brush>())
                    {
                        super::ignore_error(divider.SetBackground(&brush));
                    }
                    divider
                },
                |divider| super::to_element(&divider),
                |_, _| {},
                Default::default(),
                &super::VIEW_REGISTRY_KEY,
            ),
            orientation,
        )
    }
}
