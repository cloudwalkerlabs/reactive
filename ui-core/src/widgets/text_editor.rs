//! The text model behind a `TextInput`.
//!
//! [`TextEditor`] owns the text, the selection and the IME composition. A
//! native text view is a projection of it: every edit the user makes is
//! proposed to the editor first, synchronously, inside the native callback,
//! and the editor can accept it, reject it or replace it with another edit.
//! Changes the app makes go the other way, as range edits the backend replays
//! into the native view, so they never reset the caret, the composition or
//! the native view's state the way a whole-string `setText` would.
//!
//! Offsets are UTF-8 byte offsets into the text and always fall on character
//! boundaries. Backends convert to their own units (UTF-16 on Apple and
//! Android, codepoints on GTK) with the helpers in [`crate::encoding`].
//!
//! See `docs/text-editing-research.md` for why the contract has this shape.

use reactive_core::{ReactiveScope, SetupContext, Signal, StoredSignal};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::ops::Range;
use std::rc::Rc;

/// A selection as two byte offsets. `anchor` stays put while `focus` moves
/// as the user extends the selection; a caret has `anchor == focus`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Selection {
    pub anchor: usize,
    pub focus: usize,
}

impl Selection {
    pub fn caret(at: usize) -> Self {
        Self {
            anchor: at,
            focus: at,
        }
    }

    pub fn new(anchor: usize, focus: usize) -> Self {
        Self { anchor, focus }
    }

    /// The selected range, start first.
    pub fn range(&self) -> Range<usize> {
        self.anchor.min(self.focus)..self.anchor.max(self.focus)
    }

    pub fn is_caret(&self) -> bool {
        self.anchor == self.focus
    }
}

impl From<Range<usize>> for Selection {
    fn from(range: Range<usize>) -> Self {
        Self::new(range.start, range.end)
    }
}

/// Everything a text view shows. `revision` increases on every change, text or
/// selection, and is what backends use to tell changes they have already shown
/// from ones they still need to apply.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EditorState {
    pub text: String,
    pub selection: Selection,
    /// The IME's marked (uncommitted) text, if a composition is in progress
    /// and the platform keeps it in the text. GTK keeps its preedit out of the
    /// text, so this is always `None` there.
    pub composition: Option<Range<usize>>,
    pub revision: u64,
}

/// Replace the text in `range` with `text`. An insertion has an empty range,
/// a deletion an empty `text`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Edit {
    pub range: Range<usize>,
    pub text: String,
}

impl Edit {
    pub fn new(range: Range<usize>, text: impl Into<String>) -> Self {
        Self {
            range,
            text: text.into(),
        }
    }

    pub fn insert(at: usize, text: impl Into<String>) -> Self {
        Self::new(at..at, text)
    }

    pub fn delete(range: Range<usize>) -> Self {
        Self::new(range, "")
    }

    /// The single edit that turns `before` into `after`: what differs
    /// between their common prefix and common suffix. `None` if they are
    /// equal. For backends that learn of a change only from the text it
    /// left behind.
    pub fn between(before: &str, after: &str) -> Option<Self> {
        (before != after).then(|| diff(before, after))
    }

    /// The edit with its range moved onto character boundaries of `text` and
    /// clamped to its length.
    fn clamped_to(mut self, text: &str) -> Self {
        let end = self.range.end.min(text.len());
        let start = text.floor_char_boundary(self.range.start.min(end));
        // A deletion widens to whole characters; an insertion stays empty.
        let end = if end == self.range.start {
            start
        } else {
            text.ceil_char_boundary(end)
        };
        self.range = start..end;
        self
    }

    fn apply(&self, text: &mut String) {
        text.replace_range(self.range.clone(), &self.text);
    }

    fn is_noop(&self, text: &str) -> bool {
        text[self.range.clone()] == self.text
    }
}

/// Where a proposed edit comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditOrigin {
    /// Typing, deleting, pasting, dropping, autocorrect, dictation: anything
    /// the user or the system does to committed text. The edit filter decides.
    User,
    /// The IME setting or committing marked text. Always accepted while the
    /// composition lasts, because rejecting marked text desyncs the IME. The
    /// edit filter sees the composition's net effect when it ends, through
    /// [`TextEditor::end_composition`].
    Composition,
}

/// An edit filter's answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditDecision {
    Accept,
    Reject,
    /// Apply this edit instead. Its range refers to the text before the
    /// proposed edit, like the proposed edit's own range.
    Replace(Edit),
}

type EditFilter = Box<dyn FnMut(&EditorState, &Edit) -> EditDecision>;
type SelectionFilter = Box<dyn FnMut(&EditorState, Selection) -> Selection>;

/// How many applied edits are kept for backends that have not caught up yet.
/// A backend further behind replaces its whole text instead.
const LOG_CAPACITY: usize = 64;

struct Inner {
    state: EditorState,
    /// Applied edits, each with the revision it produced, oldest first.
    log: VecDeque<(u64, Edit)>,
    /// Edits up to this revision have been dropped from `log`.
    log_floor: u64,
    /// The text the current composition replaced, for its net edit.
    composition_original: Option<String>,
    edit_filter: Option<EditFilter>,
    selection_filter: Option<SelectionFilter>,
}

impl Inner {
    /// Apply an edit that has already been accepted. Moves the caret to the
    /// end of the inserted text and records the edit for backends.
    fn apply(&mut self, edit: Edit) {
        edit.apply(&mut self.state.text);
        let caret = edit.range.start + edit.text.len();
        self.state.selection = Selection::caret(caret);
        self.state.revision += 1;
        self.log.push_back((self.state.revision, edit));
        while self.log.len() > LOG_CAPACITY {
            if let Some((revision, _)) = self.log.pop_front() {
                self.log_floor = revision;
            }
        }
    }

    fn clamp_selection(&self, selection: Selection) -> Selection {
        let text = &self.state.text;
        let clamp = |at: usize| text.floor_char_boundary(at.min(text.len()));
        Selection::new(clamp(selection.anchor), clamp(selection.focus))
    }
}

/// The source of truth for a text input's text, selection and composition.
///
/// Cheap to clone; clones share the model. Reading it from an effect (any of
/// the tracked accessors, or [`Signal::read`]) re-runs the effect on every
/// change.
#[derive(Clone)]
pub struct TextEditor {
    inner: Rc<RefCell<Inner>>,
    /// Holds the revision; marked dirty on every change.
    changed: StoredSignal<u64>,
}

impl TextEditor {
    pub fn new(ctx: &SetupContext, text: impl Into<String>) -> Self {
        Self::new_in(&ctx.scope(), text)
    }

    /// [`TextEditor::new`] outside a component's setup.
    pub fn new_in(scope: &ReactiveScope, text: impl Into<String>) -> Self {
        let text = text.into();
        let caret = text.len();
        Self {
            inner: Rc::new(RefCell::new(Inner {
                state: EditorState {
                    text,
                    selection: Selection::caret(caret),
                    composition: None,
                    revision: 0,
                },
                log: VecDeque::new(),
                log_floor: 0,
                composition_original: None,
                edit_filter: None,
                selection_filter: None,
            })),
            changed: scope.create_signal(0),
        }
    }

    /// Decide on every edit the user makes before it lands. The filter must
    /// not change the editor itself; it runs inside the native view's
    /// callback.
    pub fn with_edit_filter(
        self,
        filter: impl FnMut(&EditorState, &Edit) -> EditDecision + 'static,
    ) -> Self {
        self.inner.borrow_mut().edit_filter = Some(Box::new(filter));
        self
    }

    /// Decide on every selection the user makes. On AppKit this runs before
    /// the selection changes, on GTK straight after (the backend then moves
    /// the native selection to the answer). Not consulted during a
    /// composition.
    pub fn with_selection_filter(
        self,
        filter: impl FnMut(&EditorState, Selection) -> Selection + 'static,
    ) -> Self {
        self.inner.borrow_mut().selection_filter = Some(Box::new(filter));
        self
    }

    fn notify(&self) {
        let revision = self.inner.borrow().state.revision;
        self.changed.update(revision);
    }

    fn track(&self) {
        self.changed.read();
    }

    /// Read the state without copying it. Tracked.
    pub fn with_state<R>(&self, f: impl FnOnce(&EditorState) -> R) -> R {
        self.track();
        f(&self.inner.borrow().state)
    }

    /// Tracked.
    pub fn text(&self) -> String {
        self.with_state(|s| s.text.clone())
    }

    /// Tracked.
    pub fn selection(&self) -> Selection {
        self.with_state(|s| s.selection)
    }

    /// Tracked.
    pub fn composition(&self) -> Option<Range<usize>> {
        self.with_state(|s| s.composition.clone())
    }

    /// Change the text from the app. Not filtered. Ends any composition: the
    /// backend tells the IME before it applies the edit.
    pub fn edit(&self, edit: Edit) {
        {
            let mut inner = self.inner.borrow_mut();
            let edit = edit.clamped_to(&inner.state.text);
            inner.state.composition = None;
            inner.composition_original = None;
            inner.apply(edit);
        }
        self.notify();
    }

    /// Replace all of the text. Still a range edit, so views keep their state.
    pub fn set_text(&self, text: impl Into<String>) {
        let len = self.inner.borrow().state.text.len();
        self.edit(Edit::new(0..len, text));
    }

    /// Move the selection from the app. Not filtered.
    pub fn set_selection(&self, selection: impl Into<Selection>) {
        {
            let mut inner = self.inner.borrow_mut();
            let selection = inner.clamp_selection(selection.into());
            if inner.state.selection == selection {
                return;
            }
            inner.state.selection = selection;
            inner.state.revision += 1;
        }
        self.notify();
    }

    // ---- Backend API ------------------------------------------------------

    /// The current revision, untracked.
    pub fn revision(&self) -> u64 {
        self.inner.borrow().state.revision
    }

    /// Read the state without tracking it.
    pub fn with_state_untracked<R>(&self, f: impl FnOnce(&EditorState) -> R) -> R {
        f(&self.inner.borrow().state)
    }

    /// The edits applied after `revision`, oldest first, for a backend to
    /// replay. `None` if some were dropped: replace the whole text instead.
    pub fn changes_since(&self, revision: u64) -> Option<Vec<Edit>> {
        let inner = self.inner.borrow();
        if revision < inner.log_floor {
            return None;
        }
        Some(
            inner
                .log
                .iter()
                .filter(|(r, _)| *r > revision)
                .map(|(_, edit)| edit.clone())
                .collect(),
        )
    }

    /// A native view wants to apply `edit`. Returns the edit to apply instead
    /// (the same one if accepted), already applied to the model, or `None` if
    /// rejected. The backend lets the native edit through when the answer
    /// equals the proposal, and otherwise blocks it and applies the answer
    /// itself.
    pub fn propose_edit(&self, edit: Edit, origin: EditOrigin) -> Option<Edit> {
        let edit = edit.clamped_to(&self.inner.borrow().state.text);

        let composing = self.inner.borrow().state.composition.is_some();
        let decided = if origin == EditOrigin::Composition || composing {
            self.compose(edit.clone());
            Some(edit)
        } else {
            let decided = match self.run_edit_filter(&edit) {
                EditDecision::Accept => Some(edit),
                EditDecision::Reject => None,
                EditDecision::Replace(other) => {
                    Some(other.clamped_to(&self.inner.borrow().state.text))
                }
            };
            if let Some(edit) = &decided {
                self.inner.borrow_mut().apply(edit.clone());
            }
            decided
        };

        if decided.is_some() {
            self.notify();
        }
        decided
    }

    fn compose(&self, edit: Edit) {
        let mut inner = self.inner.borrow_mut();
        let inner = &mut *inner;
        let text = &inner.state.text;
        let composed = match inner.state.composition.clone() {
            None => {
                inner.composition_original = Some(text[edit.range.clone()].to_owned());
                edit.range.clone()
            }
            Some(composition) => {
                // Text the edit reaches outside the composition joins what
                // the composition replaced.
                let original = inner.composition_original.get_or_insert_default();
                if edit.range.start < composition.start {
                    original.insert_str(0, &text[edit.range.start..composition.start]);
                }
                if edit.range.end > composition.end {
                    original.push_str(&text[composition.end..edit.range.end]);
                }
                composition.start.min(edit.range.start)..composition.end.max(edit.range.end)
            }
        };
        let end = composed.end + edit.text.len() - edit.range.len();
        inner.apply(edit);
        inner.state.composition = Some(composed.start..end);
    }

    /// The IME committed or cancelled its marked text. The edit filter now
    /// sees the composition's net edit. Returns a correction to apply to the
    /// native text (already applied to the model) if the filter did not
    /// accept it. Ending a composition is a change either way: the revision
    /// moves and observers are notified.
    pub fn end_composition(&self) -> Option<Edit> {
        let (composition, original) = {
            let mut inner = self.inner.borrow_mut();
            let composition = inner.state.composition.take()?;
            let original = inner.composition_original.take().unwrap_or_default();
            (composition, original)
        };

        // The composition's net effect, against the text before it began.
        let (before, net) = {
            let inner = self.inner.borrow();
            let text = &inner.state.text;
            let mut before = text.clone();
            before.replace_range(composition.clone(), &original);
            let net = Edit::new(
                composition.start..composition.start + original.len(),
                &text[composition.clone()],
            );
            (before, net)
        };

        // The composition ended with nothing to correct: only it changed.
        let cleared = || {
            self.inner.borrow_mut().state.revision += 1;
            self.notify();
            None
        };

        if net.is_noop(&before) {
            return cleared();
        }

        let decision = {
            let mut inner = self.inner.borrow_mut();
            let mut filter = inner.edit_filter.take();
            drop(inner);
            let decision = filter.as_mut().map_or(EditDecision::Accept, |filter| {
                let inner = self.inner.borrow();
                let state = EditorState {
                    text: before.clone(),
                    selection: Selection::caret(net.range.start),
                    composition: None,
                    revision: inner.state.revision,
                };
                filter(&state, &net)
            });
            self.inner.borrow_mut().edit_filter = filter;
            decision
        };

        // The caret goes after what the filter let in, as it would after
        // any accepted edit, not merely after the characters that differ.
        let (wanted, caret) = match decision {
            EditDecision::Accept => return cleared(),
            EditDecision::Reject => (before, net.range.start),
            EditDecision::Replace(other) => {
                let other = other.clamped_to(&before);
                let mut wanted = before;
                other.apply(&mut wanted);
                (wanted, other.range.start + other.text.len())
            }
        };

        let correction = {
            let mut inner = self.inner.borrow_mut();
            let correction = diff(&inner.state.text, &wanted);
            inner.apply(correction.clone());
            inner.state.selection = Selection::caret(caret);
            correction
        };
        self.notify();
        Some(correction)
    }

    fn run_edit_filter(&self, edit: &Edit) -> EditDecision {
        let mut filter = self.inner.borrow_mut().edit_filter.take();
        let decision = filter.as_mut().map_or(EditDecision::Accept, |filter| {
            filter(&self.inner.borrow().state, edit)
        });
        self.inner.borrow_mut().edit_filter = filter;
        decision
    }

    /// A native view wants to select `selection`. Returns the selection to
    /// show, already stored in the model.
    pub fn propose_selection(&self, selection: Selection) -> Selection {
        let selection = self.inner.borrow().clamp_selection(selection);
        let composing = self.inner.borrow().state.composition.is_some();

        let decided = if composing {
            selection
        } else {
            let mut filter = self.inner.borrow_mut().selection_filter.take();
            let decided = filter.as_mut().map_or(selection, |filter| {
                filter(&self.inner.borrow().state, selection)
            });
            self.inner.borrow_mut().selection_filter = filter;
            self.inner.borrow().clamp_selection(decided)
        };

        let changed = {
            let mut inner = self.inner.borrow_mut();
            if inner.state.selection != decided {
                inner.state.selection = decided;
                inner.state.revision += 1;
                true
            } else {
                false
            }
        };
        if changed {
            self.notify();
        }
        decided
    }
}

impl Signal for TextEditor {
    type Value = EditorState;

    fn read(&self) -> EditorState {
        self.with_state(EditorState::clone)
    }
}

/// The single edit that turns `from` into `to`: everything between their
/// common prefix and common suffix.
fn diff(from: &str, to: &str) -> Edit {
    let prefix = from
        .char_indices()
        .zip(to.chars())
        .find(|((_, a), b)| a != b)
        .map_or(from.len().min(to.len()), |((i, _), _)| i);
    let prefix = to.floor_char_boundary(prefix);

    let suffix = from[prefix..]
        .chars()
        .rev()
        .zip(to[prefix..].chars().rev())
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len_utf8())
        .sum::<usize>();

    Edit::new(prefix..from.len() - suffix, &to[prefix..to.len() - suffix])
}

#[cfg(test)]
mod tests {
    #[test]
    fn edit_between_finds_the_changed_middle() {
        use super::Edit;
        assert_eq!(Edit::between("abc", "abc"), None);
        assert_eq!(Edit::between("abc", "abXc"), Some(Edit::new(2..2, "X")));
        assert_eq!(Edit::between("aaa", "aaaa"), Some(Edit::new(3..3, "a")));
        assert_eq!(Edit::between("abc", ""), Some(Edit::new(0..3, "")));
        assert_eq!(Edit::between("héllo", "hëllo"), Some(Edit::new(1..3, "ë")));
        assert_eq!(Edit::between("ni", "你"), Some(Edit::new(0..2, "你")));
    }

    use super::*;

    fn editor(text: &str) -> (ReactiveScope, TextEditor) {
        let scope = ReactiveScope::new();
        let editor = TextEditor::new_in(&scope, text);
        (scope, editor)
    }

    fn text(editor: &TextEditor) -> String {
        editor.with_state_untracked(|s| s.text.clone())
    }

    #[test]
    fn accepted_user_edit_moves_the_caret() {
        let (_scope, editor) = editor("hello");
        let edit = Edit::insert(5, " world");
        assert_eq!(
            editor.propose_edit(edit.clone(), EditOrigin::User),
            Some(edit)
        );
        assert_eq!(text(&editor), "hello world");
        assert_eq!(
            editor.with_state_untracked(|s| s.selection),
            Selection::caret(11)
        );
    }

    #[test]
    fn filter_can_reject_and_replace() {
        let (_scope, editor) = editor("ab");
        let editor = editor.with_edit_filter(|_, edit| {
            if edit.text.chars().any(|c| c.is_ascii_digit()) {
                EditDecision::Reject
            } else if edit.text.chars().any(|c| c.is_lowercase()) {
                EditDecision::Replace(Edit::new(edit.range.clone(), edit.text.to_uppercase()))
            } else {
                EditDecision::Accept
            }
        });

        assert_eq!(
            editor.propose_edit(Edit::insert(2, "1"), EditOrigin::User),
            None
        );
        assert_eq!(text(&editor), "ab");
        assert_eq!(editor.revision(), 0);

        assert_eq!(
            editor.propose_edit(Edit::insert(2, "c"), EditOrigin::User),
            Some(Edit::insert(2, "C"))
        );
        assert_eq!(text(&editor), "abC");
    }

    #[test]
    fn edits_snap_to_char_boundaries() {
        let (_scope, editor) = editor("é");
        editor.propose_edit(Edit::insert(1, "x"), EditOrigin::User);
        assert_eq!(text(&editor), "xé");
        editor.propose_edit(Edit::delete(0..99), EditOrigin::User);
        assert_eq!(text(&editor), "");
    }

    #[test]
    fn changes_since_replays_and_reports_gaps() {
        let (_scope, editor) = editor("");
        editor.edit(Edit::insert(0, "a"));
        let seen = editor.revision();
        editor.edit(Edit::insert(1, "b"));
        editor.set_selection(Selection::caret(0));
        editor.edit(Edit::insert(0, "c"));
        assert_eq!(
            editor.changes_since(seen),
            Some(vec![Edit::insert(1, "b"), Edit::insert(0, "c")])
        );
        assert_eq!(editor.changes_since(editor.revision()), Some(vec![]));

        for _ in 0..LOG_CAPACITY {
            editor.edit(Edit::insert(0, "x"));
        }
        assert_eq!(editor.changes_since(seen), None);
    }

    #[test]
    fn composition_is_accepted_then_filtered_as_a_whole() {
        let (_scope, editor) = editor("ab");
        let editor = editor.with_edit_filter(|state, edit| {
            if state.text.len() - edit.range.len() + edit.text.len() > 6 {
                EditDecision::Reject
            } else {
                EditDecision::Accept
            }
        });

        // Marked text grows past the limit: accepted while composing.
        editor.propose_edit(Edit::insert(2, "n"), EditOrigin::Composition);
        editor.propose_edit(Edit::new(2..3, "ni"), EditOrigin::Composition);
        editor.propose_edit(Edit::new(2..4, "你好呀"), EditOrigin::Composition);
        assert_eq!(text(&editor), "ab你好呀");
        assert_eq!(editor.composition(), Some(2..11));

        // Committed: the net edit inserts 9 bytes, so the filter rejects it.
        assert_eq!(editor.end_composition(), Some(Edit::delete(2..11)));
        assert_eq!(text(&editor), "ab");
        assert_eq!(editor.composition(), None);
    }

    #[test]
    fn accepted_composition_needs_no_correction() {
        let (_scope, editor) = editor("ab");
        let editor = editor.with_edit_filter(|_, _| EditDecision::Accept);
        editor.propose_edit(Edit::new(1..2, "k"), EditOrigin::Composition);
        editor.propose_edit(Edit::new(1..2, "か"), EditOrigin::Composition);
        assert_eq!(editor.end_composition(), None);
        assert_eq!(text(&editor), "aか");
    }

    #[test]
    fn ending_a_composition_notifies_without_a_correction() {
        let (_scope, editor) = editor("ab");
        editor.propose_edit(Edit::new(1..2, "k"), EditOrigin::Composition);
        let composing = editor.revision();
        assert_eq!(editor.end_composition(), None);
        assert_eq!(editor.composition(), None);
        assert!(editor.revision() > composing);
        assert_eq!(editor.changed.read(), editor.revision());

        // Cancelled: the net edit is a no-op, but the composition still ends.
        editor.propose_edit(Edit::new(1..2, "x"), EditOrigin::Composition);
        editor.propose_edit(Edit::new(1..2, "k"), EditOrigin::Composition);
        let composing = editor.revision();
        assert_eq!(editor.end_composition(), None);
        assert!(editor.revision() > composing);
        assert_eq!(editor.changed.read(), editor.revision());
    }

    #[test]
    fn composition_replace_is_diffed_against_the_composed_text() {
        let (_scope, editor) = editor("x");
        let editor = editor.with_edit_filter(|_, edit| {
            EditDecision::Replace(Edit::new(edit.range.clone(), format!("[{}]", edit.text)))
        });
        editor.propose_edit(Edit::insert(1, "日本"), EditOrigin::Composition);
        assert_eq!(editor.end_composition(), Some(Edit::new(1..7, "[日本]")));
        assert_eq!(text(&editor), "x[日本]");
    }

    #[test]
    fn corrected_composition_leaves_the_caret_after_it() {
        // A composition committed with a trailing space, upper-cased by the
        // filter: the correction only touches "z", but the caret belongs
        // after the space.
        let (_scope, editor) = editor("");
        let editor = editor.with_edit_filter(|_, edit| {
            EditDecision::Replace(Edit::new(edit.range.clone(), edit.text.to_uppercase()))
        });
        editor.propose_edit(Edit::insert(0, "z"), EditOrigin::Composition);
        editor.propose_edit(Edit::new(0..1, "z "), EditOrigin::User);
        assert_eq!(editor.end_composition(), Some(Edit::new(0..1, "Z")));
        assert_eq!(text(&editor), "Z ");
        assert_eq!(editor.selection(), Selection::caret(2));

        let (_scope2, editor) = self::editor("ab");
        let editor = editor.with_edit_filter(|_, _| EditDecision::Reject);
        editor.propose_edit(Edit::insert(1, "xy"), EditOrigin::Composition);
        editor.end_composition();
        assert_eq!(text(&editor), "ab");
        assert_eq!(editor.selection(), Selection::caret(1));
    }

    #[test]
    fn selection_filter_runs_outside_composition() {
        let (_scope, editor) = editor("hello");
        let editor = editor.with_selection_filter(|_, s| Selection::caret(s.focus.min(2)));
        assert_eq!(
            editor.propose_selection(Selection::new(0, 4)),
            Selection::caret(2)
        );
        editor.propose_edit(Edit::insert(5, "x"), EditOrigin::Composition);
        assert_eq!(
            editor.propose_selection(Selection::new(0, 4)),
            Selection::new(0, 4)
        );
    }

    #[test]
    fn programmatic_edit_ends_composition() {
        let (_scope, editor) = editor("");
        editor.propose_edit(Edit::insert(0, "k"), EditOrigin::Composition);
        editor.set_text("done");
        assert_eq!(editor.composition(), None);
        assert_eq!(editor.end_composition(), None);
        assert_eq!(text(&editor), "done");
    }

    #[test]
    fn diff_finds_the_changed_middle() {
        assert_eq!(diff("abc", "abc"), Edit::new(3..3, ""));
        assert_eq!(diff("abc", "axc"), Edit::new(1..2, "x"));
        assert_eq!(diff("aaa", "aaaa"), Edit::new(3..3, "a"));
        assert_eq!(diff("éa", "èa"), Edit::new(0..2, "è"));
    }
}
