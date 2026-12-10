//! Headless [`MockPlatform`] and [`TestHarness`] for unit-testing reactive
//! components in `cargo test` without a display server, simulator, or emulator.

use crate::widgets::{
    APP_LIFECYCLE, Accessibility, Alert, AlertAction, AlertPlatform, Alignment, AppLifecycle,
    Button, ButtonRole, COLOR_SCHEME, CONTENT_INSETS, Color, ColorScheme, CommonFlex, CommonWindow,
    ContentFit, ContextMenu, ContextMenuPlatform, Divider, DividerOrientation, Edit, FocusHandle,
    FontWeight, HostedView, Image, ImageCodec, LAYOUT_DIRECTION, LOCALE, Label, LayoutDirection,
    List, ListComparator, ListData, ListItems, ListOrientation, ListRow, ListState, MenuItem,
    Modifier, NativeAccessibility, NativeDivider, NativePressable, NativeView, NativeViewRegistry,
    NavigationPlatform, NavigationStack, Picker, Platform, Pressable, ProgressIndicator, ReturnKey,
    ScrollDirection, ScrollView, SecureInput, Sheet, SheetPlatform, Slider, Stack, SurfaceStyle,
    TabPlatform, TabView, TextAlignment, TextEditor, TextInput, Toggle, VectorAsset, WINDOW_INSETS,
    WindowInsets, WithModifier, bind_routes, bind_sheet, bind_tabs, row_content, row_factory,
};
use reactive_core::{
    BoxedComponent, Component, ComponentId, ContextKey, ReactiveScope, ReadStoredSignal,
    SetupContext, Signal, StoredSignal,
};
use std::cell::RefCell;
use std::error::Error;
use std::ops::Range;
use std::rc::Rc;
use std::task::{Context, Waker};

/// Identifies the widget kind represented by a [`MockView`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MockKind {
    Root,
    Window,
    Flex,
    Stack,
    Label,
    Button,
    Pressable,
    Divider,
    Image,
    ProgressIndicator,
    TextInput,
    SecureInput,
    Slider,
    Toggle,
    Picker,
    ScrollView,
    List,
    NavigationStack,
    TabView,
    ContextMenu,
    Sheet,
    Alert,
}

/// In-memory state of a single [`MockView`].
pub struct MockNode {
    pub kind: MockKind,
    pub text: String,
    pub detail: String,
    pub visible: bool,
    pub enabled: bool,
    pub read_only: bool,
    pub checked: Option<bool>,
    pub selected: Option<usize>,
    pub options: Vec<String>,
    pub slider_value: Option<usize>,
    pub progress: Option<usize>,
    pub accessibility: Option<Accessibility>,
    pub editor: Option<TextEditor>,
    pub color: Option<Color>,
    pub placeholder_color: Option<Color>,
    pub font_size: Option<f64>,
    pub font_weight: Option<FontWeight>,
    pub button_role: ButtonRole,
    pub button_accent: Option<Color>,
    pub vector_asset: Option<VectorAsset>,
    pub tint: Option<Color>,
    pub content_fit: Option<ContentFit>,
    pub layout_invalidations: usize,
    pub children: Vec<(ComponentId, MockView)>,
    on_press: Option<Rc<dyn Fn()>>,
    on_toggle: Option<Rc<dyn Fn(bool)>>,
    on_select: Option<Rc<dyn Fn(usize)>>,
    on_slide: Option<Rc<dyn Fn(usize)>>,
    on_submit: Option<Rc<dyn Fn()>>,
    on_close_request: Option<Rc<dyn Fn() -> bool>>,
    alert_actions: Vec<AlertAction>,
    alert_open: Option<StoredSignal<bool>>,
    menu_items: Vec<MenuItem>,
    dismiss_sheet: Option<Rc<dyn Fn()>>,
}

impl MockNode {
    fn new(kind: MockKind) -> Self {
        Self {
            kind,
            text: String::new(),
            detail: String::new(),
            visible: true,
            enabled: true,
            read_only: false,
            checked: None,
            selected: None,
            options: Vec::new(),
            slider_value: None,
            progress: None,
            accessibility: None,
            editor: None,
            color: None,
            placeholder_color: None,
            font_size: None,
            font_weight: None,
            button_role: ButtonRole::Default,
            button_accent: None,
            vector_asset: None,
            tint: None,
            content_fit: None,
            layout_invalidations: 0,
            children: Vec::new(),
            on_press: None,
            on_toggle: None,
            on_select: None,
            on_slide: None,
            on_submit: None,
            on_close_request: None,
            alert_actions: Vec::new(),
            alert_open: None,
            menu_items: Vec::new(),
            dismiss_sheet: None,
        }
    }
}

/// Handle to a node in the headless mock view tree.
#[derive(Clone)]
pub struct MockView(Rc<RefCell<MockNode>>);

impl PartialEq for MockView {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for MockView {}

impl MockView {
    pub(crate) fn new(kind: MockKind) -> Self {
        Self(Rc::new(RefCell::new(MockNode::new(kind))))
    }

    pub fn borrow(&self) -> std::cell::Ref<'_, MockNode> {
        self.0.borrow()
    }

    pub fn borrow_mut(&self) -> std::cell::RefMut<'_, MockNode> {
        self.0.borrow_mut()
    }

    fn insert_child(&self, scope: &ReactiveScope, id: ComponentId, child: MockView) {
        let mut node = self.0.borrow_mut();
        if let Some(existing) = node.children.iter_mut().find(|(cid, _)| *cid == id) {
            existing.1 = child;
            return;
        }
        let pos = node
            .children
            .binary_search_by(|(cid, _)| scope.compare_components(*cid, id))
            .unwrap_or_else(|pos| pos);
        node.children.insert(pos, (id, child));
    }

    fn remove_child(&self, id: ComponentId, child: &MockView) {
        let mut node = self.0.borrow_mut();
        if let Some(pos) = node
            .children
            .iter()
            .position(|(cid, v)| *cid == id && v == child)
        {
            node.children.remove(pos);
        }
    }

    fn visit_visible(&self, f: &mut impl FnMut(&MockView)) {
        if !self.0.borrow().visible {
            return;
        }
        f(self);
        let children: Vec<MockView> = self
            .0
            .borrow()
            .children
            .iter()
            .map(|(_, v)| v.clone())
            .collect();
        for child in children {
            child.visit_visible(f);
        }
    }
}

impl NativeAccessibility for MockView {
    fn bind_accessibility(
        ctx: &SetupContext,
        view: Self,
        value: Rc<dyn Signal<Value = Accessibility>>,
    ) {
        ctx.create_effect(move |_, _| {
            view.borrow_mut().accessibility = Some(value.read());
        });
    }
}

static VIEW_REGISTRY_KEY: ContextKey<Rc<dyn NativeViewRegistry<MockView>>> = ContextKey::new();
static OVERLAY_ROOT_KEY: ContextKey<MockView> = ContextKey::new();

struct MockRegistry {
    scope: ReactiveScope,
    parent: MockView,
}

impl NativeViewRegistry<MockView> for MockRegistry {
    fn update_view(&self, component_id: ComponentId, view: MockView, _modifier: Modifier) {
        self.parent.insert_child(&self.scope, component_id, view);
    }

    fn clear_view(&self, component_id: ComponentId, view: MockView) {
        self.parent.remove_child(component_id, &view);
    }
}

/// Headless [`Platform`] implementation backed by an in-memory [`MockView`] tree.
pub struct MockPlatform;

impl Platform for MockPlatform {
    type NativeViewHandle = MockView;
    type ImageCodec = MockImageCodec;
    type Button = MockButton;
    type Pressable = MockPressable;
    type Divider = MockDivider;
    type Label = MockLabel;
    type Image = MockImage;
    type ProgressIndicator = MockProgressIndicator;
    type TextInput = MockTextInput;
    type SecureInput = MockSecureInput;
    type Slider = MockSlider;
    type Toggle = MockToggle;
    type Picker = MockPicker;
    type ScrollView = MockScrollView;
    type Stack = MockStack;
    type Window = MockWindow;
    type List = MockList;
    type Flex = MockFlex;

    fn native_view_registry_key() -> &'static ContextKey<Rc<dyn NativeViewRegistry<MockView>>> {
        &VIEW_REGISTRY_KEY
    }

    fn run_app(setup: impl FnOnce(&mut SetupContext) + 'static) {
        let _harness = TestHarness::new(setup);
    }

    fn register_back_handler(_on_back: impl FnMut() -> bool + 'static) {}
}

pub struct MockImageCodec;

impl ImageCodec for MockImageCodec {
    type NativeHandle = Vec<u8>;

    fn decode_static(
        data: &'static [u8],
    ) -> Result<Self::NativeHandle, Box<dyn Error + Send + Sync>> {
        Ok(data.to_vec())
    }

    fn decode_owned(data: Vec<u8>) -> Result<Self::NativeHandle, Box<dyn Error + Send + Sync>> {
        Ok(data)
    }
}

macro_rules! mock_view_type {
    ($name:ident) => {
        pub struct $name(NativeView<MockView, MockView>);

        impl WithModifier for $name {
            fn modifier(self, modifier: Modifier) -> Self {
                Self(self.0.modifier(modifier))
            }
        }

        impl Component for $name {
            fn setup(self: Box<Self>, ctx: &mut SetupContext) {
                self.0.setup_in_component(ctx);
            }
        }
    };
}

mock_view_type!(MockLabel);

impl Label for MockLabel {
    fn new(text: impl Signal<Value = String> + 'static) -> Self {
        Self(
            NativeView::from_parts(
                |_| MockView::new(MockKind::Label),
                |v| v,
                move |v, _| v.borrow_mut().text = text.read(),
                Modifier::default(),
                &VIEW_REGISTRY_KEY,
            )
            .bind_theme_default("color", |view, ctx, theme| {
                ctx.create_effect(move |_, _| {
                    view.borrow_mut().color = Some(theme.read().colors.text_primary);
                });
            })
            .bind_theme_default("font_size", |view, ctx, theme| {
                ctx.create_effect(move |_, prev: Option<f64>| {
                    let size = theme.read().typography.body.font_size;
                    if prev != Some(size) {
                        let mut node = view.borrow_mut();
                        node.font_size = Some(size);
                        node.layout_invalidations += 1;
                    }
                    size
                });
            })
            .bind_theme_default("font_weight", |view, ctx, theme| {
                ctx.create_effect(move |_, prev: Option<FontWeight>| {
                    let weight = theme.read().typography.body.font_weight;
                    if prev != Some(weight) {
                        let mut node = view.borrow_mut();
                        node.font_weight = Some(weight);
                        node.layout_invalidations += 1;
                    }
                    weight
                });
            }),
        )
    }

    fn color(self, color: impl Signal<Value = Color> + 'static) -> Self {
        Self(self.0.bind_keyed("color", move |view, ctx| {
            ctx.create_effect(move |_, _| {
                view.borrow_mut().color = Some(color.read());
            });
        }))
    }

    fn max_lines(self, lines: impl Signal<Value = Option<usize>> + 'static) -> Self {
        Self(self.0.bind_setup(move |_, ctx| {
            ctx.create_effect(move |_, _| {
                let _ = lines.read();
            });
        }))
    }

    fn font_size(self, size: impl Signal<Value = f64> + 'static) -> Self {
        Self(self.0.bind_keyed("font_size", move |view, ctx| {
            ctx.create_effect(move |_, prev: Option<f64>| {
                let next = size.read();
                if prev != Some(next) {
                    let mut node = view.borrow_mut();
                    node.font_size = Some(next);
                    node.layout_invalidations += 1;
                }
                next
            });
        }))
    }

    fn font_weight(self, weight: impl Signal<Value = FontWeight> + 'static) -> Self {
        Self(self.0.bind_keyed("font_weight", move |view, ctx| {
            ctx.create_effect(move |_, prev: Option<FontWeight>| {
                let next = weight.read();
                if prev != Some(next) {
                    let mut node = view.borrow_mut();
                    node.font_weight = Some(next);
                    node.layout_invalidations += 1;
                }
                next
            });
        }))
    }

    fn alignment(self, alignment: impl Signal<Value = TextAlignment> + 'static) -> Self {
        Self(self.0.bind_setup(move |_, ctx| {
            ctx.create_effect(move |_, _| {
                let _ = alignment.read();
            });
        }))
    }
}

pub struct MockButton {
    view: NativeView<MockView, MockView>,
    role: ButtonRole,
    accent: Option<Box<dyn Signal<Value = Color>>>,
}

impl WithModifier for MockButton {
    fn modifier(mut self, modifier: Modifier) -> Self {
        self.view = self.view.modifier(modifier);
        self
    }
}

impl Component for MockButton {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        let Self { view, role, accent } = *self;
        let view = view.setup_in_component(ctx);
        view.borrow_mut().button_role = role;
        if role == ButtonRole::Primary {
            if let Some(accent) = accent {
                let view = view.clone();
                ctx.create_effect(move |_, _| {
                    view.borrow_mut().button_accent = Some(accent.read());
                });
            } else if let Some(theme) = crate::widgets::use_theme(ctx) {
                let view = view.clone();
                ctx.create_effect(move |_, _| {
                    view.borrow_mut().button_accent = Some(theme.read().colors.accent);
                });
            }
        }
    }
}

impl Button for MockButton {
    fn new(title: impl Signal<Value = String> + 'static, on_click: impl Fn() + 'static) -> Self {
        let on_click: Rc<dyn Fn()> = Rc::new(on_click);
        Self {
            view: NativeView::from_parts(
                move |_| {
                    let view = MockView::new(MockKind::Button);
                    view.borrow_mut().on_press = Some(on_click);
                    view
                },
                |v| v,
                move |v, _| v.borrow_mut().text = title.read(),
                Modifier::default(),
                &VIEW_REGISTRY_KEY,
            ),
            role: ButtonRole::Default,
            accent: None,
        }
    }

    fn enabled(mut self, value: impl Signal<Value = bool> + 'static) -> Self {
        self.view = self.view.bind_setup(move |view, ctx| {
            ctx.create_effect(move |_, _| {
                view.borrow_mut().enabled = value.read();
            });
        });
        self
    }

    fn role(mut self, role: ButtonRole) -> Self {
        self.role = role;
        self
    }

    fn accent(mut self, color: impl Signal<Value = Color> + 'static) -> Self {
        self.accent = Some(Box::new(color));
        self
    }
}

pub type MockPressable = NativePressable<MockView, MockView>;

impl Pressable for MockPressable {
    fn new<C: Component + 'static>(
        content: impl FnOnce(&mut SetupContext) -> C + 'static,
        on_press: impl Fn() + 'static,
    ) -> Self {
        let on_press: Rc<dyn Fn()> = Rc::new(on_press);
        NativePressable::from_view(NativeView::from_parts(
            move |ctx| {
                let view = MockView::new(MockKind::Pressable);
                view.borrow_mut().on_press = Some(on_press);
                let host = HostedView::new(
                    &ctx.scope(),
                    ctx.component_id(),
                    &VIEW_REGISTRY_KEY,
                    |ctx| {
                        let c = content(ctx);
                        ctx.boxed_child(row_content::<MockFlex>(Box::new(c)));
                    },
                );
                if let Some(child) = host.view() {
                    view.insert_child(&ctx.scope(), ctx.component_id(), child);
                }
                ctx.on_cleanup(move || drop(host));
                view
            },
            |v| v,
            |_, _| {},
            Modifier::default(),
            &VIEW_REGISTRY_KEY,
        ))
    }
}

pub type MockDivider = NativeDivider<MockView, MockView>;

impl Divider for MockDivider {
    fn new(orientation: DividerOrientation) -> Self {
        NativeDivider::from_view(
            NativeView::from_parts(
                |_| MockView::new(MockKind::Divider),
                |v| v,
                |_, _| {},
                Modifier::default(),
                &VIEW_REGISTRY_KEY,
            ),
            orientation,
        )
    }
}

mock_view_type!(MockImage);

impl Image for MockImage {
    type NativeHandle = Vec<u8>;

    fn new<S: Into<String>>(
        image: impl Signal<Value = Self::NativeHandle> + 'static,
        desc: Option<impl Signal<Value = S> + 'static>,
    ) -> Self {
        let view = NativeView::from_parts(
            |_| MockView::new(MockKind::Image),
            |v| v,
            move |_, _| {
                let _ = image.read();
            },
            Modifier::default(),
            &VIEW_REGISTRY_KEY,
        );
        Self(if let Some(desc) = desc {
            view.bind_setup(move |view, ctx| {
                ctx.create_effect(move |_, _| {
                    view.borrow_mut().detail = desc.read().into();
                });
            })
        } else {
            view
        })
    }

    fn vector<S: Into<String>>(
        asset: impl Signal<Value = VectorAsset> + 'static,
        desc: Option<impl Signal<Value = S> + 'static>,
    ) -> Self {
        let view = NativeView::from_parts(
            |_| MockView::new(MockKind::Image),
            |v| v,
            |_, _| {},
            Modifier::default(),
            &VIEW_REGISTRY_KEY,
        )
        .bind_setup(move |view, ctx| {
            ctx.create_effect(move |_, _| {
                let value = asset.read();
                let mut node = view.borrow_mut();
                node.vector_asset = Some(value);
                node.layout_invalidations += 1;
            });
        });
        Self(if let Some(desc) = desc {
            view.bind_setup(move |view, ctx| {
                ctx.create_effect(move |_, _| {
                    view.borrow_mut().detail = desc.read().into();
                });
            })
        } else {
            view
        })
    }

    fn content_fit(self, fit: impl Signal<Value = ContentFit> + 'static) -> Self {
        Self(self.0.bind_setup(move |view, ctx| {
            ctx.create_effect(move |_, _| {
                view.borrow_mut().content_fit = Some(fit.read());
            });
        }))
    }

    fn tint(self, color: impl Signal<Value = Option<Color>> + 'static) -> Self {
        Self(self.0.bind_setup(move |view, ctx| {
            ctx.create_effect(move |_, _| {
                view.borrow_mut().tint = color.read();
            });
        }))
    }
}

mock_view_type!(MockProgressIndicator);

impl ProgressIndicator for MockProgressIndicator {
    fn new_bar(value: impl Signal<Value = usize> + 'static) -> Self {
        Self(NativeView::from_parts(
            |_| MockView::new(MockKind::ProgressIndicator),
            |v| v,
            move |v, _| v.borrow_mut().progress = Some(value.read()),
            Modifier::default(),
            &VIEW_REGISTRY_KEY,
        ))
    }

    fn new_spinner() -> Self {
        Self(NativeView::from_parts(
            |_| MockView::new(MockKind::ProgressIndicator),
            |v| v,
            |_, _| {},
            Modifier::default(),
            &VIEW_REGISTRY_KEY,
        ))
    }
}

mock_view_type!(MockTextInput);

impl TextInput for MockTextInput {
    fn new(editor: TextEditor) -> Self {
        Self(
            NativeView::from_parts(
                move |_| {
                    let view = MockView::new(MockKind::TextInput);
                    view.borrow_mut().editor = Some(editor);
                    view
                },
                |v| v,
                |_, _| {},
                Modifier::default(),
                &VIEW_REGISTRY_KEY,
            )
            .bind_theme_default("color", |view, ctx, theme| {
                ctx.create_effect(move |_, _| {
                    view.borrow_mut().color = Some(theme.read().colors.text_primary);
                });
            })
            .bind_theme_default("placeholder_color", |view, ctx, theme| {
                ctx.create_effect(move |_, _| {
                    view.borrow_mut().placeholder_color = Some(theme.read().colors.text_secondary);
                });
            }),
        )
    }

    fn font_size(self, size: impl Signal<Value = f64> + 'static) -> Self {
        Self(self.0.bind_setup(move |view, ctx| {
            ctx.create_effect(move |_, _| {
                view.borrow_mut().font_size = Some(size.read());
            });
        }))
    }

    fn color(self, color: impl Signal<Value = Color> + 'static) -> Self {
        Self(self.0.bind_keyed("color", move |view, ctx| {
            ctx.create_effect(move |_, _| {
                view.borrow_mut().color = Some(color.read());
            });
        }))
    }

    fn placeholder_color(self, color: impl Signal<Value = Color> + 'static) -> Self {
        Self(self.0.bind_keyed("placeholder_color", move |view, ctx| {
            ctx.create_effect(move |_, _| {
                view.borrow_mut().placeholder_color = Some(color.read());
            });
        }))
    }

    fn placeholder(self, placeholder: impl Signal<Value = String> + 'static) -> Self {
        Self(self.0.bind_setup(move |view, ctx| {
            ctx.create_effect(move |_, _| {
                view.borrow_mut().detail = placeholder.read();
            });
        }))
    }

    fn focus(self, _focus: FocusHandle) -> Self {
        self
    }

    fn enabled(self, enabled: impl Signal<Value = bool> + 'static) -> Self {
        Self(self.0.bind_setup(move |view, ctx| {
            ctx.create_effect(move |_, _| {
                view.borrow_mut().enabled = enabled.read();
            });
        }))
    }

    fn read_only(self, read_only: impl Signal<Value = bool> + 'static) -> Self {
        Self(self.0.bind_setup(move |view, ctx| {
            ctx.create_effect(move |_, _| {
                view.borrow_mut().read_only = read_only.read();
            });
        }))
    }

    fn single_line(self, _single_line: bool) -> Self {
        self
    }

    fn return_key(self, _key: ReturnKey, on_submit: impl Fn() + 'static) -> Self {
        let on_submit: Rc<dyn Fn()> = Rc::new(on_submit);
        Self(self.0.bind_setup(move |view, _| {
            view.borrow_mut().on_submit = Some(on_submit);
        }))
    }
}

mock_view_type!(MockSecureInput);

impl SecureInput for MockSecureInput {
    fn new(editor: TextEditor) -> Self {
        Self(NativeView::from_parts(
            move |_| {
                let view = MockView::new(MockKind::SecureInput);
                view.borrow_mut().editor = Some(editor);
                view
            },
            |v| v,
            |_, _| {},
            Modifier::default(),
            &VIEW_REGISTRY_KEY,
        ))
    }

    fn placeholder(self, placeholder: impl Signal<Value = String> + 'static) -> Self {
        Self(self.0.bind_setup(move |view, ctx| {
            ctx.create_effect(move |_, _| {
                view.borrow_mut().detail = placeholder.read();
            });
        }))
    }
}

mock_view_type!(MockSlider);

impl Slider for MockSlider {
    fn new(
        value: impl Signal<Value = usize> + 'static,
        range: impl Signal<Value = Range<usize>> + 'static,
        on_change: impl Fn(usize) + 'static,
    ) -> Self {
        let on_change: Rc<dyn Fn(usize)> = Rc::new(on_change);
        Self(NativeView::from_parts(
            move |_| {
                let view = MockView::new(MockKind::Slider);
                view.borrow_mut().on_slide = Some(on_change);
                view
            },
            |v| v,
            move |v, _| {
                let _ = range.read();
                v.borrow_mut().slider_value = Some(value.read());
            },
            Modifier::default(),
            &VIEW_REGISTRY_KEY,
        ))
    }
}

mock_view_type!(MockToggle);

impl Toggle for MockToggle {
    fn new(
        checked: impl Signal<Value = bool> + 'static,
        on_change: impl Fn(bool) + 'static,
    ) -> Self {
        let on_change: Rc<dyn Fn(bool)> = Rc::new(on_change);
        Self(NativeView::from_parts(
            move |_| {
                let view = MockView::new(MockKind::Toggle);
                view.borrow_mut().on_toggle = Some(on_change);
                view
            },
            |v| v,
            move |v, _| v.borrow_mut().checked = Some(checked.read()),
            Modifier::default(),
            &VIEW_REGISTRY_KEY,
        ))
    }

    fn enabled(self, enabled: impl Signal<Value = bool> + 'static) -> Self {
        Self(self.0.bind_setup(move |view, ctx| {
            ctx.create_effect(move |_, _| {
                view.borrow_mut().enabled = enabled.read();
            });
        }))
    }
}

mock_view_type!(MockPicker);

impl Picker for MockPicker {
    fn new(
        options: impl Signal<Value = Vec<String>> + 'static,
        selected: impl Signal<Value = Option<usize>> + 'static,
        on_select: impl Fn(usize) + 'static,
    ) -> Self {
        let on_select: Rc<dyn Fn(usize)> = Rc::new(on_select);
        Self(NativeView::from_parts(
            move |_| {
                let view = MockView::new(MockKind::Picker);
                view.borrow_mut().on_select = Some(on_select);
                view
            },
            |v| v,
            move |v, _| {
                let mut node = v.borrow_mut();
                node.options = options.read();
                node.selected = selected.read();
            },
            Modifier::default(),
            &VIEW_REGISTRY_KEY,
        ))
    }
}

pub struct MockScrollView {
    content: Box<dyn FnOnce(&mut SetupContext) -> BoxedComponent>,
    modifier: Modifier,
}

impl WithModifier for MockScrollView {
    fn modifier(mut self, modifier: Modifier) -> Self {
        self.modifier = modifier;
        self
    }
}

impl ScrollView for MockScrollView {
    fn new<C: Component + 'static>(
        _direction: ScrollDirection,
        content: impl FnOnce(&mut SetupContext) -> C + 'static,
    ) -> Self {
        Self {
            content: Box::new(move |ctx| Box::new(content(ctx))),
            modifier: Modifier::default(),
        }
    }
}

impl Component for MockScrollView {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        let Self { content, modifier } = *self;
        NativeView::from_parts(
            move |ctx| {
                let view = MockView::new(MockKind::ScrollView);
                let host = HostedView::new(
                    &ctx.scope(),
                    ctx.component_id(),
                    &VIEW_REGISTRY_KEY,
                    |ctx| {
                        let c = content(ctx);
                        ctx.boxed_child(row_content::<MockFlex>(c));
                    },
                );
                if let Some(child) = host.view() {
                    view.insert_child(&ctx.scope(), ctx.component_id(), child);
                }
                ctx.on_cleanup(move || drop(host));
                view
            },
            |v| v,
            |_, _| {},
            modifier,
            &VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);
    }
}

pub struct MockStack {
    children: Vec<BoxedComponent>,
    modifier: Modifier,
}

impl WithModifier for MockStack {
    fn modifier(mut self, modifier: Modifier) -> Self {
        self.modifier = modifier;
        self
    }
}

impl Stack for MockStack {
    fn new() -> Self {
        Self {
            children: Vec::new(),
            modifier: Modifier::default(),
        }
    }

    fn alignment(self, _alignment: impl Signal<Value = Alignment> + 'static) -> Self {
        self
    }

    fn child(mut self, child: impl Component + 'static) -> Self {
        self.children.push(Box::new(child));
        self
    }

    fn surface_style(self, _style: impl Signal<Value = SurfaceStyle> + 'static) -> Self {
        self
    }
}

impl Component for MockStack {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        let Self { children, modifier } = *self;
        let view = NativeView::from_parts(
            |_| MockView::new(MockKind::Stack),
            |v| v,
            |_, _| {},
            modifier,
            &VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);
        let registry: Rc<dyn NativeViewRegistry<MockView>> = Rc::new(MockRegistry {
            scope: ctx.scope(),
            parent: view,
        });
        for child in children {
            let registry = registry.clone();
            ctx.child(move |child_ctx: &mut SetupContext| {
                child_ctx.set_static_context(&VIEW_REGISTRY_KEY, registry);
                child_ctx.boxed_child(child);
            });
        }
    }
}

pub type MockFlex = CommonFlex<MockView>;

impl Component for MockFlex {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        let Self {
            props,
            children,
            modifier,
            ..
        } = *self;
        let view = NativeView::from_parts(
            |_| MockView::new(MockKind::Flex),
            |v| v,
            move |_, _| {
                let _ = props.read();
            },
            modifier,
            &VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);
        let registry: Rc<dyn NativeViewRegistry<MockView>> = Rc::new(MockRegistry {
            scope: ctx.scope(),
            parent: view,
        });
        for child in children {
            let registry = registry.clone();
            ctx.child(move |child_ctx: &mut SetupContext| {
                child_ctx.set_static_context(&VIEW_REGISTRY_KEY, registry);
                child_ctx.boxed_child(child);
            });
        }
    }
}

pub type MockWindow = CommonWindow<MockView>;

impl Component for MockWindow {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        let Self {
            title,
            child,
            on_close_request,
            ..
        } = *self;
        let view = NativeView::from_parts(
            move |_| {
                let view = MockView::new(MockKind::Window);
                view.borrow_mut().on_close_request = on_close_request;
                view
            },
            |v| v,
            move |v, _| v.borrow_mut().text = title.read(),
            Modifier::default(),
            &VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);
        let registry: Rc<dyn NativeViewRegistry<MockView>> = Rc::new(MockRegistry {
            scope: ctx.scope(),
            parent: view,
        });
        ctx.set_static_context(&VIEW_REGISTRY_KEY, registry);
        ctx.boxed_child(child);
    }
}

pub struct MockList {
    mount: Box<dyn FnOnce(&mut SetupContext, MockView)>,
    modifier: Modifier,
}

impl WithModifier for MockList {
    fn modifier(mut self, modifier: Modifier) -> Self {
        self.modifier = modifier;
        self
    }
}

impl List for MockList {
    fn new_with_comparator<L, I, C, Comp>(
        list_data: impl Signal<Value = L> + 'static,
        component_factory: impl FnMut(ReadStoredSignal<I>) -> C + 'static,
        _list_comparator: Comp,
    ) -> Self
    where
        L: ListData<I> + 'static,
        C: Component + 'static,
        I: Clone + 'static,
        Comp: ListComparator<I> + 'static,
    {
        let factory = row_factory(component_factory);
        Self {
            mount: Box::new(move |ctx, container| {
                let parent = ctx.component_id();
                let mut rows: Vec<ListRow<MockView, I>> = Vec::new();
                ctx.create_effect(move |scope, _| {
                    let items = ListItems::new(list_data.read());
                    rows.clear();
                    container.borrow_mut().children.clear();
                    for idx in 0..items.count() {
                        if let Some(item) = items.get(idx) {
                            let row = ListRow::new(
                                scope,
                                parent,
                                &VIEW_REGISTRY_KEY,
                                item.clone(),
                                |sig| (factory.borrow_mut())(sig),
                            );
                            if let Some(view) = row.view() {
                                container.borrow_mut().children.push((parent, view));
                            }
                            rows.push(row);
                        }
                    }
                });
            }),
            modifier: Modifier::default(),
        }
    }

    fn orientation(self, _orientation: ListOrientation) -> Self {
        self
    }

    fn state(self, _state: ListState) -> Self {
        self
    }
}

impl Component for MockList {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        let Self { mount, modifier } = *self;
        let view = NativeView::from_parts(
            |_| MockView::new(MockKind::List),
            |v| v,
            |_, _| {},
            modifier,
            &VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);
        mount(ctx, view);
    }
}

impl NavigationPlatform for MockPlatform {
    fn mount_navigation<R: 'static>(ctx: &mut SetupContext, navigation: NavigationStack<Self, R>) {
        let modifier = navigation.view_modifier();
        NativeView::from_parts(
            move |ctx| {
                let container = MockView::new(MockKind::NavigationStack);
                let parent = ctx.component_id();
                bind_routes(
                    ctx,
                    navigation,
                    |ctx, content| {
                        ctx.boxed_child(content);
                    },
                    {
                        let container = container.clone();
                        move |_, view| {
                            view.borrow_mut().visible = false;
                            container.borrow_mut().children.push((parent, view.clone()));
                            view
                        }
                    },
                    {
                        let container = container.clone();
                        move |pages, removed| {
                            for (_, view) in removed {
                                container.remove_child(parent, view);
                            }
                            let visible = pages.len().saturating_sub(1);
                            for (index, (_, view)) in pages.iter().enumerate() {
                                view.borrow_mut().visible = index == visible;
                            }
                        }
                    },
                );
                container
            },
            |v| v,
            |_, _| {},
            modifier,
            &VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);
    }
}

impl TabPlatform for MockPlatform {
    fn mount_tabs(ctx: &mut SetupContext, tabs: TabView<Self>) {
        let modifier = tabs.view_modifier();
        NativeView::from_parts(
            move |ctx| {
                let container = MockView::new(MockKind::TabView);
                let selected = tabs.selected.clone();
                container.borrow_mut().on_select = Some(Rc::new(move |index| {
                    selected.update_if_changes(index);
                }));
                let pages: Rc<RefCell<Vec<MockView>>> = Rc::new(RefCell::new(Vec::new()));
                let parent = ctx.component_id();
                bind_tabs(
                    ctx,
                    tabs,
                    |ctx, content| {
                        ctx.boxed_child(content);
                    },
                    {
                        let container = container.clone();
                        let pages = pages.clone();
                        move |title, view| {
                            view.borrow_mut().visible = false;
                            container.borrow_mut().options.push(title);
                            container.borrow_mut().children.push((parent, view.clone()));
                            pages.borrow_mut().push(view);
                        }
                    },
                    {
                        let container = container.clone();
                        move |index| {
                            container.borrow_mut().selected = Some(index);
                            for (i, page) in pages.borrow().iter().enumerate() {
                                page.borrow_mut().visible = i == index;
                            }
                        }
                    },
                );
                container
            },
            |v| v,
            |_, _| {},
            modifier,
            &VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);
    }
}

impl AlertPlatform for MockPlatform {
    fn mount_alert(ctx: &mut SetupContext, alert: Alert<Self>) {
        let Some(overlay_root) = ctx.use_context(&OVERLAY_ROOT_KEY).map(|s| s.read()) else {
            return;
        };
        let component = ctx.component_id();
        let open = alert.open.clone();
        let actions = alert.resolved_actions();
        let title = alert.title;
        let message = alert.message;
        let node = MockView::new(MockKind::Alert);
        node.borrow_mut().visible = false;
        node.borrow_mut().alert_actions = actions;
        node.borrow_mut().alert_open = Some(open.clone());
        overlay_root
            .borrow_mut()
            .children
            .push((component, node.clone()));

        ctx.on_cleanup({
            let overlay_root = overlay_root.clone();
            let node = node.clone();
            move || overlay_root.remove_child(component, &node)
        });

        ctx.create_effect(move |_, _| {
            let is_open = open.read();
            let mut n = node.borrow_mut();
            n.visible = is_open;
            if is_open {
                n.text = title.read();
                n.detail = message.read();
            }
        });
    }
}

impl SheetPlatform for MockPlatform {
    fn mount_sheet(ctx: &mut SetupContext, sheet: Sheet<Self>) {
        let Some(overlay_root) = ctx.use_context(&OVERLAY_ROOT_KEY).map(|s| s.read()) else {
            return;
        };
        let component = ctx.component_id();
        let overlay_present = overlay_root.clone();
        bind_sheet(
            ctx,
            sheet,
            move |view, on_native_dismiss| {
                let sheet_node = MockView::new(MockKind::Sheet);
                sheet_node.borrow_mut().dismiss_sheet = Some(on_native_dismiss);
                sheet_node.borrow_mut().children.push((component, view));
                overlay_present
                    .borrow_mut()
                    .children
                    .push((component, sheet_node.clone()));
                sheet_node
            },
            move |sheet_node| {
                overlay_root.remove_child(component, &sheet_node);
            },
        );
    }
}

impl ContextMenuPlatform for MockPlatform {
    fn mount_context_menu(ctx: &mut SetupContext, menu: ContextMenu<Self>) {
        let modifier = menu.view_modifier();
        let items = menu.items;
        let child = menu.child;
        NativeView::from_parts(
            move |ctx| {
                let view = MockView::new(MockKind::ContextMenu);
                view.borrow_mut().menu_items = items;
                let host = HostedView::new(
                    &ctx.scope(),
                    ctx.component_id(),
                    &VIEW_REGISTRY_KEY,
                    |ctx| {
                        ctx.boxed_child(row_content::<MockFlex>(child));
                    },
                );
                if let Some(child_view) = host.view() {
                    view.insert_child(&ctx.scope(), ctx.component_id(), child_view);
                }
                ctx.on_cleanup(move || drop(host));
                view
            },
            |v| v,
            |_, _| {},
            modifier,
            &VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);
    }
}

/// Drives a reactive component tree mounted on [`MockPlatform`] synchronously
/// for unit tests.
pub struct TestHarness {
    scope: ReactiveScope,
    root_component: ComponentId,
    root_view: MockView,
    color_scheme: StoredSignal<ColorScheme>,
    locale: StoredSignal<String>,
    layout_direction: StoredSignal<LayoutDirection>,
    lifecycle: StoredSignal<AppLifecycle>,
}

impl TestHarness {
    pub fn new(setup: impl FnOnce(&mut SetupContext)) -> Self {
        let scope = ReactiveScope::new();
        let root_view = MockView::new(MockKind::Root);
        let root_ctx = SetupContext::new_root(&scope);
        let root_component = root_ctx.component_id();

        let color_scheme = root_ctx.provide_context(&COLOR_SCHEME, ColorScheme::Light);
        let locale = root_ctx.provide_context(&LOCALE, "en-US".to_string());
        let layout_direction = root_ctx.provide_context(&LAYOUT_DIRECTION, LayoutDirection::Ltr);
        let lifecycle = root_ctx.provide_context(&APP_LIFECYCLE, AppLifecycle::Active);
        root_ctx.provide_context(&WINDOW_INSETS, WindowInsets::default());
        root_ctx.set_static_context(&CONTENT_INSETS, WindowInsets::default());
        root_ctx.set_static_context(&OVERLAY_ROOT_KEY, root_view.clone());
        root_ctx.set_static_context(
            &VIEW_REGISTRY_KEY,
            Rc::new(MockRegistry {
                scope: scope.clone(),
                parent: root_view.clone(),
            }) as Rc<dyn NativeViewRegistry<MockView>>,
        );

        let mut child_ctx = root_ctx;
        setup(&mut child_ctx);

        let harness = Self {
            scope,
            root_component,
            root_view,
            color_scheme,
            locale,
            layout_direction,
            lifecycle,
        };
        harness.tick();
        harness
    }

    /// Runs the reactive tick loop synchronously.
    pub fn tick(&self) {
        self.scope.tick(&mut Context::from_waker(Waker::noop()));
    }

    pub fn root(&self) -> MockView {
        self.root_view.clone()
    }

    /// Returns the text of every visible [`Label`] in tree order.
    pub fn find_label_text(&self) -> Vec<String> {
        let mut out = Vec::new();
        self.root_view.visit_visible(&mut |view| {
            let node = view.borrow();
            if node.kind == MockKind::Label {
                out.push(node.text.clone());
            }
        });
        out
    }

    pub fn has_label(&self, text: &str) -> bool {
        self.find_label_text().iter().any(|t| t == text)
    }

    /// Finds the first visible enabled [`Button`] with `title`, invokes its
    /// callback, and ticks.
    pub fn tap_button(&self, title: &str) -> bool {
        let mut callback = None;
        self.root_view.visit_visible(&mut |view| {
            if callback.is_some() {
                return;
            }
            let node = view.borrow();
            if node.kind == MockKind::Button && node.enabled && node.text == title {
                callback = node.on_press.clone();
            }
        });
        if let Some(cb) = callback {
            cb();
            self.tick();
            true
        } else {
            false
        }
    }

    /// Finds the first visible [`Pressable`] containing a label matching
    /// `label_text`, invokes its callback, and ticks.
    pub fn tap_pressable(&self, label_text: &str) -> bool {
        let mut callback = None;
        self.root_view.visit_visible(&mut |view| {
            if callback.is_some() {
                return;
            }
            let node = view.borrow();
            if node.kind == MockKind::Pressable {
                let mut found = false;
                view.visit_visible(&mut |desc| {
                    let d = desc.borrow();
                    if d.kind == MockKind::Label && d.text == label_text {
                        found = true;
                    }
                });
                if found {
                    callback = node.on_press.clone();
                }
            }
        });
        if let Some(cb) = callback {
            cb();
            self.tick();
            true
        } else {
            false
        }
    }

    /// Inserts `text` at the current selection of the first visible enabled,
    /// writable [`TextInput`] or [`SecureInput`] via its [`TextEditor`].
    pub fn type_text(&self, text: &str) -> bool {
        let mut editor = None;
        self.root_view.visit_visible(&mut |view| {
            if editor.is_some() {
                return;
            }
            let node = view.borrow();
            if matches!(node.kind, MockKind::TextInput | MockKind::SecureInput)
                && node.enabled
                && !node.read_only
            {
                editor = node.editor.clone();
            }
        });
        if let Some(editor) = editor {
            let sel = editor.with_state(|s| s.selection);
            editor.propose_edit(
                Edit::new(sel.range(), text),
                crate::widgets::EditOrigin::User,
            );
            self.tick();
            true
        } else {
            false
        }
    }

    /// Toggles the first visible enabled [`Toggle`] to `on` and ticks.
    pub fn set_toggle(&self, on: bool) -> bool {
        let mut callback = None;
        self.root_view.visit_visible(&mut |view| {
            if callback.is_some() {
                return;
            }
            let node = view.borrow();
            if node.kind == MockKind::Toggle && node.enabled {
                callback = node.on_toggle.clone();
            }
        });
        if let Some(cb) = callback {
            cb(on);
            self.tick();
            true
        } else {
            false
        }
    }

    /// Selects tab `index` on the first visible [`TabView`] and ticks.
    pub fn select_tab(&self, index: usize) -> bool {
        let mut callback = None;
        self.root_view.visit_visible(&mut |view| {
            if callback.is_some() {
                return;
            }
            let node = view.borrow();
            if node.kind == MockKind::TabView {
                callback = node.on_select.clone();
            }
        });
        if let Some(cb) = callback {
            cb(index);
            self.tick();
            true
        } else {
            false
        }
    }

    /// Selects option `index` on the first visible [`Picker`] and ticks.
    pub fn select_picker(&self, index: usize) -> bool {
        let mut callback = None;
        self.root_view.visit_visible(&mut |view| {
            if callback.is_some() {
                return;
            }
            let node = view.borrow();
            if node.kind == MockKind::Picker {
                callback = node.on_select.clone();
            }
        });
        if let Some(cb) = callback {
            cb(index);
            self.tick();
            true
        } else {
            false
        }
    }

    /// Presses an action button on the currently open [`Alert`] and ticks.
    pub fn press_alert_action(&self, title: &str) -> bool {
        let mut found: Option<(StoredSignal<bool>, Rc<dyn Fn()>)> = None;
        self.root_view.visit_visible(&mut |view| {
            if found.is_some() {
                return;
            }
            let node = view.borrow();
            if node.kind == MockKind::Alert
                && let Some(open) = &node.alert_open
                && let Some(action) = node.alert_actions.iter().find(|a| a.title == title)
            {
                found = Some((open.clone(), action.on_press.clone()));
            }
        });
        if let Some((open, on_press)) = found {
            open.update_if_changes(false);
            on_press();
            self.tick();
            true
        } else {
            false
        }
    }

    /// Simulates a user-initiated dismissal of the currently open [`Sheet`].
    pub fn dismiss_sheet(&self) -> bool {
        let mut dismiss = None;
        self.root_view.visit_visible(&mut |view| {
            if dismiss.is_some() {
                return;
            }
            let node = view.borrow();
            if node.kind == MockKind::Sheet {
                dismiss = node.dismiss_sheet.clone();
            }
        });
        if let Some(dismiss) = dismiss {
            dismiss();
            self.tick();
            true
        } else {
            false
        }
    }

    /// Triggers an item from the first visible [`ContextMenu`] matching `title`.
    pub fn trigger_menu_item(&self, title: &str) -> bool {
        let mut callback = None;
        self.root_view.visit_visible(&mut |view| {
            if callback.is_some() {
                return;
            }
            let node = view.borrow();
            if node.kind == MockKind::ContextMenu
                && let Some(item) = node.menu_items.iter().find(|i| i.title == title)
            {
                callback = Some(item.on_press.clone());
            }
        });
        if let Some(cb) = callback {
            cb();
            self.tick();
            true
        } else {
            false
        }
    }

    /// Invokes the first visible [`Window`]'s `on_close_request` handler and
    /// returns whether the close was allowed (defaults to `true`).
    pub fn request_window_close(&self) -> bool {
        let mut handler = None;
        self.root_view.visit_visible(&mut |view| {
            if handler.is_some() {
                return;
            }
            let node = view.borrow();
            if node.kind == MockKind::Window {
                handler = node.on_close_request.clone();
            }
        });
        let allowed = handler.map_or(true, |h| h());
        self.tick();
        allowed
    }

    /// Returns the first visible node's [`Accessibility`] metadata whose label
    /// matches `label`.
    pub fn find_accessibility_label(&self, label: &str) -> Option<Accessibility> {
        let mut found = None;
        self.root_view.visit_visible(&mut |view| {
            if found.is_some() {
                return;
            }
            let node = view.borrow();
            if let Some(a11y) = &node.accessibility
                && a11y.label.as_deref() == Some(label)
            {
                found = Some(a11y.clone());
            }
        });
        found
    }

    pub fn set_color_scheme(&self, scheme: ColorScheme) {
        self.color_scheme.update_if_changes(scheme);
        self.tick();
    }

    pub fn set_locale(&self, locale: impl Into<String>) {
        self.locale.update_if_changes(locale.into());
        self.tick();
    }

    pub fn set_layout_direction(&self, direction: LayoutDirection) {
        self.layout_direction.update_if_changes(direction);
        self.tick();
    }

    pub fn set_lifecycle(&self, state: AppLifecycle) {
        self.lifecycle.update_if_changes(state);
        self.tick();
    }

    pub fn dispose(self) {
        self.scope.dispose_component(self.root_component);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widgets::{
        AccessibilityRole, AlertActionRole, CommonModifiers, Flex, FlexDirection, FlexProps,
        MenuItemRole, NavStack, Window,
    };
    use reactive_core::IntoSignal;
    use std::cell::Cell;

    fn col() -> MockFlex {
        MockFlex::new(
            FlexProps {
                direction: FlexDirection::Column,
                ..Default::default()
            }
            .into_signal(),
        )
    }

    #[test]
    fn counter_button_and_text_input_work_headlessly() {
        let harness = TestHarness::new(|ctx| {
            let count = ctx.create_signal(0usize);
            let editor = TextEditor::new(ctx, "hi");
            ctx.child(
                col()
                    .with_child({
                        let count = count.clone();
                        move |_| MockLabel::new(move || format!("Count: {}", count.read()))
                    })
                    .with_child(move |_| {
                        MockButton::new("Add", move || count.update(count.read() + 1))
                    })
                    .with_child({
                        let editor = editor.clone();
                        move |_| MockTextInput::new(editor)
                    })
                    .with_child(move |_| {
                        MockLabel::new(move || format!("Text: {}", editor.text().read()))
                    }),
            );
        });

        assert!(harness.has_label("Count: 0"));
        assert!(harness.has_label("Text: hi"));
        assert!(harness.tap_button("Add"));
        assert!(harness.has_label("Count: 1"));
        assert!(harness.type_text("!"));
        assert!(harness.has_label("Text: hi!"));
    }

    #[test]
    fn tab_view_retains_state_and_syncs_native_and_app_selection() {
        let disposed_tabs = Rc::new(Cell::new(0usize));
        let disposed_clone = disposed_tabs.clone();
        let harness = TestHarness::new(move |ctx| {
            let tab = ctx.create_signal(1usize); // Non-zero initial selection
            let d0 = disposed_clone.clone();
            let d1 = disposed_clone.clone();
            ctx.child(
                TabView::<MockPlatform>::new(tab.clone())
                    .tab("Browse", move |ctx| {
                        ctx.on_cleanup(move || d0.set(d0.get() + 1));
                        let count = ctx.create_signal(0usize);
                        col()
                            .with_child({
                                let count = count.clone();
                                move |_| MockLabel::new(move || format!("Browse {}", count.read()))
                            })
                            .with_child(move |_| {
                                MockButton::new("Inc Browse", move || {
                                    count.update(count.read() + 1)
                                })
                            })
                    })
                    .tab("Settings", move |ctx| {
                        ctx.on_cleanup(move || d1.set(d1.get() + 1));
                        let tab = tab.clone();
                        col()
                            .with_child(|_| MockLabel::new("Settings tab"))
                            .with_child(move |_| {
                                MockButton::new("Jump Browse", move || tab.update(0usize))
                            })
                    }),
            );
        });

        // Initial selection is tab 1.
        assert!(harness.has_label("Settings tab"));
        assert!(!harness.has_label("Browse 0"));

        // App-driven selection switches to tab 0.
        assert!(harness.tap_button("Jump Browse"));
        assert!(harness.has_label("Browse 0"));
        assert!(harness.tap_button("Inc Browse"));
        assert!(harness.has_label("Browse 1"));

        // Native selection switches to tab 1 and back to tab 0; Browse state is retained.
        assert!(harness.select_tab(1));
        assert!(harness.has_label("Settings tab"));
        assert!(harness.select_tab(0));
        assert!(harness.has_label("Browse 1"));
        assert_eq!(disposed_tabs.get(), 0);

        harness.dispose();
        assert_eq!(disposed_tabs.get(), 2);
    }

    #[test]
    fn navigation_stack_overlays_accessibility_and_close_request() {
        let close_allowed = Rc::new(Cell::new(false));
        let close_flag = close_allowed.clone();
        let harness = TestHarness::new(move |ctx| {
            let nav = NavStack::new(ctx, "home");
            let show_alert = ctx.create_signal(false);
            let show_sheet = ctx.create_signal(false);
            let status = ctx.create_signal(String::from("idle"));
            let dir = ctx.use_context(&LAYOUT_DIRECTION).unwrap();

            ctx.child(
                MockWindow::new(
                    "Test",
                    NavigationStack::<MockPlatform, &'static str>::new(nav.clone(), move |route| {
                        match *route {
                            "home" => {
                                let nav = nav.clone();
                                let show_alert = show_alert.clone();
                                let show_sheet = show_sheet.clone();
                                let status = status.clone();
                                let dir = dir.clone();
                                Box::new(move |ctx: &mut SetupContext| {
                                    let visits = ctx.create_signal(0usize);
                                    ctx.child(
                                        col()
                                            .with_child({
                                                let visits = visits.clone();
                                                move |_| {
                                                    MockLabel::new(move || {
                                                        format!("Home {}", visits.read())
                                                    })
                                                    .modifier(
                                                        Modifier::new().accessibility(
                                                            Accessibility::new()
                                                                .label("Home counter")
                                                                .role(AccessibilityRole::Header),
                                                        ),
                                                    )
                                                }
                                            })
                                            .with_child({
                                                let status = status.clone();
                                                move |_| {
                                                    MockLabel::new(move || {
                                                        format!("Status: {}", status.read())
                                                    })
                                                }
                                            })
                                            .with_child(move |_| {
                                                MockLabel::new(move || {
                                                    format!("Dir: {:?}", dir.read())
                                                })
                                            })
                                            .with_child(move |_| {
                                                MockButton::new("Bump", move || {
                                                    visits.update(visits.read() + 1)
                                                })
                                            })
                                            .with_child(move |_| {
                                                MockButton::new("Push", move || nav.push("detail"))
                                            })
                                            .with_child({
                                                let show_alert = show_alert.clone();
                                                move |_| {
                                                    MockButton::new("Alert", move || {
                                                        show_alert.update(true)
                                                    })
                                                }
                                            })
                                            .with_child({
                                                let show_sheet = show_sheet.clone();
                                                move |_| {
                                                    MockButton::new("Sheet", move || {
                                                        show_sheet.update(true)
                                                    })
                                                }
                                            })
                                            .with_child({
                                                let status = status.clone();
                                                move |_| {
                                                    ContextMenu::<MockPlatform>::new(
                                                        MockLabel::new("Card"),
                                                    )
                                                    .item_with_role(
                                                        "Archive",
                                                        MenuItemRole::Destructive,
                                                        move || {
                                                            status.update("archived".to_string())
                                                        },
                                                    )
                                                }
                                            })
                                            .with_child({
                                                let status = status.clone();
                                                move |_| {
                                                    Alert::<MockPlatform>::new(
                                                        show_alert.clone(),
                                                        "Delete?",
                                                        "Really?",
                                                    )
                                                    .action(
                                                        "Confirm",
                                                        AlertActionRole::Destructive,
                                                        move || {
                                                            status.update("confirmed".to_string())
                                                        },
                                                    )
                                                }
                                            })
                                            .with_child(move |_| {
                                                Sheet::<MockPlatform>::new(
                                                    show_sheet.clone(),
                                                    |_| MockLabel::new("Inside sheet"),
                                                )
                                            }),
                                    );
                                })
                            }
                            _ => {
                                let nav = nav.clone();
                                Box::new(move |ctx: &mut SetupContext| {
                                    ctx.child(
                                        col()
                                            .with_child(|_| MockLabel::new("Detail view"))
                                            .with_child(move |_| {
                                                MockButton::new("Pop", move || {
                                                    nav.pop();
                                                })
                                            }),
                                    );
                                })
                            }
                        }
                    }),
                    400.0,
                    300.0,
                )
                .on_close_request(move || close_flag.get()),
            );
        });

        // Accessibility metadata
        let a11y = harness.find_accessibility_label("Home counter").unwrap();
        assert_eq!(a11y.role, Some(AccessibilityRole::Header));

        // Layout direction reactivity
        assert!(harness.has_label("Dir: Ltr"));
        harness.set_layout_direction(LayoutDirection::Rtl);
        assert!(harness.has_label("Dir: Rtl"));

        // Navigation push & pop preserves home counter
        assert!(harness.tap_button("Bump"));
        assert!(harness.has_label("Home 1"));
        assert!(harness.tap_button("Push"));
        assert!(harness.has_label("Detail view"));
        assert!(!harness.has_label("Home 1"));
        assert!(harness.tap_button("Pop"));
        assert!(harness.has_label("Home 1"));

        // Alert
        assert!(harness.tap_button("Alert"));
        assert!(harness.press_alert_action("Confirm"));
        assert!(harness.has_label("Status: confirmed"));

        // Sheet open & native dismiss
        assert!(harness.tap_button("Sheet"));
        assert!(harness.has_label("Inside sheet"));
        assert!(harness.dismiss_sheet());
        assert!(!harness.has_label("Inside sheet"));

        // Context menu
        assert!(harness.trigger_menu_item("Archive"));
        assert!(harness.has_label("Status: archived"));

        // Window close request hook
        assert!(!harness.request_window_close());
        close_allowed.set(true);
        assert!(harness.request_window_close());
    }

    #[test]
    fn mock_image_vector_switching_tint_and_theme_integration() {
        use crate::widgets::{Theme, ThemeProvider, use_theme};

        const STAR: VectorAsset = VectorAsset {
            name: "reactive_icons_star",
            width: 24.0,
            height: 24.0,
            light_bytes: Some(b"<svg viewBox='0 0 24 24'/>"),
            dark_bytes: None,
            light_pdf_bytes: None,
            dark_pdf_bytes: None,
        };
        const STAR_FILLED: VectorAsset = VectorAsset {
            name: "reactive_icons_star_filled",
            width: 32.0,
            height: 32.0,
            light_bytes: Some(b"<svg viewBox='0 0 32 32'/>"),
            dark_bytes: None,
            light_pdf_bytes: None,
            dark_pdf_bytes: None,
        };

        let light_accent = Color::rgba(0.11, 0.42, 0.88, 1.0);
        let dark_accent = Color::rgba(0.35, 0.65, 1.0, 1.0);

        let harness = TestHarness::new(|ctx| {
            let starred = ctx.create_signal(false);
            let tinted = ctx.create_signal(true);
            let dark = ctx.create_signal(false);

            let dark_theme = dark.clone();
            ctx.child(ThemeProvider::new(
                move || {
                    let mut t = Theme::default();
                    t.colors.accent = if dark_theme.read() {
                        dark_accent
                    } else {
                        light_accent
                    };
                    t
                },
                move |ctx| {
                    let theme = use_theme(ctx).expect("theme");
                    let star_sig = starred.clone();
                    let star_toggle = starred.clone();
                    let tint_flag = tinted.clone();
                    let tint_toggle = tinted.clone();
                    let dark_toggle = dark.clone();
                    let theme_tint = theme.clone();

                    ctx.child(
                        col()
                            .with_child(move |_| {
                                MockImage::vector(
                                    move || {
                                        if star_sig.read() { STAR_FILLED } else { STAR }
                                    },
                                    Some("Favorite"),
                                )
                                .tint(move || {
                                    if tint_flag.read() {
                                        Some(theme_tint.read().colors.accent)
                                    } else {
                                        None
                                    }
                                })
                                .content_fit(ContentFit::Contain.into_signal())
                            })
                            .with_child(move |_| {
                                MockButton::new("Toggle star", move || {
                                    star_toggle.update(!star_toggle.read());
                                })
                            })
                            .with_child(move |_| {
                                MockButton::new("Toggle tint", move || {
                                    tint_toggle.update(!tint_toggle.read());
                                })
                            })
                            .with_child(move |_| {
                                MockButton::new("Toggle theme", move || {
                                    dark_toggle.update(!dark_toggle.read());
                                })
                            }),
                    );
                },
            ));
        });

        let find_image = |h: &TestHarness| {
            let mut found = None;
            h.root().visit_visible(&mut |v| {
                if found.is_none() && v.borrow().kind == MockKind::Image {
                    found = Some(v.clone());
                }
            });
            found.expect("expected MockImage")
        };

        // Initial state: STAR, light accent tint, intrinsic size 24x24
        {
            let img = find_image(&harness);
            let node = img.borrow();
            assert_eq!(node.vector_asset, Some(STAR));
            assert_eq!(node.detail, "Favorite");
            assert_eq!(node.tint, Some(light_accent));
            assert_eq!(node.content_fit, Some(ContentFit::Contain));
            assert_eq!(node.vector_asset.unwrap().width, 24.0);
        }

        // Reactive vector asset switch
        assert!(harness.tap_button("Toggle star"));
        {
            let img = find_image(&harness);
            let node = img.borrow();
            assert_eq!(node.vector_asset, Some(STAR_FILLED));
            assert_eq!(node.vector_asset.unwrap().width, 32.0);
        }

        // Theme switch updates tint reactively
        assert!(harness.tap_button("Toggle theme"));
        {
            let img = find_image(&harness);
            assert_eq!(img.borrow().tint, Some(dark_accent));
        }

        // Clearing tint sets None (original colors)
        assert!(harness.tap_button("Toggle tint"));
        {
            let img = find_image(&harness);
            assert_eq!(img.borrow().tint, None);
        }
    }
}
