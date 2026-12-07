use crate::widgets::{self, NativeView};
use naui_winui3::Microsoft::UI::Xaml::Controls::Primitives::{
    RangeBase, RangeBaseValueChangedEventArgs, RangeBaseValueChangedEventHandler,
};
use naui_winui3::Microsoft::UI::Xaml::Controls::Slider as XamlSlider;
use reactive_core::Signal;
use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;
use windows_core::{IInspectable, Interface, Ref};

pub type Slider = NativeView<super::NativeViewHandle, XamlSlider>;

struct SliderCallback {
    suppress: Rc<Cell<bool>>,
    on_change: Box<dyn Fn(usize)>,
}

thread_local! {
    static SLIDER_HANDLERS: RefCell<Vec<Option<SliderCallback>>> = const { RefCell::new(Vec::new()) };
}

fn insert_slider_handler(suppress: Rc<Cell<bool>>, on_change: impl Fn(usize) + 'static) -> usize {
    SLIDER_HANDLERS.with(|handlers| {
        let mut handlers = handlers.borrow_mut();
        let entry = SliderCallback {
            suppress,
            on_change: Box::new(on_change),
        };
        if let Some((index, slot)) = handlers
            .iter_mut()
            .enumerate()
            .find(|(_, slot)| slot.is_none())
        {
            *slot = Some(entry);
            index
        } else {
            handlers.push(Some(entry));
            handlers.len() - 1
        }
    })
}

fn call_slider_handler(id: usize, new_value: f64) {
    SLIDER_HANDLERS.with(|handlers| {
        if let Some(Some(entry)) = handlers.borrow().get(id) {
            if !entry.suppress.get() {
                (entry.on_change)(new_value.round().max(0.0) as usize);
            }
        }
    });
}

fn remove_slider_handler(id: usize) {
    SLIDER_HANDLERS.with(|handlers| {
        if let Some(slot) = handlers.borrow_mut().get_mut(id) {
            slot.take();
        }
    });
}

impl widgets::Slider for Slider {
    fn new(
        value: impl Signal<Value = usize> + 'static,
        range: impl Signal<Value = Range<usize>> + 'static,
        on_change: impl Fn(usize) + 'static,
    ) -> Self {
        let suppress = Rc::new(Cell::new(false));
        let suppress_for_props = Rc::clone(&suppress);
        NativeView::from_parts(
            move |ctx| {
                let slider = XamlSlider::new().expect("failed to create WinUI Slider");
                let handler_id = insert_slider_handler(Rc::clone(&suppress), on_change);
                let handler = RangeBaseValueChangedEventHandler::new(
                    move |_: Ref<IInspectable>, args: Ref<RangeBaseValueChangedEventArgs>| {
                        if let Some(args) = args.as_ref()
                            && let Ok(val) = args.NewValue()
                        {
                            call_slider_handler(handler_id, val);
                        }
                        Ok(())
                    },
                );
                match slider.ValueChanged(&handler) {
                    Ok(token) => {
                        let slider_cleanup = slider.clone();
                        ctx.on_cleanup(move || {
                            super::ignore_error(slider_cleanup.RemoveValueChanged(token));
                            remove_slider_handler(handler_id);
                        });
                    }
                    Err(error) => {
                        tracing::warn!(?error, "failed to subscribe to WinUI Slider ValueChanged");
                        ctx.on_cleanup(move || remove_slider_handler(handler_id));
                    }
                }

                let range_base = slider
                    .cast::<RangeBase>()
                    .expect("Slider should cast to RangeBase");
                // Bind range before value so the initial value is not clamped
                // against the default 0..100 range.
                ctx.create_effect({
                    let range_base = range_base.clone();
                    let suppress = Rc::clone(&suppress_for_props);
                    move |_, _| {
                        let r = range.read();
                        let prev = suppress.replace(true);
                        super::ignore_error(range_base.SetMinimum(r.start as f64));
                        super::ignore_error(range_base.SetMaximum(r.end as f64));
                        suppress.set(prev);
                    }
                });
                ctx.create_effect({
                    let suppress = Rc::clone(&suppress_for_props);
                    move |_, _| {
                        let v = value.read() as f64;
                        let prev = suppress.replace(true);
                        if let (Ok(dp), Ok(val)) = (
                            RangeBase::ValueProperty(),
                            windows::Foundation::PropertyValue::CreateDouble(v),
                        ) {
                            super::ignore_error(range_base.SetValue(&dp, &val));
                        }
                        suppress.set(prev);
                    }
                });

                slider
            },
            |slider| super::to_element(&slider),
            |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        )
    }
}
