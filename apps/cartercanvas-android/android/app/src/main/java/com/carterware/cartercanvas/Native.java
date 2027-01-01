package com.carterware.cartercanvas;

import android.view.Surface;

/** The Rust engine (libcartercanvas.so). Every call runs on the main thread. */
final class Native {
    static {
        System.loadLibrary("cartercanvas");
    }

    private Native() {}

    /** Doubles per touch sample passed to {@link #touches}. */
    static final int TOUCH_FIELDS = 10;

    static final int FRAME_DREW = 1;
    static final int FRAME_WANTS_KEYBOARD = 2;

    static native long create(HostServices services, Surface surface, int widthPx, int heightPx, float scale,
                              String configDir, String documentsDir, int controlPort, String controlToken);
    static native void destroy(long app);
    static native void surfaceCreated(long app, Surface surface, int widthPx, int heightPx, float scale,
                                      float top, float left, float bottom, float right);
    static native void surfaceDestroyed(long app);
    static native void resize(long app, int widthPx, int heightPx, float scale, float top, float left, float bottom, float right);
    static native int frame(long app, double timestamp);
    static native void touches(long app, double[] samples);
    static native void hover(long app, float x, float y, boolean active);
    static native void pointerButton(long app, float x, float y, int button, boolean pressed);
    static native void scroll(long app, float dx, float dy);
    static native boolean key(long app, int keyCode, boolean pressed, int metaState, boolean repeat, String text);
    static native void text(long app, String text);
    static native void deleteBackward(long app, int count);
    static native void notice(long app, boolean ok, String text);
    static native void keyboardHidden(long app);
    static native void paste(long app, String text);
    static native void fileDialogAnswer(long app, long id, int kind, String pathsJson);
    static native void fileDialogFailed(long app, long id, String message);
    static native void openPaths(long app, String pathsJson);
    static native void setFocused(long app, boolean focused);
    static native void background(long app);
    static native void memoryWarning(long app);
    static native boolean hasUnsaved(long app);

    static native void setUnlock(String productId, boolean unlocked);
    static native void setUnlockPrice(String productId, String price);
    static native void setGalleryCredits(int credits);
    static native int galleryCredits();
    static native void storeBusy(boolean busy);
    static native void storeMessage(String message);
}
