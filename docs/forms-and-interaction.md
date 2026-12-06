# Forms, Focus, ScrollView and Everyday Controls

Status: research, captured 2026-12-06. Not built yet; see the [roadmap](./roadmap.md).

## Problem

Every widget in `Platform` is now real on all four backends, which is enough for demos (`flex-demo`, `list-demo`, `text-demo`, `widgets-demo`). Building a real form, settings screen, or master-detail app still hits immediate gaps:

- **`TextInput`** (`ui-core/src/widgets/text_input.rs`) has only `editor` and `font_size`: no placeholder, single-line vs. multi-line mode, password/secure entry, keyboard type, return-key submit action, disabled/read-only state, or programmatic focus control.
- **No `Toggle`/`Switch`** (or checkbox), **`Picker`/dropdown**, or **`Divider`**.
- **No `ScrollView`**: forms and detail screens with heterogeneous static children currently have to fake scrolling with a `LazyList` of one-off `item()` sections.
- **No clickable rows/cards**: only `Button` accepts clicks/taps, so tapping a `List` row to open a detail screen requires dropping down to native gesture/click handlers per platform.

## Architectural fit

- **App-owned handles for imperative view control.** Focus (`FocusHandle`) follows the same pattern as `TextEditor` and `ListState`: the app creates a handle with `SetupContext`, attaches it to a widget, reads `is_focused()` as a signal, and calls `request_focus()` / `blur()`.
- **Separate `ScrollView` from `List`.** `List` / `LazyList` exist for virtualized, recycled collections. A `ScrollView` is a plain native scroll container wrapping a single child (typically a `Flex`) with no recycling or diffing, sized by Taffy along its cross axis and unconstrained along its scroll axis.
- **Scoped tap interaction, not a generic gesture engine.** [architecture-principles.md](./architecture-principles.md) warns against generic gesture modifiers on every node. A lightweight `on_tap` / `Pressable` (or clickable container prop on `Flex`/`Stack`, or a dedicated `TapArea` / `Button::with_content`) gives tappable list rows and cards without introducing a cross-platform gesture-arena subsystem.

## Proposed surfaces

### 1. Completing `TextInput` and `FocusHandle`

```rust
let focus = FocusHandle::new(ctx);
// focus.is_focused() -> ReadSignal<bool>
// focus.request_focus();
// focus.blur();

TextInput::new(editor)
    .placeholder("Email address")
    .single_line(true)
    .secure(false)
    .keyboard_type(KeyboardType::Email)
    .return_key(ReturnKey::Next, move || password_focus.request_focus())
    .enabled(can_edit)
    .focus(focus)
```

- `KeyboardType`: `Default`, `Email`, `Number`, `Decimal`, `Phone`, `Url` (hint on desktop, switches soft keyboard on mobile).
- `ReturnKey`: `Default`, `Done`, `Next`, `Search`, `Send`, `Go` plus an `on_submit` callback when single-line.
- `FocusHandle`: tracks focus state reactively (`is_focused()`) and issues focus/blur requests via a sequenced signal (same pattern as `ListState::scroll_to` in [list-scroll-state.md](./list-scroll-state.md)). Dismissing the mobile keyboard is then simply `focus.blur()`.

### 2. Missing form controls

- **`Toggle` (Switch / Checkbox):**
  ```rust
  Toggle::new(checked_signal, move |new_val| checked.update(new_val))
      .enabled(can_edit)
  ```
- **`Picker` (Dropdown / Pop-up menu):**
  ```rust
  Picker::new(options_signal, selected_index, move |idx| selected.update(idx))
  ```
- **`Divider`:** a 1pt/1dp native separator (`Horizontal` / `Vertical`) using the platform's semantic separator color.

### 3. `ScrollView`

```rust
ScrollView::new(ScrollDirection::Vertical, |ctx| {
    Flex::new(column)
        .with_child(...)
})
```

Unlike `List`, `ScrollView` creates its child once and keeps it mounted. During layout, the scroll container offers its child the container's cross-axis width (for vertical scroll) and `AvailableSpace::MaxContent` along the scroll axis so the inner `Flex` measures its natural scrollable height and wraps text properly.

### 4. Tappable rows and cards

Two options to decide between before implementing:
- **Option A: `Button::custom(child, on_click)` (or `Pressable::new(child, on_click)`).** A native container view that hosts a single child `Flex`/`Stack`, exposes native button accessibility role, pressed-state visual feedback (ripple on Android, highlight on iOS), and keyboard activation (Space/Enter on desktop).
- **Option B: `on_tap` on `Flex`/`Stack`.** Avoids an extra container view, but makes pressed feedback and accessibility roles harder to standardize across all four backends.

Option A (`Pressable` or custom-content `Button`) is cleaner for accessibility and native press feedback while staying 1:1 with a native view.

## Per-platform mapping

| Feature | AppKit | UIKit | Android | GTK4 |
|---|---|---|---|---|
| **Single-line / secure `TextInput`** | `NSTextField` / `NSSecureTextField` (or `NSTextView` with single-line layout + custom secure masking — see constraints below) | `UITextField` (supports `isSecureTextEntry`, `placeholder`, `returnKeyType`) vs. `UITextView` (multi-line) | `ReactiveEditText` (`EditText` already handles single-line, `InputType.TYPE_TEXT_VARIATION_PASSWORD`, `hint`, `imeOptions`) | `GtkEntry` / `GtkPasswordEntry` (single-line/secure) vs. `GtkTextView` (multi-line) |
| **Focus (`FocusHandle`)** | `window.makeFirstResponder(view)` / `textDidBeginEditing:` / `textDidEndEditing:` | `becomeFirstResponder` / `resignFirstResponder` / delegate begin/end editing | `requestFocus()` + `InputMethodManager.showSoftInput` / `clearFocus()` + `hideSoftInputFromWindow` / `OnFocusChangeListener` | `widget.grab_focus()` / `notify::has-focus` |
| **`Toggle`** | `NSSwitch` (macOS 10.15+) | `UISwitch` | `android.widget.Switch` (or `CheckBox`) | `gtk4::Switch` |
| **`Picker`** | `NSPopUpButton` | `UIButton` with `showsMenuAsPrimaryAction` + `UIMenu` (iOS 14+) | `Spinner` | `gtk4::DropDown` |
| **`ScrollView`** | `NSScrollView` with flipped `documentView` | `UIScrollView` (updates `contentSize` from child `sizeThatFits`) | `android.widget.ScrollView` / `HorizontalScrollView` | `gtk4::ScrolledWindow` |
| **`Pressable` / clickable row** | `NSControl` subclass or `NSClickGestureRecognizer` | `UIControl` subclass (or `UITapGestureRecognizer`) with highlight state | `ReactiveLayout` with `setOnClickListener` + `?android:attr/selectableItemBackground` ripple | `gtk4::GestureClick` + `.activatable` |

## Integration into this repo

1. **Reuse `TextEditor` across single-line and multi-line.** `ui-core/src/widgets/text_editor.rs` is already view-agnostic. The main platform split is Apple and GTK: `NSTextView`, `UITextView`, and `GtkTextView` do not natively support password masking or built-in placeholders the way `NSSecureTextField`, `UITextField`, and `GtkPasswordEntry` do.
   - **Recommended approach:** either expose `single_line` / `secure` as construction-time options on `TextInput` (so Apple/GTK can instantiate `UITextField` / `NSSecureTextField` / `GtkPasswordEntry` when secure, while Android uses `ReactiveEditText` for both), or add a separate `TextField` / `SecureInput` widget if the single-line and multi-line APIs diverge significantly.
2. **Placeholder on multi-line `TextView`s.** AppKit `NSTextView`, UIKit `UITextView`, and GTK `GtkTextView` have no native placeholder property; a lightweight overlay label toggled by `editor.text().is_empty()` works on all three without duplicating logic per backend.
3. **ScrollView + Taffy measurement.** On AppKit/UIKit/GTK, the `ScrollView`'s child is a nested `Flex` measured with `measure_view` (full size including padding, not `measure_as_leaf`, matching how list rows are measured in `ui-core/src/uikit/ui/list.rs` and `ui-core/src/appkit/ui/list_view.rs`). When a descendant calls `flex::invalidate_layout`, it must walk up through `ScrollView` so `contentSize` / document frame updates.
4. **Suppress programmatic callback echo.** Just like the GTK slider fix (`d23b9c4`), `Toggle` and `Picker` must suppress native change notifications when Rust updates their value from a signal so they do not echo back into the app callback.

## Constraints and open questions

- **Single `TextInput` vs. `TextField` + `TextEditorView`.** Because `UITextField` and `NSSecureTextField` are different native classes from `UITextView` and `NSTextView`, toggling `.secure(true)` dynamically at runtime on a single widget would require swapping the native view (or hiding/showing password text on a `UITextField` / `EditText` / `GtkPasswordEntry`). Making `secure` a toggleable `bool` is trivial on `EditText`, `UITextField`, and `GtkPasswordEntry`, and awkward on `NSTextField` vs. `NSSecureTextField` (AppKit requires two controls or a custom cell).
- **Keyboard dismissal on scroll/tap.** On iOS and Android, users expect tapping outside a text input or dragging a `ScrollView` / `List` to dismiss the keyboard (`UIScrollViewKeyboardDismissModeInteractive` on iOS). Worth exposing as a `ScrollView` / `List` option once `FocusHandle` exists.
- **Desktop tab-order and keyboard shortcuts.** Native focus rings and Tab traversal work out of the box on AppKit and GTK when real native controls are used; custom `NSControl` containers (`ReactiveFlexView`, `ReactiveStackView`) should ensure `acceptsFirstResponder` stays `false` so Tab skips layout containers and lands only on interactive widgets.
