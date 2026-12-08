# Accessibility & Localization

Because Reactive renders real native views, screen readers (VoiceOver on macOS/iOS, TalkBack on Android, Orca on Linux, Narrator on Windows), system dynamic text, and right-to-left (RTL) layout work natively. Reactive exposes cross-platform APIs so you can enrich semantics and adapt to locales without platform-specific code.

---

## Accessibility (`Accessibility` & `AccessibilityRole`)

Attach accessibility metadata to any widget that implements `WithModifier` using `.accessibility(...)`:

```rust
Pressable::new(
    |_| Label::new("★"),
    move || toggle_favorite(),
)
.modifier(
    Modifier::new().accessibility(
        Accessibility::new()
            .label("Favorite")
            .hint("Adds this item to your favorites")
            .role(AccessibilityRole::Button),
    ),
)
```

### Reactive Accessibility
Because `.accessibility(...)` accepts `impl Signal<Value = Accessibility>`, labels and hints can update dynamically with state:

```rust
Modifier::new().accessibility(move || {
    Accessibility::new()
        .label(if favorited.read() { "Remove from favorites" } else { "Add to favorites" })
        .role(AccessibilityRole::Button)
})
```

### `Accessibility` Fields & Roles
- `.label(impl Into<String>)` — Spoken name read by screen readers.
- `.hint(impl Into<String>)` — Extra guidance describing what activating the element does.
- `.role(AccessibilityRole)` — `Button`, `Header`, `Image`, `Link`, `StaticText`, `SearchField`, or `Summary`.
- `.hidden(true)` — Hide purely decorative elements (like dividers or ornamental icons) from assistive technologies.

> **Tip:** `Image::new(handle, Some("Profile avatar"))` already sets an accessible description for images; pass `None::<&str>` for decorative images.

---

## Localization & RTL (`LOCALE` & `LAYOUT_DIRECTION`)

Reactive automatically provides two system contexts:

### `LOCALE`
`LOCALE: ContextKey<String>` holds the system's active BCP-47 locale tag (e.g., `"en-US"`, `"ja-JP"`, `"ar-SA"`):

```rust
let locale = ctx.use_context(&LOCALE);

ctx.child(Label::new(move || {
    let tag = locale
        .as_ref()
        .map(|s| s.read())
        .unwrap_or_else(|| "en-US".to_string());
    format!("Active locale: {tag}")
}));
```

Pair `LOCALE` with the [`resources` crate](./resources-and-assets.md) for compile-time checked `.ftl` translations.

### `LAYOUT_DIRECTION` (RTL Support)
`LAYOUT_DIRECTION: ContextKey<LayoutDirection>` is either `LayoutDirection::Ltr` or `LayoutDirection::Rtl` (derived automatically from the OS or `LayoutDirection::from_locale(&tag)`).

- **`Flex` respects `LAYOUT_DIRECTION` automatically** via Taffy — horizontal rows (`FlexDirection::Row`) and `TextAlignment::Leading` / `Trailing` mirror cleanly in RTL locales without extra code.
- If you need custom RTL behavior (for example, flipping a directional arrow icon), read `LAYOUT_DIRECTION` from context:
  ```rust
  let dir = ctx.use_context(&LAYOUT_DIRECTION);
  let arrow = move || match dir.as_ref().map(|d| d.read()) {
      Some(LayoutDirection::Rtl) => "‹",
      _ => "›",
  };
  ```

---

**Next:** [Testing Components →](./testing.md)
