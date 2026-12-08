# Shared Taffy Layout and Grid

**Status** — Proposed for future implementation.

Add a `Grid` widget by reusing the Taffy bridge and the native host view that each backend already uses for `Flex`. A settings form is a good first use case. Its labels share one content-sized column, its controls fill a second column, and help text can span both. This gives sibling rows common column widths without app code coordinating their measurements.

## Layout modes in Taffy

The workspace uses Taffy 0.10.1. It supports Flexbox, CSS Grid, and CSS Block, including floats as a Block feature. Grid brings shared row and column sizing. A column `Flex` already covers the usual vertical widget layouts, so Block and floats would be worth revisiting for document-style flow. A one-cell Grid can also overlap children, but a migration of `Stack` would be a separate decision with its own measurement requirements. [Taffy algorithm documentation](https://docs.rs/taffy/0.10.1/taffy/#algorithms) · [Current Stack measurement](../ui-core/src/widgets/stack.rs)

## Shared bridge and native hosts

`FlexTaffyContainer` already owns the container's layout nodes, keeps children in component order, caches child measurements, calls the native measurer, and stores computed frames. The Flex-specific parts are `FlexProps`, the root and item style adapters, and the call to `compute_flexbox_layout`. Keep the low-level Taffy integration and dispatch the root algorithm in the shared bridge. Both modes can use the existing child traversal, leaf measurement, and layout results. Grid adds `LayoutGridContainer` plus styles for tracks, alignment, and child placement. [Taffy bridge](../ui-core/src/widgets/taffy.rs) · [Style adapters](../ui-core/src/widgets/taffy_modifier.rs) · [Taffy low-level API](https://docs.rs/taffy/0.10.1/taffy/#low-level-api)

Expose `Flex` and `Grid` as separate public builders. At setup, each supplies its layout settings to the same native host for that backend. The host continues to own child registration, measurement, invalidation, and placement. Grid placement belongs on the child's modifier as metadata for its parent. This follows the framework's parent-driven layout model and direct ownership of native views. [Architecture principles](./architecture-principles.md) · [Platform widget API](../ui-core/src/widgets/platform.rs)

## Implementation handoff

1. **Refactor the bridge with Flex as the only layout mode.** Keep the existing `FlexTaffyContainer` constructor and `set_props` entry point available so this change can land without backend edits. Move the root algorithm and its settings behind an internal boundary. Preserve the current Flex style defaults, component ordering, and signal reads during tracked layout. Run the existing Flex tests before adding Grid. [Current Flex props](../ui-core/src/widgets/flex.rs) · [Shared bridge and tracking test](../ui-core/src/widgets/taffy.rs)
2. **Add Grid styles and algorithm dispatch.** Start with fixed, content-sized, and fractional tracks, row and column gaps, and explicit cell placement and spans. Keep the Rust builder and track types open until there is a concrete form example to drive the API. Use a small test with a fake native measurer to check track sizing, spanning, and relayout when placement changes. [Taffy style fields](https://docs.rs/taffy/0.10.1/taffy/style/struct.Style.html)
3. **Expose Grid through the existing backend hosts.** Extract or generalize the setup path in each backend so both builders share view creation, registry setup, and reactive invalidation. Update the platform and facade exports as needed. Make sure each backend recognizes its shared host when a Taffy parent measures it through `measure_as_leaf`. Keep whole-view measurement available for callers such as list cells. [Platform widget API](../ui-core/src/widgets/platform.rs) · [App-facing facade](../reactive/src/lib.rs)

## Backend touchpoints

| Backend | Existing host and integration point |
| --- | --- |
| AppKit | `ReactiveFlexView` handles sizing and frame placement. Its type is also used to identify nested hosts and walk layout invalidation up the native hierarchy. [AppKit Flex](../ui-core/src/appkit/ui/flex.rs) |
| UIKit | `ReactiveFlexView` handles native measurement and layout. Reuse the checks that recognize nested hosts and invalidate their ancestors. [UIKit Flex](../ui-core/src/uikit/ui/flex.rs) |
| Android | `ReactiveLayout` delegates to the Rust layout state. Reuse that state for both modes so `attached_layout` can find the nested host through the existing JNI path. [Android Flex](../ui-core/src/android/ui/flex.rs) · [Layout attachment](../ui-core/src/android/ui/layout.rs) |
| GTK | `ReactiveFlexView` and its layout manager handle `measure` and `size_allocate`. Reuse the nested host measurement path. [GTK Flex](../ui-core/src/gtk/ui/flex.rs) |
| WinUI | The custom `Panel` delegates to `FlexState`. Reuse the panel and preserve the measure and arrange guard when nesting either mode. [WinUI Flex](../ui-core/src/winui/flex.rs) · [Panel](../ui-core/src/winui/panel.rs) |

## Validation

- Run the existing Flex layout tests to check sizing, alignment, wrapping, padding, component order, and modifier-driven invalidation after the bridge refactor. [Layout correctness coverage](./roadmap.md#phase-1-layout-correctness-all-backends)
- Exercise a padded Grid inside a Flex with a wrapping native label. Constrain the width, then change the label text. Check that the label wraps at the offered width, padding counts once, and the parent updates the child's height and sibling frames. Check the reverse nesting, Flex inside Grid, through the same native host path.
- Check content-sized tracks on each backend. Taffy asks native leaves for min-content and max-content measurements during track sizing, and backends translate those constraints differently. Use the same form on each backend to check wrapping, track placement, and native child order after a conditional child is removed and reinserted. [AppKit native measurement](../ui-core/src/appkit/ui/flex.rs) · [Android native measurement](../ui-core/src/android/ui/flex.rs) · [GTK native measurement](../ui-core/src/gtk/ui/flex.rs)
