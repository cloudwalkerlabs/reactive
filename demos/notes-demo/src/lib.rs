//! Platform-generic notes app demonstrating:
//! - Reusable `fn<P: Platform>` components that run identically on native
//!   platforms and on `MockPlatform`
//! - `ContextKey` store (`provide_context` / `use_context`)
//! - `APP_LIFECYCLE`, `LOCALE`, and `LAYOUT_DIRECTION` system contexts
//! - Headless component tests in `cargo test` using `TestHarness`

use reactive::core::{
    Component, ContextKey, IntoSignal, ReadStoredSignal, SetupContext, Show, Signal, StoredSignal,
};
use reactive::widgets::{
    APP_LIFECYCLE, Accessibility, AccessibilityRole, AlignItems, AppLifecycle, Button, ButtonRole,
    Color, CommonModifiers, Divider, DividerOrientation, EdgeInsets, Flex, FlexDirection,
    FlexProps, FlexUnit, FontWeight, JustifyContent, LAYOUT_DIRECTION, LOCALE, Label,
    LayoutDirection, LazyList, Modifier, Platform, ReturnKey, SurfaceStyle, TextEditor, TextInput,
    Toggle, Window, WithModifier,
};
use std::rc::Rc;

reactive::app!(app);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub id: u64,
    pub text: String,
    pub pinned: bool,
}

#[derive(Clone)]
pub struct NotesStore {
    notes: StoredSignal<Rc<[Note]>>,
    next_id: StoredSignal<u64>,
    pinned_only: StoredSignal<bool>,
}

impl NotesStore {
    pub fn new(ctx: &SetupContext) -> Self {
        let seed: Rc<[Note]> = Rc::from([
            Note {
                id: 1,
                text: "Read Reactive manual".to_string(),
                pinned: true,
            },
            Note {
                id: 2,
                text: "Write headless MockPlatform tests".to_string(),
                pinned: false,
            },
        ]);
        Self {
            notes: ctx.create_signal(seed),
            next_id: ctx.create_signal(3),
            pinned_only: ctx.create_signal(false),
        }
    }

    pub fn add(&self, text: String) {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return;
        }
        let id = self.next_id.read();
        self.next_id.update(id + 1);
        let mut next = self.notes.read().to_vec();
        next.insert(
            0,
            Note {
                id,
                text: trimmed.to_string(),
                pinned: false,
            },
        );
        self.notes.update(Rc::from(next));
    }

    pub fn toggle_pin(&self, id: u64) {
        let mut next = self.notes.read().to_vec();
        if let Some(note) = next.iter_mut().find(|n| n.id == id) {
            note.pinned = !note.pinned;
        }
        self.notes.update(Rc::from(next));
    }

    pub fn remove(&self, id: u64) {
        let next: Vec<Note> = self
            .notes
            .read()
            .iter()
            .filter(|n| n.id != id)
            .cloned()
            .collect();
        self.notes.update(Rc::from(next));
    }
}

static NOTES_STORE: ContextKey<NotesStore> = ContextKey::new();

fn app(ctx: &mut SetupContext) {
    ctx.child(<reactive::DefaultPlatform as Platform>::Window::new(
        "Notes Demo",
        notes_screen::<reactive::DefaultPlatform>,
        540.0,
        560.0,
    ));
}

/// Platform-generic root screen so the exact same UI can be mounted on any
/// native backend or tested headlessly with `MockPlatform`.
pub fn notes_screen<P: Platform>(ctx: &mut SetupContext) {
    let store = NotesStore::new(ctx);
    ctx.provide_context(&NOTES_STORE, store.clone());

    let draft = TextEditor::new(ctx, "");
    let locale = ctx.use_context(&LOCALE);
    let direction = ctx.use_context(&LAYOUT_DIRECTION);
    let lifecycle = ctx.use_context(&APP_LIFECYCLE);

    let visible_notes = ctx.create_memo({
        let notes = store.notes.clone();
        let pinned_only = store.pinned_only.clone();
        move || -> Rc<[Note]> {
            let all = notes.read();
            if !pinned_only.read() {
                return all;
            }
            all.iter()
                .filter(|n| n.pinned)
                .cloned()
                .collect::<Vec<_>>()
                .into()
        }
    });

    let add_note = {
        let store = store.clone();
        let draft = draft.clone();
        move || {
            let text = draft.text();
            if !text.trim().is_empty() {
                store.add(text);
                draft.set_text("");
            }
        }
    };

    ctx.child(
        P::Flex::new(
            FlexProps {
                direction: FlexDirection::Column,
                align_items: AlignItems::Stretch,
                gap: FlexUnit::Absolute(12),
                ..Default::default()
            }
            .into_signal(),
        )
        .modifier(Modifier::new().paddings(EdgeInsets::all(16)))
        .with_child(|_| {
            P::Label::new("Notes")
                .font_size(22.0)
                .font_weight(FontWeight::Bold.into_signal())
                .modifier(
                    Modifier::new()
                        .accessibility(Accessibility::new().role(AccessibilityRole::Header)),
                )
        })
        .with_child(move |_| {
            P::Label::new(move || {
                let loc = locale
                    .as_ref()
                    .map(|s| s.read())
                    .unwrap_or_else(|| "en-US".to_string());
                let dir = match direction.as_ref().map(|s| s.read()) {
                    Some(LayoutDirection::Rtl) => "RTL",
                    _ => "LTR",
                };
                let life = match lifecycle.as_ref().map(|s| s.read()) {
                    Some(AppLifecycle::Background) => "Background",
                    Some(AppLifecycle::Inactive) => "Inactive",
                    _ => "Active",
                };
                format!("Locale: {loc} · Dir: {dir} · State: {life}")
            })
            .font_size(12.0)
            .color(Color::SecondaryLabel.into_signal())
        })
        .with_child({
            let draft = draft.clone();
            let add_on_return = add_note.clone();
            let add_on_click = add_note;
            move |_| {
                P::Flex::new(
                    FlexProps {
                        direction: FlexDirection::Row,
                        align_items: AlignItems::Center,
                        gap: FlexUnit::Absolute(8),
                        ..Default::default()
                    }
                    .into_signal(),
                )
                .with_child(move |scope| {
                    P::TextInput::new(draft)
                        .placeholder("Write a note…")
                        .single_line(true)
                        .return_key(ReturnKey::Done, add_on_return)
                        .modifier(
                Modifier::new()
                    .with(scope.flex_grow(), 1.0_f32)
                    .with(scope.flex_basis(), FlexUnit::Absolute(0).into_signal()),
            )
                })
                .with_child(move |_| {
                    P::Button::new("Add Note", add_on_click)
                        .role(ButtonRole::Primary)
                        .modifier(
                            Modifier::new().accessibility(Accessibility::new().label("Add Note")),
                        )
                })
            }
        })
        .with_child({
            let store = store.clone();
            let visible_notes = visible_notes.clone();
            move |_| {
                let checked = store.pinned_only.clone();
                let toggle_store = store.clone();
                P::Flex::new(
                    FlexProps {
                        direction: FlexDirection::Row,
                        align_items: AlignItems::Center,
                        justify_content: JustifyContent::SpaceBetween,
                        ..Default::default()
                    }
                    .into_signal(),
                )
                .with_child(move |_| {
                    P::Label::new(move || {
                        let shown = visible_notes.read().len();
                        let total = store.notes.read().len();
                        format!("Showing {shown} of {total} notes")
                    })
                    .font_size(13.0)
                    .color(Color::SecondaryLabel.into_signal())
                })
                .with_child(move |_| {
                    P::Flex::new(
                        FlexProps {
                            direction: FlexDirection::Row,
                            align_items: AlignItems::Center,
                            gap: FlexUnit::Absolute(8),
                            ..Default::default()
                        }
                        .into_signal(),
                    )
                    .with_child(|_| P::Label::new("Pinned only").font_size(13.0))
                    .with_child(move |_| {
                        P::Toggle::new(checked, move |value| {
                            toggle_store.pinned_only.update(value);
                        })
                    })
                })
            }
        })
        .with_child(|_| P::Divider::new(DividerOrientation::Horizontal))
        .with_child({
            let visible_notes = visible_notes.clone();
            move |_| {
                let is_empty = {
                    let visible_notes = visible_notes.clone();
                    move || visible_notes.read().is_empty()
                };
                Show::new(
                    is_empty,
                    || {
                        Box::new(
                            P::Label::new("No matching notes.")
                                .color(Color::SecondaryLabel.into_signal()),
                        )
                    },
                    || Box::new(()),
                )
            }
        })
        .with_child(move |scope| {
            LazyList::<P::List>::new(move |list| {
                list.items_keyed(
                    visible_notes,
                    |note: &Note| note.id,
                    |item: ReadStoredSignal<Note>| note_row::<P>(item),
                );
            })
            .modifier(
                Modifier::new()
                    .with(scope.flex_grow(), 1.0_f32)
                    .with(scope.flex_basis(), FlexUnit::Absolute(0).into_signal()),
            )
        }),
    );
}

fn note_row<P: Platform>(item: ReadStoredSignal<Note>) -> impl Component + 'static {
    move |ctx: &mut SetupContext| {
        let store = ctx
            .use_context(&NOTES_STORE)
            .expect("NOTES_STORE context")
            .read();

        let text_item = item.clone();
        let pin_item = item.clone();
        let pin_label_item = item.clone();
        let del_item = item;
        let pin_store = store.clone();
        let del_store = store;

        ctx.child(
            P::Flex::new(
                FlexProps {
                    direction: FlexDirection::Row,
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::SpaceBetween,
                    gap: FlexUnit::Absolute(8),
                    ..Default::default()
                }
                .into_signal(),
            )
            .modifier(Modifier::new().paddings(EdgeInsets::all(10)))
            .surface_style(
                SurfaceStyle {
                    background: Some(Color::SecondaryBackground),
                    corner_radius: 8.0,
                    border: Some((1.0, Color::Separator)),
                    opacity: 1.0,
                }
                .into_signal(),
            )
            .with_child(move |scope| {
                P::Label::new(move || {
                    let note = text_item.read();
                    if note.pinned {
                        format!("★ {}", note.text)
                    } else {
                        note.text
                    }
                })
                .modifier(
                Modifier::new()
                    .with(scope.flex_grow(), 1.0_f32)
                    .with(scope.flex_basis(), FlexUnit::Absolute(0).into_signal()),
            )
            })
            .with_child(move |_| {
                P::Button::new(
                    move || {
                        if pin_label_item.read().pinned {
                            "Unpin".to_string()
                        } else {
                            "Pin".to_string()
                        }
                    },
                    move || pin_store.toggle_pin(pin_item.read().id),
                )
            })
            .with_child(move |_| {
                P::Button::new("Delete", move || del_store.remove(del_item.read().id))
                    .role(ButtonRole::Destructive)
            }),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use reactive::testing::{MockPlatform, TestHarness};

    #[test]
    fn renders_seed_notes_and_adds_new_note() {
        let harness = TestHarness::new(notes_screen::<MockPlatform>);

        assert!(harness.has_label("Showing 2 of 2 notes"));
        assert!(harness.has_label("★ Read Reactive manual"));
        assert!(harness.has_label("Write headless MockPlatform tests"));

        assert!(harness.type_text("Ship v0.1 crates"));
        assert!(harness.tap_button("Add Note"));
        harness.tick();

        assert!(harness.has_label("Showing 3 of 3 notes"));
        assert!(harness.has_label("Ship v0.1 crates"));

        harness.dispose();
    }

    #[test]
    fn pinned_filter_hides_unpinned_notes() {
        let harness = TestHarness::new(notes_screen::<MockPlatform>);

        assert!(harness.set_toggle(true));
        harness.tick();
        assert!(harness.has_label("Showing 1 of 2 notes"));
        assert!(harness.has_label("★ Read Reactive manual"));
        assert!(!harness.has_label("Write headless MockPlatform tests"));

        assert!(harness.set_toggle(false));
        harness.tick();
        assert!(harness.has_label("Showing 2 of 2 notes"));

        harness.dispose();
    }

    #[test]
    fn reacts_to_locale_direction_and_lifecycle_context_changes() {
        let harness = TestHarness::new(notes_screen::<MockPlatform>);

        assert!(harness.has_label("Locale: en-US · Dir: LTR · State: Active"));

        harness.set_locale("ar-SA");
        harness.set_layout_direction(LayoutDirection::Rtl);
        harness.set_lifecycle(AppLifecycle::Background);

        assert!(harness.has_label("Locale: ar-SA · Dir: RTL · State: Background"));

        harness.dispose();
    }
}
