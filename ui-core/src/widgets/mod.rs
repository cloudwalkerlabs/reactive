mod accessibility;
mod alert;
mod button;
mod color;
mod common_modifiers;
mod context_menu;
mod divider;
mod flex;
mod focus;
mod hosted_view;
mod image;
mod image_codec;
mod label;
mod lazy_list;
mod list;
mod list_diff;
#[cfg_attr(
    not(any(
        test,
        feature = "android",
        feature = "appkit",
        feature = "gtk",
        feature = "uikit",
        feature = "winui"
    )),
    allow(dead_code)
)]
pub(crate) mod list_state;
mod locale;
mod modifier;
mod native;
mod nav_stack;
mod navigation_stack;
mod picker;
mod platform;
pub(crate) mod pressable;
mod progress_indicator;
pub(crate) mod scroll_view;
pub(crate) mod secure_input;
mod sheet;
mod slider;
mod stack;
pub(crate) mod surface;
mod tab_view;
pub mod taffy;
mod taffy_modifier;
#[cfg(test)]
mod taffy_tests;
mod text_editor;
pub(crate) mod text_input;
mod theme;
mod toggle;
mod window;

pub use accessibility::{Accessibility, AccessibilityRole, NativeAccessibility};
pub use alert::{Alert, AlertAction, AlertActionRole, AlertPlatform};
pub use button::{Button, ButtonRole};
pub use color::{COLOR_SCHEME, Color, ColorScheme};
pub use common_modifiers::*;
pub use context_menu::{ContextMenu, ContextMenuPlatform, MenuItem, MenuItemRole};
pub use divider::{Divider, DividerOrientation, NativeDivider};
pub use flex::*;
pub use focus::FocusHandle;
pub use hosted_view::HostedView;
pub use image::{ContentFit, Image, VectorAsset};
#[cfg_attr(not(any(test, target_os = "windows")), allow(unused_imports))]
pub(crate) use image::tint_svg_xml;
pub use image_codec::ImageCodec;
pub use label::*;
pub use lazy_list::{LazyList, LazyListBuilder};
pub use list::{
    List, ListComparator, ListData, ListItems, ListOrientation, ListRow, RowFactory, row_content,
    row_factory,
};
pub use list_diff::{DiffOp, DiffResult, ListUpdate, diff, sequential_updates};
pub use list_state::{ListState, ScrollAlign};
pub use locale::{LAYOUT_DIRECTION, LOCALE, LayoutDirection};
pub use modifier::*;
pub use native::*;
pub use nav_stack::NavStack;
#[cfg(any(
    test,
    feature = "android",
    feature = "appkit",
    feature = "gtk",
    feature = "uikit",
    feature = "winui",
    feature = "test-utils"
))]
pub(crate) use navigation_stack::bind_routes;
pub use navigation_stack::{NavigationPlatform, NavigationStack, RouteContent};
pub use picker::Picker;
pub use platform::{APP_LIFECYCLE, AppLifecycle, Platform};
#[cfg(any(feature = "android", feature = "uikit"))]
pub(crate) use platform::{HostLifecycle, MobileLifecycle};
pub use pressable::{NativePressable, Pressable};
pub use progress_indicator::ProgressIndicator;
pub use scroll_view::{ScrollDirection, ScrollView};
pub use secure_input::SecureInput;
#[cfg(any(
    test,
    feature = "android",
    feature = "appkit",
    feature = "gtk",
    feature = "uikit",
    feature = "winui",
    feature = "test-utils"
))]
pub(crate) use sheet::bind_sheet;
pub use sheet::{Sheet, SheetPlatform};
pub use slider::Slider;
pub use stack::*;
pub use surface::SurfaceStyle;
pub use text_editor::*;
pub use text_input::*;
pub use theme::{
    THEME, TextStyle, Theme, ThemeColors, ThemeProvider, ThemeSpacing, ThemeTypography, use_theme,
};
#[allow(unused_imports)]
pub(crate) use theme::{contrasting_foreground, shade_color};
pub use toggle::Toggle;
pub use window::*;

#[cfg(any(
    test,
    feature = "android",
    feature = "appkit",
    feature = "gtk",
    feature = "uikit",
    feature = "winui",
    feature = "test-utils"
))]
pub(crate) use tab_view::bind_tabs;
pub use tab_view::{TabPlatform, TabView};
