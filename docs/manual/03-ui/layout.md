# Layout: Flex, Stack & ScrollView

Reactive handles cross-platform layout using three container widgets that live directly in the native view hierarchy:

- **`Flex`** — Flexbox layout powered by [Taffy](https://github.com/DioxusLabs/taffy).
- **`Stack`** — Layered overlay layout with 9-point `Alignment`.
- **`ScrollView`** — Vertical or horizontal scrolling container.

---

## Concept & Trade-Offs

Unlike React Native (which runs a separate shadow tree) or custom renderers (which measure everything themselves), Reactive containers **are** native container views (`ReactiveFlexView` on AppKit/UIKit, `ReactiveLayout` on Android, custom `gtk4::Widget` on GTK, custom `Panel` on WinUI).

```mermaid
flowchart TD
    Parent["Native Parent Layout Pass"] --> Flex["Flex (Taffy) / Stack"]
    Flex -->|"Measures leaves natively"| Child1["Native Label\n(sizeThatFits / View.measure)"]
    Flex -->|"Measures nested Flex"| Child2["Nested Flex\n(measure_as_leaf)"]
    Flex -->|"Reads modifiers under FunctionTracker"| Mod["Signal change →\ninvalidate native layout"]
```

### Pros
- **Exact native text & control sizing.** Leaves measure themselves using the platform's own layout engine (AppKit `sizeThatFits`, UIKit `sizeThatFits`, Android `View.measure`, GTK `measure`, WinUI `Measure`), so fonts, localization, and native control chrome are always sized accurately.
- **No layout effects per modifier.** Modifiers are read lazily during layout under a `FunctionTracker`. If a padding or flex-grow signal changes, Reactive invalidates the native container's layout so the platform re-measures it on the next frame.

### Cons & Trade-Offs
- **No CSS Grid yet (Flexbox + Stack cover most layouts).** Complex 2D grids are composed from nested `Flex` rows/columns or `FlexWrap::Wrap`.
- **Don't put large dynamic lists in `ScrollView` + `Flex`.** `ScrollView` mounts *all* of its children at once. For more than ~30–50 items, use [`List` or `LazyList`](./lists.md), which recycle native rows.

---

## `Flex`

`Flex` implements CSS Flexbox via `FlexProps`:

```rust
Flex::new(
    FlexProps {
        direction: FlexDirection::Column,     // Row | RowReverse | Column | ColumnReverse
        wrap: FlexWrap::NoWrap,               // NoWrap | Wrap | WrapReverse
        gap: FlexUnit::Absolute(12),          // Absolute(usize) | Percent(u8)
        justify_content: JustifyContent::Start, // Start | End | Center | SpaceBetween | SpaceAround | SpaceEvenly
        align_items: AlignItems::Stretch,     // Stretch | Center | Start | End | Baseline
        align_content: AlignContent::Stretch,
    }
    .into_signal(),
)
.with_child(|_scope| Label::new("First"))
.with_child(|_scope| Label::new("Second"))
```

Because `Flex::new` takes `impl Signal<Value = FlexProps>`, you can even change `direction` dynamically (for example, switching from `Row` to `Column` based on screen state).

### Per-Item Flex Modifiers (`FlexScope`)

The closure passed to `.with_child(|scope| ...)` receives a `FlexScope` with modifier keys for that child:

| Key | Type | Meaning |
|---|---|---|
| `scope.flex_grow()` | `f32` | How much extra main-axis space this child absorbs |
| `scope.flex_shrink()` | `f32` | How much this child shrinks when space is tight |
| `scope.flex_basis()` | `FlexUnit` | Initial main-axis size before grow/shrink |
| `scope.align_self()` | `AlignItems` | Override parent's `align_items` for this child |
| `scope.order()` | `isize` | Visual ordering within the flex container |

Example — a toolbar with a title that expands to push a button to the trailing edge:

```rust
Flex::new(
    FlexProps {
        direction: FlexDirection::Row,
        align_items: AlignItems::Center,
        gap: FlexUnit::Absolute(8),
        ..Default::default()
    }
    .into_signal(),
)
.with_child(|scope| {
    Label::new("Documents")
        .modifier(Modifier::new().with(scope.flex_grow(), 1.0))
})
.with_child(|_| Button::new("New", || { /* ... */ }))
```

---

## `Stack`

`Stack` places children on top of one another in **drawing order** (later children draw above earlier children). The stack sizes itself to its largest child, and each child is positioned according to the stack's `Alignment`:

```rust
Stack::new()
    .alignment(Alignment::BottomTrailing) // TopLeading | Top | TopTrailing | Leading | Center | Trailing | BottomLeading | Bottom | BottomTrailing
    .child(
        Image::new(photo.into_signal(), Some("Cover photo"))
            .content_fit(ContentFit::Cover.into_signal())
            .modifier(Modifier::new().sized(200, 140)),
    )
    .child(
        Label::new("NEW")
            .color(Color::Accent.into_signal())
            .modifier(Modifier::new().paddings(EdgeInsets::all(8))),
    )
```

`Alignment` implements `Signal<Value = Alignment>` directly, so you can pass either a static `Alignment::Center` or a reactive signal `StoredSignal<Alignment>`.

---

## `ScrollView`

Wrap content that may exceed the available viewport in a `ScrollView`:

```rust
ScrollView::new(ScrollDirection::Vertical, move |_ctx| {
    Flex::new(
        FlexProps {
            direction: FlexDirection::Column,
            gap: FlexUnit::Absolute(12),
            ..Default::default()
        }
        .into_signal(),
    )
    .modifier(Modifier::new().paddings(EdgeInsets::all(16)))
    .with_child(|_| Label::new("Section 1"))
    .with_child(|_| Label::new("Section 2"))
    // ...
})
```

- `ScrollDirection::Vertical` (default) or `ScrollDirection::Horizontal`.
- `ScrollView` implements `WithModifier`, so inside a `Flex` you typically give it `flex_grow = 1.0` so it fills the remaining viewport height:
  ```rust
  ScrollView::new(ScrollDirection::Vertical, move |_ctx| { /* ... */ })
      .modifier(Modifier::new().with(scope.flex_grow(), 1.0))
  ```

---

**See Also:** [`examples/flex-demo`](../../../examples/flex-demo/src/lib.rs) and [`examples/widgets-demo`](../../../examples/widgets-demo/src/lib.rs).

**Next:** [Modifiers, Styling & Theming →](./modifiers-and-styling.md)
