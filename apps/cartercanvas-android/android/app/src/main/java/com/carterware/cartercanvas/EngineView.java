package com.carterware.cartercanvas;

import android.content.Context;
import android.os.Build;
import android.text.InputType;
import android.view.InputDevice;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.SurfaceHolder;
import android.view.SurfaceView;
import android.view.inputmethod.BaseInputConnection;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputMethodManager;

/**
 * The engine's drawing surface. Turns fingers, stylus, mouse and the on-screen keyboard into
 * engine input; positions are in points (pixels / density), times on the {@code System.nanoTime}
 * clock the frame loop uses.
 */
final class EngineView extends SurfaceView implements SurfaceHolder.Callback {
    /** {@code Keyboard} kinds from the engine (callbacks.rs). */
    static final int KEYBOARD_HIDDEN = 0, KEYBOARD_TEXT = 1, KEYBOARD_NUMBERS = 2, KEYBOARD_LINES = 3;

    private final MainActivity activity;
    private int keyboard = KEYBOARD_HIDDEN;
    private int mouseButtons;

    EngineView(MainActivity activity) {
        super(activity);
        this.activity = activity;
        getHolder().addCallback(this);
        setFocusable(true);
        setFocusableInTouchMode(true);
        requestFocus();
    }

    // ---- surface ---------------------------------------------------------------------------

    @Override
    public void surfaceCreated(SurfaceHolder holder) {}

    /** The engine draws into the current surface. */
    private boolean surfaceAttached;

    @Override
    public void surfaceChanged(SurfaceHolder holder, int format, int width, int height) {
        if (!holder.getSurface().isValid()) return;
        if (surfaceAttached) {
            activity.surfaceResized(width, height);
        } else {
            activity.surfaceAvailable(holder.getSurface(), width, height);
            surfaceAttached = activity.app != 0;
        }
    }

    @Override
    public void surfaceDestroyed(SurfaceHolder holder) {
        surfaceAttached = false;
        activity.surfaceGone();
    }

    // ---- touch, stylus, mouse --------------------------------------------------------------

    private float points(float px) {
        return px / activity.scale();
    }

    private static boolean isMouse(MotionEvent e, int index) {
        return e.getToolType(index) == MotionEvent.TOOL_TYPE_MOUSE || e.isFromSource(InputDevice.SOURCE_MOUSE);
    }

    private static boolean isStylus(MotionEvent e, int index) {
        int tool = e.getToolType(index);
        return tool == MotionEvent.TOOL_TYPE_STYLUS || tool == MotionEvent.TOOL_TYPE_ERASER;
    }

    @Override
    public boolean onTouchEvent(MotionEvent e) {
        long app = activity.app;
        if (app == 0) return true;
        if (e.getPointerCount() > 0 && isMouse(e, 0)) {
            mouse(app, e);
            activity.scheduleFrame();
            return true;
        }
        int action = e.getActionMasked();
        int actionIndex = e.getActionIndex();
        int pointers = e.getPointerCount();
        int history = action == MotionEvent.ACTION_MOVE ? e.getHistorySize() : 0;
        double[] samples = new double[(history + 1) * pointers * Native.TOUCH_FIELDS];
        int n = 0;
        for (int h = 0; h < history; h++) {
            double time = Build.VERSION.SDK_INT >= 34 ? e.getHistoricalEventTimeNanos(h) / 1e9 : e.getHistoricalEventTime(h) / 1e3;
            for (int i = 0; i < pointers; i++) {
                n = put(samples, n, e, i, 1, time,
                        e.getHistoricalX(i, h), e.getHistoricalY(i, h), e.getHistoricalPressure(i, h),
                        e.getHistoricalAxisValue(MotionEvent.AXIS_TILT, i, h), e.getHistoricalOrientation(i, h));
            }
        }
        double time = Build.VERSION.SDK_INT >= 34 ? e.getEventTimeNanos() / 1e9 : e.getEventTime() / 1e3;
        for (int i = 0; i < pointers; i++) {
            int phase;
            switch (action) {
                case MotionEvent.ACTION_DOWN:
                    phase = 0;
                    break;
                case MotionEvent.ACTION_POINTER_DOWN:
                    phase = i == actionIndex ? 0 : 1;
                    break;
                case MotionEvent.ACTION_UP:
                    phase = 2;
                    break;
                case MotionEvent.ACTION_POINTER_UP:
                    phase = i == actionIndex ? 2 : 1;
                    break;
                case MotionEvent.ACTION_CANCEL:
                    phase = 3;
                    break;
                case MotionEvent.ACTION_MOVE:
                    phase = 1;
                    break;
                default:
                    continue;
            }
            n = put(samples, n, e, i, phase, time, e.getX(i), e.getY(i), e.getPressure(i),
                    e.getAxisValue(MotionEvent.AXIS_TILT, i), e.getOrientation(i));
        }
        if (n > 0) {
            double[] used = n == samples.length ? samples : java.util.Arrays.copyOf(samples, n);
            Native.touches(app, used);
        }
        if (action == MotionEvent.ACTION_DOWN) requestFocus();
        activity.scheduleFrame();
        return true;
    }

    private int put(double[] out, int n, MotionEvent e, int index, int phase, double time,
                    float x, float y, float pressure, float tilt, float orientation) {
        boolean stylus = isStylus(e, index);
        out[n] = e.getPointerId(index);
        out[n + 1] = phase;
        out[n + 2] = stylus ? 1 : 0;
        out[n + 3] = points(x);
        out[n + 4] = points(y);
        out[n + 5] = stylus ? Math.max(0f, Math.min(1f, pressure)) : 0;
        // Android: tilt 0 is upright, π/2 flat; orientation 0 points up, clockwise positive.
        // The engine: altitude 0 flat, π/2 upright; azimuth 0 points right, y down.
        out[n + 6] = stylus ? Math.PI / 2 - tilt : Math.PI / 2;
        out[n + 7] = stylus ? orientation - Math.PI / 2 : 0;
        out[n + 8] = 0;
        out[n + 9] = time;
        return n + Native.TOUCH_FIELDS;
    }

    private void mouse(long app, MotionEvent e) {
        float x = points(e.getX()), y = points(e.getY());
        Native.hover(app, x, y, true);
        int buttons = e.getButtonState();
        if (e.getActionMasked() == MotionEvent.ACTION_DOWN && buttons == 0) buttons = MotionEvent.BUTTON_PRIMARY;
        if (e.getActionMasked() == MotionEvent.ACTION_UP || e.getActionMasked() == MotionEvent.ACTION_CANCEL) buttons = 0;
        buttonsChanged(app, x, y, buttons);
    }

    private void buttonsChanged(long app, float x, float y, int buttons) {
        int[][] map = {{MotionEvent.BUTTON_PRIMARY, 0}, {MotionEvent.BUTTON_SECONDARY, 1}, {MotionEvent.BUTTON_TERTIARY, 2}};
        for (int[] m : map) {
            boolean was = (mouseButtons & m[0]) != 0, now = (buttons & m[0]) != 0;
            if (was != now) Native.pointerButton(app, x, y, m[1], now);
        }
        mouseButtons = buttons;
    }

    @Override
    public boolean onGenericMotionEvent(MotionEvent e) {
        long app = activity.app;
        if (app == 0) return super.onGenericMotionEvent(e);
        float x = points(e.getX()), y = points(e.getY());
        switch (e.getActionMasked()) {
            case MotionEvent.ACTION_HOVER_ENTER:
            case MotionEvent.ACTION_HOVER_MOVE:
                Native.hover(app, x, y, true);
                break;
            case MotionEvent.ACTION_HOVER_EXIT:
                Native.hover(app, x, y, false);
                break;
            case MotionEvent.ACTION_SCROLL: {
                float notch = 48f;
                Native.scroll(app, -e.getAxisValue(MotionEvent.AXIS_HSCROLL) * notch, e.getAxisValue(MotionEvent.AXIS_VSCROLL) * notch);
                break;
            }
            case MotionEvent.ACTION_BUTTON_PRESS:
            case MotionEvent.ACTION_BUTTON_RELEASE:
                buttonsChanged(app, x, y, e.getButtonState());
                break;
            default:
                return super.onGenericMotionEvent(e);
        }
        activity.scheduleFrame();
        return true;
    }

    // ---- on-screen keyboard ----------------------------------------------------------------

    void setKeyboard(int kind) {
        InputMethodManager imm = getContext().getSystemService(InputMethodManager.class);
        if (imm == null) return;
        boolean changed = kind != keyboard;
        keyboard = kind;
        if (kind == KEYBOARD_HIDDEN) {
            imm.hideSoftInputFromWindow(getWindowToken(), 0);
            return;
        }
        requestFocus();
        if (changed) imm.restartInput(this);
        imm.showSoftInput(this, 0);
    }

    @Override
    public boolean onCheckIsTextEditor() {
        return keyboard != KEYBOARD_HIDDEN;
    }

    @Override
    public InputConnection onCreateInputConnection(EditorInfo info) {
        switch (keyboard) {
            case KEYBOARD_NUMBERS:
                info.inputType = InputType.TYPE_CLASS_NUMBER | InputType.TYPE_NUMBER_FLAG_DECIMAL | InputType.TYPE_NUMBER_FLAG_SIGNED;
                info.imeOptions = EditorInfo.IME_ACTION_DONE;
                break;
            case KEYBOARD_LINES:
                info.inputType = InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_MULTI_LINE | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS;
                info.imeOptions = EditorInfo.IME_ACTION_NONE;
                break;
            default:
                info.inputType = InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS;
                info.imeOptions = EditorInfo.IME_ACTION_DONE;
                break;
        }
        info.imeOptions |= EditorInfo.IME_FLAG_NO_FULLSCREEN | EditorInfo.IME_FLAG_NO_EXTRACT_UI;
        return new EngineInput();
    }

    /**
     * The keyboard's edits as engine text events. The engine owns the text, so composing text
     * (a word the keyboard is still building) is typed, then deleted and retyped as it changes.
     */
    private final class EngineInput extends BaseInputConnection {
        private int composing;

        EngineInput() {
            super(EngineView.this, false);
        }

        private void type(CharSequence text) {
            long app = activity.app;
            if (app == 0 || text == null || text.length() == 0) return;
            // A lone "\n" is the Return key: a multi-line field starts a new line, any other
            // field finishes. Pasted or dictated text with line breaks types each line in turn.
            String[] parts = text.toString().split("\n", -1);
            for (int i = 0; i < parts.length; i++) {
                if (!parts[i].isEmpty()) Native.text(app, parts[i]);
                if (i < parts.length - 1) Native.text(app, "\n");
            }
            activity.scheduleFrame();
        }

        private void dropComposing() {
            if (composing > 0 && activity.app != 0) Native.deleteBackward(activity.app, composing);
            composing = 0;
        }

        @Override
        public boolean commitText(CharSequence text, int newCursorPosition) {
            dropComposing();
            type(text);
            return true;
        }

        @Override
        public boolean setComposingText(CharSequence text, int newCursorPosition) {
            dropComposing();
            type(text);
            composing = text == null ? 0 : text.toString().codePointCount(0, text.length());
            return true;
        }

        @Override
        public boolean finishComposingText() {
            composing = 0;
            return true;
        }

        @Override
        public boolean deleteSurroundingText(int before, int after) {
            if (activity.app != 0 && before > 0) {
                Native.deleteBackward(activity.app, before);
                activity.scheduleFrame();
            }
            return true;
        }

        @Override
        public boolean sendKeyEvent(KeyEvent event) {
            if (event.getAction() == KeyEvent.ACTION_DOWN) {
                if (event.getKeyCode() == KeyEvent.KEYCODE_DEL) {
                    composing = 0;
                    return deleteSurroundingText(1, 0);
                }
                if (event.getKeyCode() == KeyEvent.KEYCODE_ENTER) {
                    composing = 0;
                    type("\n");
                    return true;
                }
            } else if (event.getKeyCode() == KeyEvent.KEYCODE_DEL || event.getKeyCode() == KeyEvent.KEYCODE_ENTER) {
                return true;
            }
            return super.sendKeyEvent(event);
        }

        @Override
        public boolean performEditorAction(int action) {
            composing = 0;
            type("\n");
            return true;
        }
    }
}
