package dev.peersus.app;

import android.content.Context;
import android.text.InputType;
import android.text.TextUtils;
import android.view.KeyEvent;
import android.view.View;
import android.view.inputmethod.BaseInputConnection;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.ExtractedText;
import android.view.inputmethod.ExtractedTextRequest;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputMethodManager;

/**
 * The editor view a NativeActivity lacks. The interface is drawn by Rust; this invisible view only gives the input method an
 * InputConnection, so that composition, whole-word commits, the keyboard's clipboard panel and its editing menu reach the focused
 * field. What the keyboard does is passed to Rust at once, and Rust's field edits it like any other key. The kind of editor (see
 * {@link #setEditor}) is decided there from the focused field's role.
 *
 * As an Android text field does, it tells the keyboard what the field holds: Rust tells this view the focused field's text, selection
 * and composition whenever they change ({@link #setState}), and the keyboard reads them back here (the text around the cursor, the
 * selection) and is told of each change. A keyboard that is not told corrects and selects blind: it took text away that it believed
 * it had typed. Rust never tells the text of a secret field; that field is empty here.
 */
final class TextInputTarget extends View {
    // The kinds Rust sends, in text_input.rs.
    private static final int NONE = 0, TEXT = 1, MULTILINE = 2, SECRET = 3, SEARCH = 4, ADDRESS = 5, EMAIL = 6, NUMBER = 7, PHONE = 8;
    // The actions Rust understands, in text_input.rs.
    private static final int ENTER = 0, SELECT_ALL = 1, COPY = 2, CUT = 3, PASTE = 4;
    // The cursor keys Rust understands, in text_input.rs.
    private static final int LEFT = 0, RIGHT = 1, UP = 2, DOWN = 3, HOME = 4, END = 5;

    static native void compose(String text);
    static native void commit(String text);
    static native void action(int action);
    static native void reveal();
    static native void delete(int before, int after);
    static native void select(int anchor, int cursor);
    static native void composeRegion(int from, int to);
    static native void cursor(int key, boolean shift, boolean control);
    static native void finish();

    private int keyboardHeight = -1;
    private final Runnable revealOnce = TextInputTarget::reveal;

    // What the focused field holds, as Rust last told it. UTF-16 units, as a CharSequence counts.
    private String text = "";
    private int anchor, cursor;
    private int composeFrom = -1, composeTo = -1;
    // The keyboard asked to be told of every change of the text (an extracted-text monitor): the token it gave.
    private int monitor = -1;

    /**
     * The keyboard's height as the window insets say it; it changes on every frame of its animation. Once it has stopped changing,
     * the focused field is scrolled into view, once: each reveal scrolls by a relative amount, so repeating it before the interface
     * has laid out again would scroll past the field.
     */
    void keyboardInsetChanged(int height) {
        if (height == keyboardHeight) return;
        keyboardHeight = height;
        removeCallbacks(revealOnce);
        if (height > 0) postDelayed(revealOnce, 250);
    }

    private int editor = NONE;

    TextInputTarget(Context context) {
        super(context);
        setFocusable(true);
        setFocusableInTouchMode(true);
    }

    /**
     * Called on the UI thread. NONE gives the keyboard up; any other kind takes it, restarting input when the kind changed. The keyboard
     * is shown when a field takes it, or when {@code show} asks again (the focused field pressed again), never because the same field
     * was told again: a page drawn again many times a second would otherwise bring back a keyboard the person closed with Back.
     */
    void setEditor(int kind, boolean show) {
        InputMethodManager input = getContext().getSystemService(InputMethodManager.class);
        if (kind == NONE) {
            editor = NONE;
            input.hideSoftInputFromWindow(getWindowToken(), 0);
            return;
        }
        boolean changed = kind != editor || !hasFocus();
        editor = kind;
        if (!hasFocus()) requestFocus();
        if (changed) {
            monitor = -1;
            input.restartInput(this);
        }
        if (changed || show) input.showSoftInput(this, 0);
    }

    /** Called on the UI thread with what the focused field now holds; the keyboard is told of the change, as an EditText tells it. */
    void setState(String text, int anchor, int cursor, int composeFrom, int composeTo) {
        String value = text == null ? "" : text;
        int length = value.length();
        boolean textChanged = !value.equals(this.text);
        this.text = value;
        this.anchor = clamp(anchor, length);
        this.cursor = clamp(cursor, length);
        boolean composing = composeFrom >= 0 && composeTo >= composeFrom && composeTo <= length;
        this.composeFrom = composing ? composeFrom : -1;
        this.composeTo = composing ? composeTo : -1;
        if (editor == NONE) return;
        InputMethodManager input = getContext().getSystemService(InputMethodManager.class);
        if (textChanged && monitor >= 0) input.updateExtractedText(this, monitor, extracted());
        // Anchor first and cursor second, unsorted, as an EditText reports them: a selection made leftwards keeps its moving end.
        input.updateSelection(this, this.anchor, this.cursor, this.composeFrom, this.composeTo);
    }

    private static int clamp(int value, int length) { return Math.max(0, Math.min(value, length)); }
    private int selectionStart() { return Math.min(anchor, cursor); }
    private int selectionEnd() { return Math.max(anchor, cursor); }

    private ExtractedText extracted() {
        ExtractedText extracted = new ExtractedText();
        extracted.text = text;
        extracted.startOffset = 0;
        extracted.partialStartOffset = -1;
        extracted.partialEndOffset = -1;
        extracted.selectionStart = anchor;
        extracted.selectionEnd = cursor;
        extracted.flags = editor == MULTILINE ? 0 : ExtractedText.FLAG_SINGLE_LINE;
        return extracted;
    }

    @Override public boolean onCheckIsTextEditor() { return editor != NONE; }

    @Override public InputConnection onCreateInputConnection(EditorInfo info) {
        if (editor == NONE) return null;
        info.inputType = inputType(editor);
        info.imeOptions = EditorInfo.IME_FLAG_NO_FULLSCREEN | EditorInfo.IME_FLAG_NO_EXTRACT_UI
                | (editor == SEARCH ? EditorInfo.IME_ACTION_SEARCH : editor == MULTILINE ? EditorInfo.IME_ACTION_NONE : EditorInfo.IME_ACTION_DONE)
                | (editor == SECRET ? EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING : 0);
        // Where the keyboard starts: the selection the field has now.
        info.initialSelStart = anchor;
        info.initialSelEnd = cursor;
        info.initialCapsMode = TextUtils.getCapsMode(text, selectionStart(), info.inputType);
        return new Connection(this);
    }

    private static int inputType(int kind) {
        switch (kind) {
            case SECRET: return InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_PASSWORD;
            case MULTILINE: return InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_MULTI_LINE;
            case ADDRESS: return InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_URI;
            case EMAIL: return InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS;
            case NUMBER: return InputType.TYPE_CLASS_NUMBER;
            case PHONE: return InputType.TYPE_CLASS_PHONE;
            default: return InputType.TYPE_CLASS_TEXT;
        }
    }

    /**
     * Forwards each editing call, and answers what the keyboard asks of the field from what Rust last told. The word being composed
     * is the field's: finishing it keeps what the field holds, never a copy kept here that the field may have dropped since.
     */
    private final class Connection extends BaseInputConnection {
        Connection(View view) { super(view, false); }

        @Override public boolean setComposingText(CharSequence text, int cursor) {
            compose(text.toString());
            return true;
        }

        @Override public boolean commitText(CharSequence text, int cursor) {
            commit(text.toString());
            return true;
        }

        @Override public boolean finishComposingText() {
            finish();
            return true;
        }

        @Override public boolean deleteSurroundingText(int before, int after) {
            delete(before, after);
            return true;
        }

        @Override public boolean deleteSurroundingTextInCodePoints(int before, int after) {
            delete(before, after);
            return true;
        }

        @Override public CharSequence getTextBeforeCursor(int length, int flags) {
            int end = selectionStart();
            return text.substring(Math.max(0, end - Math.max(0, length)), end);
        }

        @Override public CharSequence getTextAfterCursor(int length, int flags) {
            int start = selectionEnd();
            return text.substring(start, Math.min(text.length(), start + Math.max(0, length)));
        }

        @Override public CharSequence getSelectedText(int flags) {
            return anchor == cursor ? null : text.substring(selectionStart(), selectionEnd());
        }

        @Override public int getCursorCapsMode(int modes) {
            return TextUtils.getCapsMode(text, selectionStart(), modes);
        }

        @Override public ExtractedText getExtractedText(ExtractedTextRequest request, int flags) {
            if ((flags & InputConnection.GET_EXTRACTED_TEXT_MONITOR) != 0 && request != null) monitor = request.token;
            return extracted();
        }

        @Override public boolean setSelection(int start, int end) {
            if (start < 0 || end < 0 || start > text.length() || end > text.length()) return true;
            select(start, end);
            return true;
        }

        @Override public boolean setComposingRegion(int start, int end) {
            int from = Math.min(start, end), to = Math.max(start, end);
            if (from < 0 || to > text.length()) return true;
            composeRegion(from, to);
            return true;
        }

        @Override public boolean performEditorAction(int code) {
            action(ENTER);
            return true;
        }

        @Override public boolean performContextMenuAction(int id) {
            if (id == android.R.id.selectAll) action(SELECT_ALL);
            else if (id == android.R.id.copy) action(COPY);
            else if (id == android.R.id.cut) action(CUT);
            else if (id == android.R.id.paste || id == android.R.id.pasteAsPlainText) action(PASTE);
            else return false;
            return true;
        }

        @Override public boolean sendKeyEvent(KeyEvent event) {
            int code = event.getKeyCode();
            int key = cursorKey(code);
            if (event.getAction() == KeyEvent.ACTION_DOWN) {
                switch (code) {
                    case KeyEvent.KEYCODE_DEL: delete(1, 0); return true;
                    case KeyEvent.KEYCODE_FORWARD_DEL: delete(0, 1); return true;
                    case KeyEvent.KEYCODE_ENTER: action(ENTER); return true;
                    default: break;
                }
                // The keyboard's cursor keys and its select mode, which holds shift while they move.
                if (key >= 0) {
                    cursor(key, event.isShiftPressed(), event.isCtrlPressed());
                    return true;
                }
            } else if (event.getAction() == KeyEvent.ACTION_UP) {
                switch (code) {
                    case KeyEvent.KEYCODE_DEL: case KeyEvent.KEYCODE_FORWARD_DEL: case KeyEvent.KEYCODE_ENTER: return true;
                    default: break;
                }
                if (key >= 0) return true;
            }
            return super.sendKeyEvent(event);
        }
    }

    private static int cursorKey(int code) {
        switch (code) {
            case KeyEvent.KEYCODE_DPAD_LEFT: return LEFT;
            case KeyEvent.KEYCODE_DPAD_RIGHT: return RIGHT;
            case KeyEvent.KEYCODE_DPAD_UP: return UP;
            case KeyEvent.KEYCODE_DPAD_DOWN: return DOWN;
            case KeyEvent.KEYCODE_MOVE_HOME: return HOME;
            case KeyEvent.KEYCODE_MOVE_END: return END;
            default: return -1;
        }
    }
}
