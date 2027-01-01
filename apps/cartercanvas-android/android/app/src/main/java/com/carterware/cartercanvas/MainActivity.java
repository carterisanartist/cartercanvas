package com.carterware.cartercanvas;

import android.app.Activity;
import android.content.ComponentCallbacks2;
import android.content.Intent;
import android.content.res.Configuration;
import android.graphics.Insets;
import android.os.Build;
import android.os.Bundle;
import android.os.SystemClock;
import android.util.Log;
import android.view.Choreographer;
import android.view.KeyEvent;
import android.view.Surface;
import android.view.WindowInsets;
import android.window.OnBackInvokedDispatcher;

import java.io.File;
import java.util.ArrayList;
import java.util.List;

/**
 * Hosts the engine: one full-screen {@link EngineView}, a Choreographer loop that gives the
 * engine a tick per display frame while the activity is visible, and the lifecycle, insets, back
 * gesture and incoming files.
 */
public final class MainActivity extends Activity implements Choreographer.FrameCallback {
    private static final String TAG = "CarterCanvas";

    long app;
    EngineView view;
    HostServices services;
    BillingStore store;

    private boolean visible;
    private boolean frameScheduled;
    private boolean keyboardWanted;
    private Surface surface;
    private int surfaceWidth, surfaceHeight;
    private final float[] insets = new float[4];
    private boolean imeVisible;
    private long lastBack;
    private final List<Intent> pendingIntents = new ArrayList<>();

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        getWindow().setDecorFitsSystemWindows(false);
        services = new HostServices(this);
        store = new BillingStore(this);
        view = new EngineView(this);
        setContentView(view);
        view.setOnApplyWindowInsetsListener((v, windowInsets) -> {
            applyInsets(windowInsets);
            return windowInsets;
        });
        if (Build.VERSION.SDK_INT >= 33) {
            getOnBackInvokedDispatcher().registerOnBackInvokedCallback(OnBackInvokedDispatcher.PRIORITY_DEFAULT, this::back);
        }
        if (state == null && getIntent() != null) pendingIntents.add(getIntent());
        store.start();
    }

    /** Back closes the open dialog or menu (Escape); a second Back within 1.5 s leaves the app. */
    private void back() {
        long now = SystemClock.uptimeMillis();
        if (now - lastBack < 1500) {
            moveTaskToBack(true);
            return;
        }
        lastBack = now;
        if (app == 0) return;
        Native.key(app, KeyEvent.KEYCODE_ESCAPE, true, 0, false, null);
        Native.key(app, KeyEvent.KEYCODE_ESCAPE, false, 0, false, null);
        scheduleFrame();
    }

    @Override
    @android.annotation.SuppressLint("GestureBackNavigation")
    public void onBackPressed() {
        back();
    }

    float scale() {
        return getResources().getDisplayMetrics().density;
    }

    private void applyInsets(WindowInsets windowInsets) {
        Insets bars = windowInsets.getInsets(WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout());
        Insets ime = windowInsets.getInsets(WindowInsets.Type.ime());
        float s = scale();
        insets[0] = bars.top / s;
        insets[1] = bars.left / s;
        insets[2] = Math.max(bars.bottom, ime.bottom) / s;
        insets[3] = bars.right / s;
        boolean imeNow = windowInsets.isVisible(WindowInsets.Type.ime());
        if (imeVisible && !imeNow && keyboardWanted && app != 0) {
            Native.keyboardHidden(app);
        }
        imeVisible = imeNow;
        resize();
    }

    private void resize() {
        if (app == 0 || surfaceWidth <= 0 || surfaceHeight <= 0) return;
        Native.resize(app, surfaceWidth, surfaceHeight, scale(), insets[0], insets[1], insets[2], insets[3]);
        scheduleFrame();
    }

    // ---- surface ---------------------------------------------------------------------------

    void surfaceAvailable(Surface s, int width, int height) {
        surface = s;
        surfaceWidth = width;
        surfaceHeight = height;
        if (app == 0) {
            int port = 0;
            String token = null;
            if (BuildConfig.DEBUG && getIntent() != null) {
                port = getIntent().getIntExtra("control_port", 0);
                token = getIntent().getStringExtra("control_token");
            }
            app = Native.create(services, s, width, height, scale(), configDir().getAbsolutePath(),
                    services.documentsDir().getAbsolutePath(), port, token);
            if (app == 0) {
                Log.e(TAG, "the engine couldn't start");
                services.fatal("CarterCanvas couldn't start its graphics engine on this device.");
                return;
            }
            store.engineStarted();
            for (Intent intent : pendingIntents) services.openIntent(intent);
            pendingIntents.clear();
        } else {
            Native.surfaceCreated(app, s, width, height, scale(), insets[0], insets[1], insets[2], insets[3]);
        }
        resize();
        scheduleFrame();
    }

    void surfaceResized(int width, int height) {
        surfaceWidth = width;
        surfaceHeight = height;
        resize();
    }

    void surfaceGone() {
        surface = null;
        if (app != 0) Native.surfaceDestroyed(app);
    }

    File configDir() {
        File dir = new File(getFilesDir(), "Config");
        //noinspection ResultOfMethodCallIgnored
        dir.mkdirs();
        return dir;
    }

    // ---- frames ----------------------------------------------------------------------------

    void scheduleFrame() {
        if (frameScheduled || !visible) return;
        frameScheduled = true;
        Choreographer.getInstance().postFrameCallback(this);
    }

    @Override
    public void doFrame(long frameTimeNanos) {
        frameScheduled = false;
        if (app != 0 && surface != null) {
            int r = Native.frame(app, System.nanoTime() / 1e9);
            keyboardWanted = (r & Native.FRAME_WANTS_KEYBOARD) != 0;
        }
        scheduleFrame();
    }

    // ---- lifecycle -------------------------------------------------------------------------

    @Override
    protected void onStart() {
        super.onStart();
        visible = true;
        scheduleFrame();
    }

    @Override
    protected void onResume() {
        super.onResume();
        if (app != 0) Native.setFocused(app, true);
        store.refresh();
        scheduleFrame();
    }

    @Override
    protected void onPause() {
        if (app != 0) Native.setFocused(app, false);
        store.saveCredits();
        super.onPause();
    }

    /** Hidden: from here the system may end the app without telling it, so keep unsaved work. */
    @Override
    protected void onStop() {
        visible = false;
        if (app != 0) Native.background(app);
        super.onStop();
    }

    @Override
    protected void onDestroy() {
        if (app != 0) {
            Native.background(app);
            store.saveCredits();
            Native.destroy(app);
            app = 0;
        }
        store.stop();
        services.shutdown();
        super.onDestroy();
    }

    @Override
    public void onTrimMemory(int level) {
        super.onTrimMemory(level);
        if (app != 0 && level >= ComponentCallbacks2.TRIM_MEMORY_RUNNING_LOW && level != ComponentCallbacks2.TRIM_MEMORY_UI_HIDDEN) {
            Native.memoryWarning(app);
        }
    }

    @Override
    public void onLowMemory() {
        super.onLowMemory();
        if (app != 0) Native.memoryWarning(app);
    }

    @Override
    public void onConfigurationChanged(Configuration config) {
        super.onConfigurationChanged(config);
        resize();
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
        if (app != 0) services.openIntent(intent);
        else pendingIntents.add(intent);
    }

    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        services.onActivityResult(requestCode, resultCode, data);
    }

    @Override
    public void onRequestPermissionsResult(int requestCode, String[] permissions, int[] results) {
        super.onRequestPermissionsResult(requestCode, permissions, results);
        services.onPermissionResult(requestCode);
    }

    // ---- hardware keys ---------------------------------------------------------------------

    @Override
    public boolean dispatchKeyEvent(KeyEvent event) {
        if (app != 0 && handlesKey(event.getKeyCode())) {
            int action = event.getAction();
            if (action == KeyEvent.ACTION_DOWN || action == KeyEvent.ACTION_UP) {
                boolean pressed = action == KeyEvent.ACTION_DOWN;
                int unicode = pressed ? event.getUnicodeChar(event.getMetaState()) : 0;
                String text = unicode > 0 && (unicode & KeyCharacterMapCombining) == 0 ? new String(Character.toChars(unicode)) : null;
                boolean used = Native.key(app, event.getKeyCode(), pressed, event.getMetaState(), event.getRepeatCount() > 0, text);
                scheduleFrame();
                if (used) return true;
            }
        }
        return super.dispatchKeyEvent(event);
    }

    /** `KeyCharacterMap.COMBINING_ACCENT`: a dead key, which types nothing by itself. */
    private static final int KeyCharacterMapCombining = 0x80000000;

    private static boolean handlesKey(int code) {
        switch (code) {
            case KeyEvent.KEYCODE_BACK:
            case KeyEvent.KEYCODE_VOLUME_UP:
            case KeyEvent.KEYCODE_VOLUME_DOWN:
            case KeyEvent.KEYCODE_VOLUME_MUTE:
            case KeyEvent.KEYCODE_POWER:
            case KeyEvent.KEYCODE_HOME:
            case KeyEvent.KEYCODE_APP_SWITCH:
                return false;
            default:
                return true;
        }
    }

    // ---- keyboard --------------------------------------------------------------------------

    void setKeyboard(int kind) {
        keyboardWanted = kind != 0;
        view.setKeyboard(kind);
    }
}
