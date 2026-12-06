//! `Flex` as a custom WinUI [`Panel`] running [`FlexTaffyContainer`].

use super::panel::{PanelLayout, attached_layout, create_panel};
use crate::widgets::taffy::FlexTaffyContainer;
use crate::widgets::{
    CommonFlex, CommonModifiers, Modifier, NativeView, NativeViewRegistry, SizeSpec,
};
use naui_winui3::Microsoft::UI::Xaml::Controls::Panel;
use reactive_core::{Component, ComponentId, FunctionTracker, SetupContext, Signal};
use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;
use taffy::{AvailableSpace, RequestedAxis, RunMode, Size};
use windows::Foundation::{Rect, Size as WinSize};

pub type Flex = CommonFlex<super::NativeViewHandle>;

type ViewTree = FlexTaffyContainer<super::NativeViewHandle>;

struct FlexState {
    tree: RefCell<ViewTree>,
    tracker: FunctionTracker,
    /// XAML forbids calling `UIElement::Measure` during `ArrangeOverride`:
    /// doing so re-dirties the layout tree and causes an infinite layout loop.
    allow_measure: Rc<std::cell::Cell<bool>>,
}

impl FlexState {
    /// Measures this Flex inside its padding, as a leaf of a parent Flex.
    fn measure_as_leaf(
        &self,
        known: Size<Option<f32>>,
        available: Size<AvailableSpace>,
    ) -> Size<f32> {
        self.tracker
            .run_tracking(|| self.tree.borrow_mut().measure_as_leaf(known, available))
    }
}

fn measure_child(
    view: &super::NativeViewHandle,
    known: Size<Option<f32>>,
    available: Size<AvailableSpace>,
    allow_measure: bool,
) -> Size<f32> {
    if let Some(flex) = attached_layout(view)
        .and_then(|layout| (layout as Rc<dyn Any>).downcast::<FlexState>().ok())
    {
        return flex.measure_as_leaf(known, available);
    }

    if allow_measure {
        let axis = |known: Option<f32>, avail: AvailableSpace| match (known, avail) {
            (Some(v), _) => v.max(0.0),
            (None, AvailableSpace::Definite(v)) => v.max(0.0),
            (None, AvailableSpace::MinContent) => 0.0,
            (None, AvailableSpace::MaxContent) => f32::INFINITY,
        };

        let constraint = WinSize {
            Width: axis(known.width, available.width),
            Height: axis(known.height, available.height),
        };
        super::ignore_error(view.Measure(constraint));
    }
    let desired = view.DesiredSize().unwrap_or_default();

    Size {
        width: known.width.unwrap_or(desired.Width),
        height: known.height.unwrap_or(desired.Height),
    }
}

impl PanelLayout for FlexState {
    fn measure(&self, available: WinSize) -> WinSize {
        let prev = self.allow_measure.replace(true);
        let result = self.tracker.run_tracking(|| {
            let mut tree = self.tree.borrow_mut();
            let (fixed_w, fixed_h) = tree.root_modifier().unwrap().get_size().read();

            let axis = |avail: f32, fixed: SizeSpec| {
                let known = match fixed {
                    SizeSpec::Fixed(s) => Some(s as f32),
                    SizeSpec::Unspecified => None,
                };
                let space = if avail.is_finite() {
                    AvailableSpace::Definite(avail.max(0.0))
                } else {
                    AvailableSpace::MaxContent
                };
                (known, space)
            };

            let (known_w, avail_w) = axis(available.Width, fixed_w);
            let (known_h, avail_h) = axis(available.Height, fixed_h);

            let output = tree.compute_layout(
                RunMode::PerformLayout,
                Size {
                    width: known_w,
                    height: known_h,
                },
                Size {
                    width: avail_w,
                    height: avail_h,
                },
                RequestedAxis::Both,
            );

            // Re-measure each child at its final computed size during the
            // Measure pass (never in ArrangeOverride), so text wrapping and
            // nested containers settle with their exact dimensions.
            let final_sizes: Vec<_> = tree
                .iter()
                .filter_map(|(view, layout)| {
                    let layout = layout?;
                    Some((
                        view.clone(),
                        WinSize {
                            Width: layout.size.width.max(0.0),
                            Height: layout.size.height.max(0.0),
                        },
                    ))
                })
                .collect();
            drop(tree);
            for (view, size) in final_sizes {
                super::ignore_error(view.Measure(size));
            }

            let w = if available.Width.is_finite() {
                output.size.width.ceil().min(available.Width)
            } else {
                output.size.width.ceil()
            };
            let h = if available.Height.is_finite() {
                output.size.height.ceil().min(available.Height)
            } else {
                output.size.height.ceil()
            };

            WinSize {
                Width: w.max(0.0),
                Height: h.max(0.0),
            }
        });
        self.allow_measure.set(prev);
        result
    }

    fn arrange(&self, final_size: WinSize) -> WinSize {
        // Never call `Measure` during `ArrangeOverride` — doing so invalidates
        // XAML layout and causes an infinite Measure/Arrange loop.
        let prev = self.allow_measure.replace(false);
        let placements: Vec<_> = self.tracker.run_tracking(|| {
            let mut tree = self.tree.borrow_mut();
            let size = Size {
                width: final_size.Width.max(0.0),
                height: final_size.Height.max(0.0),
            };
            tree.compute_layout(
                RunMode::PerformLayout,
                size.map(Some),
                size.map(AvailableSpace::Definite),
                RequestedAxis::Both,
            );

            tree.iter()
                .filter_map(|(view, layout)| {
                    let layout = layout?;
                    Some((
                        view.clone(),
                        Rect {
                            X: layout.location.x,
                            Y: layout.location.y,
                            Width: layout.size.width.max(0.0),
                            Height: layout.size.height.max(0.0),
                        },
                    ))
                })
                .collect()
        });
        self.allow_measure.set(prev);

        for (view, rect) in placements {
            super::ignore_error(view.Arrange(rect));
        }

        final_size
    }
}

struct FlexRegistry {
    panel: Panel,
    state: Rc<FlexState>,
}

impl NativeViewRegistry<super::NativeViewHandle> for FlexRegistry {
    fn update_view(
        &self,
        component_id: ComponentId,
        view: super::NativeViewHandle,
        modifier: Modifier,
    ) {
        let next = self
            .state
            .tree
            .borrow_mut()
            .insert_child(view.clone(), modifier, component_id);

        if let Ok(children) = self.panel.Children() {
            let mut existing = 0;
            if children.IndexOf(&view, &mut existing).unwrap_or(false) {
                super::ignore_error(children.RemoveAt(existing));
            }
            let mut next_idx = 0;
            if let Some(next_view) = next
                && children.IndexOf(&next_view, &mut next_idx).unwrap_or(false)
            {
                super::ignore_error(children.InsertAt(next_idx, &view));
            } else {
                super::ignore_error(children.Append(&view));
            }
        }
        super::ignore_error(self.panel.InvalidateMeasure());
    }

    fn clear_view(&self, _component_id: ComponentId, view: super::NativeViewHandle) {
        self.state.tree.borrow_mut().remove_child(&view);
        if let Ok(children) = self.panel.Children() {
            let mut existing = 0;
            if children.IndexOf(&view, &mut existing).unwrap_or(false) {
                super::ignore_error(children.RemoveAt(existing));
            }
        }
        super::ignore_error(self.panel.InvalidateMeasure());
    }
}

impl Component for Flex {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        let Self {
            props,
            children,
            modifier,
            ..
        } = *self;

        let panel_slot: Rc<RefCell<Option<Panel>>> = Rc::new(RefCell::new(None));
        let tracker = ctx.create_fn_tracking({
            let panel_slot = Rc::clone(&panel_slot);
            move || {
                if let Some(panel) = panel_slot.borrow().as_ref() {
                    super::ignore_error(panel.InvalidateMeasure());
                }
            }
        });

        let allow_measure = Rc::new(std::cell::Cell::new(true));
        let tree = ViewTree::new(ctx.scope(), props.read(), {
            let allow_measure = Rc::clone(&allow_measure);
            move |view, known, available| measure_child(view, known, available, allow_measure.get())
        });
        let state = Rc::new(FlexState {
            tree: RefCell::new(tree),
            tracker,
            allow_measure,
        });

        let panel = create_panel(ctx, state.clone());
        *panel_slot.borrow_mut() = Some(panel.clone());
        state.tree.borrow_mut().set_root(
            super::to_element(&panel),
            modifier.clone(),
            ctx.component_id(),
        );

        NativeView::from_parts(
            {
                let panel = panel.clone();
                move |_| panel
            },
            |panel| super::to_element(&panel),
            |_, _| {},
            modifier,
            &super::VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);

        ctx.create_effect({
            let state = Rc::clone(&state);
            let panel = panel.clone();
            move |_, _| {
                state.tree.borrow_mut().set_props(props.read());
                super::ignore_error(panel.InvalidateMeasure());
            }
        });

        let registry: Rc<dyn NativeViewRegistry<_>> = Rc::new(FlexRegistry { panel, state });
        for child in children {
            let registry = Rc::clone(&registry);
            ctx.child(move |child_ctx: &mut SetupContext| {
                child_ctx.set_static_context(&super::VIEW_REGISTRY_KEY, registry);
                child_ctx.boxed_child(child);
            });
        }
    }
}
