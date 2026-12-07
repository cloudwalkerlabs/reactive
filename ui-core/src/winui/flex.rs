//! `Flex` as a custom WinUI [`Panel`] running [`FlexTaffyContainer`].

use super::panel::{PanelLayout, attached_layout, create_styled_panel, in_arrange};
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
    panel: RefCell<Option<Panel>>,
    tracker: FunctionTracker,
    /// Placements computed during `MeasureOverride`, keyed by the container
    /// size they were laid out for. Reused in `ArrangeOverride` when
    /// `final_size` matches, avoiding stale `DesiredSize` reads when XAML
    /// forbids calling `UIElement::Measure` inside `ArrangeOverride`.
    cached_layout: RefCell<Option<(WinSize, Vec<(super::NativeViewHandle, Rect)>)>>,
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

    /// Computes and caches the exact layout for `(width, height)` during the
    /// Measure pass, recursively preparing nested `Flex` containers and
    /// measuring leaf views at their final rects.
    fn prepare_arrange(&self, width: f32, height: f32) {
        let placements: Vec<_> = self.tracker.run_tracking(|| {
            let mut tree = self.tree.borrow_mut();
            let size = Size {
                width: width.max(0.0),
                height: height.max(0.0),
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

        for (view, rect) in &placements {
            super::ignore_error(view.Measure(WinSize {
                Width: rect.Width,
                Height: rect.Height,
            }));
            if let Some(child_flex) = attached_layout(view)
                .and_then(|layout| (layout as Rc<dyn Any>).downcast::<FlexState>().ok())
            {
                child_flex.prepare_arrange(rect.Width, rect.Height);
            }
        }

        *self.cached_layout.borrow_mut() = Some((
            WinSize {
                Width: width.max(0.0),
                Height: height.max(0.0),
            },
            placements,
        ));
    }
}

fn measure_child(
    view: &super::NativeViewHandle,
    known: Size<Option<f32>>,
    available: Size<AvailableSpace>,
) -> Size<f32> {
    if let Some(flex) = attached_layout(view)
        .and_then(|layout| (layout as Rc<dyn Any>).downcast::<FlexState>().ok())
    {
        return flex.measure_as_leaf(known, available);
    }

    if !in_arrange() {
        let axis = |known: Option<f32>, avail: AvailableSpace| match (known, avail) {
            (Some(v), _) => v.max(0.0),
            (None, AvailableSpace::Definite(v)) => v.max(0.0),
            // XAML TextBlock treats Width == 0.0 inconsistently for wrapping;
            // 1.0 forces a minimum-content wrap to the longest word.
            (None, AvailableSpace::MinContent) => 1.0,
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
        self.tracker.run_tracking(|| {
            let mut tree = self.tree.borrow_mut();
            let (fixed_w, fixed_h) = tree.root_modifier().unwrap().get_size().read();
            let (explicit_w, explicit_h) = self
                .panel
                .borrow()
                .as_ref()
                .map(|p| {
                    let w = p.Width().ok().filter(|v| v.is_finite()).map(|v| v as f32);
                    let h = p.Height().ok().filter(|v| v.is_finite()).map(|v| v as f32);
                    (w, h)
                })
                .unwrap_or((None, None));

            let axis = |avail: f32, fixed: SizeSpec, explicit: Option<f32>| {
                let known = match fixed {
                    SizeSpec::Fixed(s) => Some(s as f32),
                    SizeSpec::Unspecified => explicit,
                };
                let space = if avail.is_finite() {
                    AvailableSpace::Definite(avail.max(0.0))
                } else {
                    AvailableSpace::MaxContent
                };
                (known, space)
            };

            let (known_w, avail_w) = axis(available.Width, fixed_w, explicit_w);
            let (known_h, avail_h) = axis(available.Height, fixed_h, explicit_h);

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

            // Collect placements and re-measure each child at its final
            // computed size during the Measure pass (never in ArrangeOverride),
            // so text wrapping and nested containers settle with their exact
            // dimensions.
            let placements: Vec<_> = tree
                .iter()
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
                .collect();
            drop(tree);
            for (view, rect) in &placements {
                super::ignore_error(view.Measure(WinSize {
                    Width: rect.Width,
                    Height: rect.Height,
                }));
                if let Some(child_flex) = attached_layout(view)
                    .and_then(|layout| (layout as Rc<dyn Any>).downcast::<FlexState>().ok())
                {
                    child_flex.prepare_arrange(rect.Width, rect.Height);
                }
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

            let measured = WinSize {
                Width: w.max(0.0),
                Height: h.max(0.0),
            };
            // Always refresh cached placements on each measure pass so layout
            // changes at an unchanged container size (e.g. switching
            // JustifyContent or toggling a child) never reuse stale frames.
            // When a parent Flex calls `prepare_arrange` after `view.Measure`,
            // that runs afterwards and overwrites the cache with the exact
            // parent-constrained placements.
            *self.cached_layout.borrow_mut() = Some((measured, placements));
            measured
        })
    }

    fn arrange(&self, final_size: WinSize) -> WinSize {
        // Reuse the placements computed in MeasureOverride when the size
        // matches; otherwise recompute without calling `UIElement::Measure`
        // (which XAML forbids during ArrangeOverride).
        let cached = self.cached_layout.borrow().as_ref().and_then(|(size, p)| {
            ((size.Width - final_size.Width).abs() < 1.0
                && (size.Height - final_size.Height).abs() < 1.0)
                .then(|| p.clone())
        });

        let placements: Vec<_> = cached.unwrap_or_else(|| {
            self.tracker.run_tracking(|| {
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
            })
        });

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
        self.state.cached_layout.borrow_mut().take();
    }

    fn clear_view(&self, _component_id: ComponentId, view: super::NativeViewHandle) {
        self.state.tree.borrow_mut().remove_child(&view);
        self.state.cached_layout.borrow_mut().take();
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
            surface,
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

        let tree = ViewTree::new(ctx.scope(), props.read(), measure_child);
        let state = Rc::new(FlexState {
            tree: RefCell::new(tree),
            panel: RefCell::new(None),
            tracker,
            cached_layout: RefCell::new(None),
        });

        let panel = create_styled_panel(ctx, state.clone(), surface);
        *panel_slot.borrow_mut() = Some(panel.clone());
        *state.panel.borrow_mut() = Some(panel.clone());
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

        let layout_direction = ctx.use_context(&crate::widgets::LAYOUT_DIRECTION);
        ctx.create_effect({
            let state = Rc::clone(&state);
            let panel = panel.clone();
            move |_, _| {
                let direction = layout_direction.read().unwrap_or_default();
                {
                    let mut tree = state.tree.borrow_mut();
                    tree.set_props(props.read());
                    tree.set_direction(direction);
                }
                state.cached_layout.borrow_mut().take();
                super::ignore_error(panel.InvalidateMeasure());
            }
        });

        ctx.on_cleanup({
            let state = Rc::clone(&state);
            let panel_slot = Rc::clone(&panel_slot);
            move || {
                state.panel.borrow_mut().take();
                state.cached_layout.borrow_mut().take();
                panel_slot.borrow_mut().take();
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
