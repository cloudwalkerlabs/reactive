package io.cloudwalkerlabs.reactive;

import android.content.Context;
import android.text.Editable;
import android.text.InputFilter;
import android.text.InputType;
import android.text.SpannableStringBuilder;
import android.text.method.PasswordTransformationMethod;
import android.text.Spanned;
import android.view.Gravity;
import android.view.KeyEvent;
import android.view.inputmethod.BaseInputConnection;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputMethodManager;
import android.widget.EditText;

/**
 * An EditText whose text belongs to a Rust {@code TextEditor}.
 *
 * <p>Its {@link Editable} runs any native {@link InputFilter}s on user and IME
 * edits first and then asks Rust about every {@code replace()}, the call that
 * typing, deleting, pasting and the input method all end up in, before it
 * lands. Rust accepts the edit, or rejects it and possibly applies another one
 * through {@link #applyEdit}. Edits replayed from Rust bypass native filters so
 * the model stays the single source of truth and never diverges from the view.
 * The text stays here, so the text system reads characters without crossing
 * JNI.
 *
 * <p>Selection changes are proposed straight after they happen, and Rust puts
 * back its own choice if it differs. A composition ends when a batch edit
 * finishes with no composing span left. Undo is swallowed.
 */
public final class ReactiveEditText extends EditText {
    /** Owned by Rust; zero once released. */
    private long handle;

    /** Set while Rust changes the text or selection itself. */
    private boolean applying;
    private boolean readOnly;

    public ReactiveEditText(Context context, long handle) {
        super(context);
        setEditableFactory(
                new Editable.Factory() {
                    @Override
                    public Editable newEditable(CharSequence source) {
                        return new ReactiveEditable(source);
                    }
                });
        setGravity(Gravity.TOP | Gravity.START);
        // Recreate the text with the factory above, then start forwarding.
        applying = true;
        setText("", BufferType.EDITABLE);
        applying = false;
        this.handle = handle;
    }

    /** Applies an edit Rust has already made to its model. */
    public void applyEdit(int start, int end, String text) {
        boolean was = applying;
        applying = true;
        getText().replace(start, end, text);
        applying = was;
    }

    /** Shows a selection Rust has already stored. */
    public void applySelection(int start, int end) {
        boolean was = applying;
        applying = true;
        setSelection(start, end);
        applying = was;
    }

    public void setInputFocused(boolean focused) {
        InputMethodManager input = getContext().getSystemService(InputMethodManager.class);
        if (focused) {
            if (requestFocus() && !readOnly && input != null) {
                input.showSoftInput(this, InputMethodManager.SHOW_IMPLICIT);
            }
        } else if (hasFocus()) {
            if (input != null) {
                input.hideSoftInputFromWindow(getWindowToken(), 0);
            }
            clearFocus();
        }
    }

    public void setInputAccess(boolean enabled, boolean readOnly) {
        if (!enabled && hasFocus()) {
            setInputFocused(false);
        }
        setEnabled(enabled);
        if (this.readOnly == readOnly) {
            return;
        }
        this.readOnly = readOnly;
        setShowSoftInputOnFocus(!readOnly);
        if (hasFocus()) {
            InputMethodManager input = getContext().getSystemService(InputMethodManager.class);
            if (input != null) {
                if (readOnly) {
                    input.hideSoftInputFromWindow(getWindowToken(), 0);
                }
                input.restartInput(this);
            }
        }
    }

    public void setInputHint(int hint) {
        int textFlags = getInputType() & InputType.TYPE_MASK_FLAGS;
        int inputType;
        switch (hint) {
            case 1:
                inputType = InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS | textFlags;
                break;
            case 2:
                inputType = InputType.TYPE_CLASS_NUMBER;
                break;
            case 3:
                inputType = InputType.TYPE_CLASS_NUMBER | InputType.TYPE_NUMBER_FLAG_DECIMAL;
                break;
            case 4:
                inputType = InputType.TYPE_CLASS_PHONE;
                break;
            case 5:
                inputType = InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_URI | textFlags;
                break;
            default:
                return;
        }
        // Keep the current KeyListener. This is an IME hint, not a filter.
        setRawInputType(inputType);
    }

    public void setInputSingleLine(int action) {
        setSingleLine(true);
        setImeOptions(action);
        setOnEditorActionListener((view, actionId, event) -> {
            if (!isEnabled() || readOnly || handle == 0) {
                return false;
            }
            if (event == null || event.getKeyCode() == KeyEvent.KEYCODE_ENTER
                    || event.getKeyCode() == KeyEvent.KEYCODE_NUMPAD_ENTER) {
                if (event == null || (event.getAction() == KeyEvent.ACTION_DOWN
                        && event.getRepeatCount() == 0)) {
                    nativeSubmit(handle);
                }
                return actionId != EditorInfo.IME_ACTION_NONE || event != null;
            }
            return false;
        });
    }

    @Override
    public boolean onCheckIsTextEditor() {
        return !readOnly && super.onCheckIsTextEditor();
    }

    @Override
    protected void onFocusChanged(boolean focused, int direction, android.graphics.Rect previous) {
        super.onFocusChanged(focused, direction, previous);
        if (handle != 0) {
            nativeFocusChanged(handle, focused);
        }
    }

    public void setSecureInput() {
        setRawInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_PASSWORD);
        setTransformationMethod(PasswordTransformationMethod.getInstance());
    }

    /**
     * Rust is about to replay app edits. Any composition refers to the old
     * text, so drop it and make the input method start over.
     */
    public void beginAppEdits() {
        Editable text = getText();
        if (BaseInputConnection.getComposingSpanStart(text) != -1) {
            BaseInputConnection.removeComposingSpans(text);
            InputMethodManager imm = getContext().getSystemService(InputMethodManager.class);
            if (imm != null) {
                imm.restartInput(this);
            }
        }
    }

    /** Frees the Rust state; later events are ignored. */
    public void release() {
        long h = handle;
        handle = 0;
        if (h != 0) {
            nativeRelease(h);
        }
    }

    @Override
    protected void onSelectionChanged(int start, int end) {
        super.onSelectionChanged(start, end);
        if (handle != 0 && !applying) {
            nativeSelectionChanged(handle, start, end);
        }
    }

    @Override
    public void onEndBatchEdit() {
        super.onEndBatchEdit();
        if (handle != 0 && !applying) {
            boolean composing = BaseInputConnection.getComposingSpanStart(getText()) != -1;
            nativeEndBatchEdit(handle, composing);
        }
    }

    @Override
    public boolean onTextContextMenuItem(int id) {
        // Undo would replay edits behind the editor's back.
        if (id == android.R.id.undo || id == android.R.id.redo) {
            return true;
        }
        return super.onTextContextMenuItem(id);
    }

    private static boolean isComposing(CharSequence text, int start, int end) {
        if (!(text instanceof Spanned)) {
            return false;
        }
        Spanned spanned = (Spanned) text;
        for (Object span : spanned.getSpans(start, end, Object.class)) {
            if ((spanned.getSpanFlags(span) & Spanned.SPAN_COMPOSING) != 0) {
                return true;
            }
        }
        return false;
    }

    private static final InputFilter[] NO_FILTERS = new InputFilter[0];

    private final class ReactiveEditable extends SpannableStringBuilder {
        private final boolean constructed;
        private InputFilter[] filters = NO_FILTERS;

        ReactiveEditable(CharSequence source) {
            super(source);
            constructed = true;
        }

        @Override
        public void setFilters(InputFilter[] filters) {
            if (filters == null) {
                throw new IllegalArgumentException();
            }
            this.filters = filters;
            // Keep the superclass filter list empty so super.replace() never
            // mutates a replacement Rust already approved or replayed.
            super.setFilters(NO_FILTERS);
        }

        @Override
        public InputFilter[] getFilters() {
            return filters != null ? filters : NO_FILTERS;
        }

        @Override
        public SpannableStringBuilder replace(
                int st, int en, CharSequence source, int start, int end) {
            // The superclass constructor runs before the fields are usable, and
            // app edits are already in the model.
            if (!constructed || handle == 0 || applying) {
                return super.replace(st, en, source, start, end);
            }
            if (readOnly || !isEnabled()) {
                return this;
            }
            // Run native InputFilters before proposing to Rust so both sides
            // see and record the exact same replacement.
            for (InputFilter filter : filters) {
                CharSequence repl = filter.filter(source, start, end, this, st, en);
                if (repl != null) {
                    source = repl;
                    start = 0;
                    end = repl.length();
                }
            }
            if (st == en && start == end) {
                return this;
            }
            String text = source.subSequence(start, end).toString();
            if (nativeReplace(handle, st, en, text, isComposing(source, start, end))) {
                return super.replace(st, en, source, start, end);
            }
            return this;
        }
    }

    /** Returns whether to let the edit through unchanged. */
    private static native boolean nativeReplace(
            long handle, int start, int end, String text, boolean composing);

    private static native void nativeSelectionChanged(long handle, int start, int end);

    private static native void nativeEndBatchEdit(long handle, boolean composing);

    private static native void nativeFocusChanged(long handle, boolean focused);

    private static native void nativeSubmit(long handle);

    private static native void nativeRelease(long handle);
}
