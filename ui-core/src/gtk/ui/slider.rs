use crate::Prop;
use crate::widgets;
use crate::widgets::NativeView;
use glib::object::{Cast, ObjectExt};
use gtk4::prelude::{RangeExt, ScaleExt};
use reactive_core::Signal;
use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

pub type Slider = NativeView<gtk4::Widget, gtk4::Scale>;

const APPLYING_KEY: &str = "reactive-slider-applying";

trait ScaleRange: Clone + 'static {
    fn set_range(&self, start: f64, end: f64);
    fn set_value(&self, value: f64);
    fn value(&self) -> f64;
    fn connect_value_changed(&self, f: impl Fn(&Self) + 'static);
    fn set_applying(&self, flag: Rc<Cell<bool>>);
    fn applying(&self) -> Option<Rc<Cell<bool>>>;
}

impl ScaleRange for gtk4::Scale {
    fn set_range(&self, start: f64, end: f64) {
        RangeExt::set_range(self, start, end);
    }

    fn set_value(&self, value: f64) {
        RangeExt::set_value(self, value);
    }

    fn value(&self) -> f64 {
        RangeExt::value(self)
    }

    fn connect_value_changed(&self, f: impl Fn(&Self) + 'static) {
        RangeExt::connect_value_changed(self, f);
    }

    fn set_applying(&self, flag: Rc<Cell<bool>>) {
        unsafe { self.set_data(APPLYING_KEY, flag) };
    }

    fn applying(&self) -> Option<Rc<Cell<bool>>> {
        // SAFETY: APPLYING_KEY only ever holds `Rc<Cell<bool>>` set by `attach_on_change`.
        unsafe { self.data::<Rc<Cell<bool>>>(APPLYING_KEY) }
            .map(|ptr| unsafe { ptr.as_ref() }.clone())
    }
}

fn while_applying<S: ScaleRange>(scale: &S, f: impl FnOnce()) {
    let applying = scale.applying();
    let was = applying.as_ref().map(|flag| flag.replace(true));
    f();
    if let (Some(flag), Some(was)) = (applying, was) {
        flag.set(was);
    }
}

fn apply_value<S: ScaleRange>(scale: &S, value: usize) {
    while_applying(scale, || scale.set_value(value as f64));
}

fn apply_range<S: ScaleRange>(scale: &S, range: Range<usize>) {
    while_applying(scale, || {
        scale.set_range(range.start as f64, range.end as f64);
    });
}

fn attach_on_change<S: ScaleRange>(scale: &S, on_change: impl Fn(usize) + 'static) {
    let applying = Rc::new(Cell::new(false));
    scale.set_applying(applying.clone());
    scale.connect_value_changed(move |s| {
        if !applying.get() {
            on_change(s.value().round().max(0.0) as usize);
        }
    });
}

pub static PROP_VALUE: Prop<Slider, gtk4::Scale, usize> = Prop::new(|scale, value| {
    apply_value(scale, value);
});

pub static PROP_RANGE: Prop<Slider, gtk4::Scale, Range<usize>> = Prop::new(|scale, range| {
    apply_range(scale, range);
});

impl widgets::Slider for Slider {
    fn new(
        value: impl Signal<Value = usize> + 'static,
        range: impl Signal<Value = Range<usize>> + 'static,
        on_change: impl Fn(usize) + 'static,
    ) -> Self {
        NativeView::from_parts(
            move |_| {
                let scale = gtk4::Scale::new(gtk4::Orientation::Horizontal, gtk4::Adjustment::NONE);
                scale.set_draw_value(false);
                attach_on_change(&scale, on_change);
                scale
            },
            |s| s.upcast(),
            |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        )
        // Range first, so the initial value is not clamped to the empty
        // default adjustment.
        .bind(PROP_RANGE, range)
        .bind(PROP_VALUE, value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widgets::NativeViewRegistry;
    use reactive_core::{Component, ComponentId, ContextKey, ReactiveScope, SetupContext};
    use std::cell::RefCell;
    use std::task::{Context, Waker};

    /// Models `gtk4::Scale`'s adjustment semantics: default range `0..0`,
    /// `set_range` and `set_value` clamp `value` into `[lower, upper]` and
    /// emit `value-changed` synchronously whenever `value` moves.
    #[derive(Clone, Default)]
    struct FakeScale(Rc<RefCell<FakeScaleInner>>);

    impl crate::widgets::NativeAccessibility for FakeScale {}

    #[derive(Default)]
    struct FakeScaleInner {
        lower: f64,
        upper: f64,
        value: f64,
        applying: Option<Rc<Cell<bool>>>,
        on_changed: Option<Rc<dyn Fn(&FakeScale)>>,
    }

    impl FakeScale {
        fn notify_if_changed(&self, before: f64, after: f64) {
            if before != after {
                let cb = self.0.borrow().on_changed.clone();
                if let Some(cb) = cb {
                    cb(self);
                }
            }
        }
    }

    impl ScaleRange for FakeScale {
        fn set_range(&self, start: f64, end: f64) {
            let (before, after) = {
                let mut inner = self.0.borrow_mut();
                inner.lower = start;
                inner.upper = end;
                let before = inner.value;
                inner.value = inner.value.clamp(start, end);
                (before, inner.value)
            };
            self.notify_if_changed(before, after);
        }

        fn set_value(&self, value: f64) {
            let (before, after) = {
                let mut inner = self.0.borrow_mut();
                let before = inner.value;
                inner.value = value.clamp(inner.lower, inner.upper);
                (before, inner.value)
            };
            self.notify_if_changed(before, after);
        }

        fn value(&self) -> f64 {
            self.0.borrow().value
        }

        fn connect_value_changed(&self, f: impl Fn(&Self) + 'static) {
            self.0.borrow_mut().on_changed = Some(Rc::new(f));
        }

        fn set_applying(&self, flag: Rc<Cell<bool>>) {
            self.0.borrow_mut().applying = Some(flag);
        }

        fn applying(&self) -> Option<Rc<Cell<bool>>> {
            self.0.borrow().applying.clone()
        }
    }

    type FakeSlider = NativeView<FakeScale, FakeScale>;

    static FAKE_REGISTRY: ContextKey<Rc<dyn NativeViewRegistry<FakeScale>>> = ContextKey::new();
    static FAKE_PROP_RANGE: Prop<FakeSlider, FakeScale, Range<usize>> =
        Prop::new(|scale, range| apply_range(scale, range));
    static FAKE_PROP_VALUE: Prop<FakeSlider, FakeScale, usize> =
        Prop::new(|scale, value| apply_value(scale, value));

    #[test]
    fn programmatic_range_and_value_updates_suppress_on_change() {
        let scope = ReactiveScope::new();
        let captured: Rc<RefCell<Option<FakeScale>>> = Default::default();
        struct Capture(Rc<RefCell<Option<FakeScale>>>);
        impl NativeViewRegistry<FakeScale> for Capture {
            fn update_view(&self, _: ComponentId, view: FakeScale, _: crate::widgets::Modifier) {
                *self.0.borrow_mut() = Some(view);
            }
            fn clear_view(&self, _: ComponentId, _: FakeScale) {}
        }

        let mut ctx = SetupContext::new_root(&scope);
        ctx.set_static_context(
            &FAKE_REGISTRY,
            Rc::new(Capture(captured.clone())) as Rc<dyn NativeViewRegistry<FakeScale>>,
        );

        let value = ctx.create_signal(75usize);
        let range = ctx.create_signal(50usize..100usize);
        let callbacks = Rc::new(RefCell::new(Vec::new()));
        let on_change = {
            let value = value.clone();
            let callbacks = callbacks.clone();
            move |v| {
                callbacks.borrow_mut().push(v);
                value.update(v);
            }
        };

        let slider = FakeSlider::from_parts(
            move |_| {
                let scale = FakeScale::default();
                attach_on_change(&scale, on_change);
                scale
            },
            |s| s,
            |_, _| {},
            Default::default(),
            &FAKE_REGISTRY,
        )
        .bind(FAKE_PROP_RANGE, range.clone())
        .bind(FAKE_PROP_VALUE, value.clone());
        Box::new(slider).setup(&mut ctx);

        let scale = captured.borrow().clone().expect("slider registered");
        // Setting a nonzero lower bound (50..100) must not clamp default 0 to
        // 50 and write 50 back into the model before the value binding reads 75.
        assert_eq!(value.read(), 75);
        assert_eq!(scale.value(), 75.0);
        assert!(callbacks.borrow().is_empty());

        // Subsequent programmatic value and range updates stay quiet.
        value.update(85usize);
        range.update(60usize..120usize);
        scope.tick(&mut Context::from_waker(Waker::noop()));
        assert_eq!(value.read(), 85);
        assert_eq!(scale.value(), 85.0);
        assert!(callbacks.borrow().is_empty());

        // Raising the lower bound above the current value clamps the widget
        // without firing `on_change`.
        range.update(90usize..120usize);
        scope.tick(&mut Context::from_waker(Waker::noop()));
        assert_eq!(scale.value(), 90.0);
        assert!(callbacks.borrow().is_empty());

        // User-initiated changes still fire `on_change`.
        scale.set_value(95.0);
        assert_eq!(*callbacks.borrow(), [95]);
        assert_eq!(value.read(), 95);
    }
}
