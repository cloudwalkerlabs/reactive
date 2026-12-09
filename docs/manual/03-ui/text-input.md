# Text Editing & Forms

Text input is notoriously tricky in cross-platform native UI: the OS owns the cursor, soft keyboard, autocorrect, and CJK/emoji IME composition, while your app wants to validate input, format values, or update text programmatically without fighting the cursor.

Reactive solves this by making **`TextEditor`** the single source of truth.

---

## How `TextEditor` Works

```mermaid
flowchart LR
    OS["Native Text View\n(NSTextView / UITextView /\nEditText / GtkTextView / TextBox)"] -->|"1. propose_edit / propose_selection"| Ed["TextEditor\n(UTF-8 text, selection, composition)"]
    Ed -->|"2. EditDecision:\nAccept / Reject / Replace"| OS
    App["App Code\n(editor.set_text / editor.edit)"] -->|"3. revisioned Edit log"| Ed
    Ed -->|"4. replay changes_since(rev)"| OS
```

- **Synchronous filtering:** When the user types, the native backend asks `TextEditor` before committing the change, so your edit filter can `Accept`, `Reject`, or `Replace` it without flicker.
- **IME-safe:** Marked IME compositions (CJK, dead keys) are accepted while active, and the filter runs on the committed text when composition ends.
- **Minimal app edits:** Programmatic mutations (`editor.edit(...)`, `editor.set_text(...)`) bypass user edit filters and replay to the native view as minimal range edits without jumping the cursor.
- **UTF-8 offsets everywhere:** `Selection` and `Edit` ranges use UTF-8 byte offsets in Rust; backends convert to UTF-16 or codepoints internally.

---

## Basic `TextInput`

```rust
fn name_form(ctx: &mut SetupContext) {
    let editor = TextEditor::new(ctx, "");
    let editor_for_label = editor.clone();

    ctx.child(
        Flex::new(
            FlexProps {
                direction: FlexDirection::Column,
                gap: FlexUnit::Absolute(8),
                ..Default::default()
            }
            .into_signal(),
        )
        .with_child(move |_| {
            TextInput::new(editor)
                .placeholder("Enter your name")
                .single_line(true)
                .return_key(ReturnKey::Done, || println!("Submitted!"))
        })
        .with_child(move |_| {
            Label::new(move || format!("Hello, {}", editor_for_label.text()))
        }),
    );
}
```

### Reading `TextEditor` Reactively

`TextEditor` implements `Signal<Value = EditorState>` and provides tracked convenience readers:
- `editor.text() -> String`
- `editor.selection() -> Selection` (`anchor` and `focus` UTF-8 byte offsets)
- `editor.composition() -> Option<Range<usize>>` (active IME range, if any)
- `editor.with_state(|state| ...)` (read without cloning the whole `String`)

All of these track dependencies automatically when called inside a closure, memo, or effect.

---

## Filtering Edits and Selection

Attach an edit filter with `.with_edit_filter(...)` returning `EditDecision::Accept`, `EditDecision::Reject`, or `EditDecision::Replace(Edit)`.

Example — digits-only input with a 6-character limit:

```rust
let code_editor = TextEditor::new(ctx, "").with_edit_filter(|state, edit| {
    // Allow deletions unconditionally
    if edit.text.is_empty() {
        return EditDecision::Accept;
    }
    // Keep only ASCII digits
    let digits: String = edit.text.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        return EditDecision::Reject;
    }
    let new_len = state.text.len() - (edit.range.end - edit.range.start) + digits.len();
    if new_len > 6 {
        return EditDecision::Reject;
    }
    if digits != edit.text {
        EditDecision::Replace(Edit::new(edit.range.clone(), digits))
    } else {
        EditDecision::Accept
    }
});
```

You can also constrain cursor/selection movement with `.with_selection_filter(|state, proposed| ...)`.

---

## Programmatic Edits

```rust
// Replace entire text
editor.set_text("Reset value");

// Insert or replace a UTF-8 byte range
editor.edit(Edit::insert(0, "Prefix: "));
editor.edit(Edit::delete(0..8));

// Move caret or set selection
editor.set_selection(Selection::caret(0));
```

---

## `TextInput` Configuration & `SecureInput`

### `TextInput` Options
```rust
TextInput::new(editor)
    .placeholder("Email address")
    .font_size(16.0)
    .color(Color::Label.into_signal())
    .placeholder_color(Color::SecondaryLabel.into_signal())
    .keyboard_type(KeyboardType::Email) // Default | Email | Number | Decimal | Phone | Url
    .single_line(true)
    .return_key(ReturnKey::Next, move || password_focus.request_focus())
    .focus(email_focus)
    .enabled(true)
    .read_only(false)
```

Inside a [`ThemeProvider`](./modifiers-and-styling.md#reactive-theme-provider-theme--themeprovider), unset `color` and `placeholder_color` automatically inherit `theme.colors.text_primary` and `theme.colors.text_secondary` (and paint-only theme updates preserve keyboard focus, selection, and active IME composition).

### `SecureInput` (Passwords)
For masked password fields, use `SecureInput`:

```rust
let password = TextEditor::new(ctx, "");

SecureInput::new(password)
    .placeholder("Password")
```

---

## Managing Focus with `FocusHandle`

`FocusHandle` lets you focus/blur inputs programmatically and observe focus state reactively:

```rust
let email_focus = FocusHandle::new(ctx);
let password_focus = FocusHandle::new(ctx);

let is_email_focused: ReadStoredSignal<bool> = email_focus.is_focused();

// Move focus when user presses Next on the keyboard:
let next_focus = password_focus.clone();
TextInput::new(email_editor)
    .focus(email_focus)
    .return_key(ReturnKey::Next, move || next_focus.request_focus())

// Dismiss focus:
password_focus.blur();
```

---

**See Also:** [`examples/text-demo`](../../../examples/text-demo/src/lib.rs) shows an interactive `TextEditor` with an edit filter, app-side mutations, and a live model inspector. For the deep design rationale, see [Text Editing Research](../../text-editing-research.md).

**Next:** [Lists & LazyList →](./lists.md)
