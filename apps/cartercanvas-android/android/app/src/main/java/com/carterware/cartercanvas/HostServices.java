package com.carterware.cartercanvas;

import android.Manifest;
import android.app.AlertDialog;
import android.content.ActivityNotFoundException;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.ContentResolver;
import android.content.ContentValues;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.database.Cursor;
import android.graphics.Bitmap;
import android.graphics.ImageDecoder;
import android.net.Uri;
import android.os.Build;
import android.os.Environment;
import android.os.FileObserver;
import android.os.Handler;
import android.os.Looper;
import android.os.ext.SdkExtensions;
import android.provider.DocumentsContract;
import android.provider.MediaStore;
import android.provider.OpenableColumns;
import android.text.InputType;
import android.util.Log;
import android.view.HapticFeedbackConstants;
import android.webkit.MimeTypeMap;
import android.widget.EditText;
import android.widget.FrameLayout;

import androidx.core.content.FileProvider;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.ByteBuffer;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/**
 * The engine's host callbacks (callbacks.rs {@code CcHostCallbacks}). The engine calls these on
 * the main thread; slow work (copying picked files, encoding the clipboard image, adding to
 * Photos) runs on a background thread and answers on the main thread.
 */
final class HostServices {
    private static final String TAG = "CarterCanvas";

    /** {@code DialogKind} (callbacks.rs). */
    static final int OPEN_ONE = 0, OPEN_MANY = 1, FOLDER = 2, SAVE = 3, PHOTOS_ONE = 4, PHOTOS_MANY = 5;

    /** Largest clipboard image the engine is handed (pixels per side). */
    private static final int MAX_CLIPBOARD_SIDE = 16384;

    private final MainActivity activity;
    private final Handler main = new Handler(Looper.getMainLooper());
    private final ExecutorService io = Executors.newSingleThreadExecutor();

    /** Pickers waiting for {@code onActivityResult}: request code → engine dialog. */
    private final Map<Integer, long[]> pending = new HashMap<>();
    private int nextRequest = 1000;
    /** A folder answer waiting for the photo-read permission: request code → (id, path). */
    private final Map<Integer, Object[]> pendingFolder = new HashMap<>();

    /** Watches on files copied in from a document provider, written back when the engine saves them. */
    private final List<FileObserver> observers = new ArrayList<>();

    HostServices(MainActivity activity) {
        this.activity = activity;
        io.execute(this::pruneInbox);
    }

    void shutdown() {
        for (FileObserver o : observers) o.stopWatching();
        observers.clear();
        io.shutdown();
    }

    private long app() {
        return activity.app;
    }

    private void onMain(Runnable r) {
        main.post(() -> {
            if (app() != 0) r.run();
            activity.scheduleFrame();
        });
    }

    // ---- folders ---------------------------------------------------------------------------

    /**
     * Where Save puts documents: Documents/CarterCanvas on the shared storage, so the Files app
     * and a computer over USB see them; the app's own folder when shared storage isn't writable.
     */
    File documentsDir() {
        File shared = new File(Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOCUMENTS), "CarterCanvas");
        if ((shared.isDirectory() || shared.mkdirs()) && shared.canWrite()) return shared;
        File own = activity.getExternalFilesDir(Environment.DIRECTORY_DOCUMENTS);
        if (own == null) own = new File(activity.getFilesDir(), "Documents");
        //noinspection ResultOfMethodCallIgnored
        own.mkdirs();
        return own;
    }

    private File inbox() {
        return new File(activity.getCacheDir(), "Inbox");
    }

    /** Copies from earlier sessions that nothing writes back to any more. */
    private void pruneInbox() {
        File[] dirs = inbox().listFiles();
        if (dirs == null) return;
        long cutoff = System.currentTimeMillis() - 7L * 24 * 3600 * 1000;
        for (File d : dirs) {
            if (d.lastModified() < cutoff) deleteTree(d, 0);
        }
    }

    private static void deleteTree(File f, int depth) {
        if (depth > 16) return;
        File[] children = f.listFiles();
        if (children != null) for (File c : children) deleteTree(c, depth + 1);
        //noinspection ResultOfMethodCallIgnored
        f.delete();
    }

    void fatal(String message) {
        new AlertDialog.Builder(activity).setTitle("CarterCanvas").setMessage(message)
                .setPositiveButton("Close", (d, w) -> activity.finish()).setCancelable(false).show();
    }

    // ---- file dialogs ----------------------------------------------------------------------

    /** callbacks.rs {@code file_dialog}. */
    @SuppressWarnings("unused")
    void fileDialog(long id, int kind, String json) {
        JSONObject request;
        try {
            request = new JSONObject(json == null ? "{}" : json);
        } catch (JSONException e) {
            request = new JSONObject();
        }
        try {
            switch (kind) {
                case OPEN_ONE:
                case OPEN_MANY: {
                    Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT);
                    intent.addCategory(Intent.CATEGORY_OPENABLE);
                    intent.setType("*/*");
                    String[] mimes = mimeTypes(request.optJSONArray("extensions"));
                    if (mimes != null) intent.putExtra(Intent.EXTRA_MIME_TYPES, mimes);
                    intent.putExtra(Intent.EXTRA_ALLOW_MULTIPLE, kind == OPEN_MANY);
                    intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_GRANT_WRITE_URI_PERMISSION
                            | Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION);
                    start(intent, id, kind);
                    break;
                }
                case FOLDER:
                    start(new Intent(Intent.ACTION_OPEN_DOCUMENT_TREE), id, kind);
                    break;
                case SAVE:
                    saveSheet(id, request.optString("suggested", "Untitled.pcraft"));
                    break;
                case PHOTOS_ONE:
                case PHOTOS_MANY: {
                    start(photoIntent("image/*", kind == PHOTOS_MANY), id, kind);
                    break;
                }
                default:
                    Native.fileDialogFailed(app(), id, "CarterCanvas can't show that kind of picker.");
            }
        } catch (ActivityNotFoundException e) {
            Native.fileDialogFailed(app(), id, "This device has no file picker.");
        }
    }

    private void start(Intent intent, long id, int kind) {
        int code = nextRequest++;
        pending.put(code, new long[]{id, kind});
        activity.startActivityForResult(intent, code);
    }

    private static String[] mimeTypes(JSONArray extensions) {
        if (extensions == null || extensions.length() == 0) return null;
        List<String> out = new ArrayList<>();
        for (int i = 0; i < extensions.length(); i++) {
            String ext = extensions.optString(i, "").toLowerCase(Locale.ROOT);
            String mime = mimeFor(ext);
            // A type Android doesn't know (.pcraft, .cr3, .xcf) can't be filtered on, so show all.
            if (mime == null) return null;
            if (!out.contains(mime)) out.add(mime);
        }
        return out.toArray(new String[0]);
    }

    static String mimeFor(String ext) {
        switch (ext) {
            case "psd":
            case "psb":
                return "image/vnd.adobe.photoshop";
            case "heic":
            case "heif":
                return "image/heif";
            case "jxl":
                return "image/jxl";
            case "avif":
                return "image/avif";
            default:
                return MimeTypeMap.getSingleton().getMimeTypeFromExtension(ext);
        }
    }

    void onActivityResult(int code, int result, Intent data) {
        long[] request = pending.remove(code);
        if (request == null) return;
        long id = request[0];
        int kind = (int) request[1];
        if (result != android.app.Activity.RESULT_OK || data == null) {
            Native.fileDialogAnswer(app(), id, kind, null);
            return;
        }
        if (kind == FOLDER) {
            folderPicked(id, data.getData());
            return;
        }
        List<Uri> uris = new ArrayList<>();
        ClipData clip = data.getClipData();
        if (clip != null) {
            for (int i = 0; i < clip.getItemCount(); i++) uris.add(clip.getItemAt(i).getUri());
        } else if (data.getData() != null) {
            uris.add(data.getData());
        }
        boolean writable = kind == OPEN_ONE || kind == OPEN_MANY;
        if (writable) {
            for (Uri uri : uris) {
                try {
                    activity.getContentResolver().takePersistableUriPermission(uri,
                            Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_GRANT_WRITE_URI_PERMISSION);
                } catch (SecurityException e) {
                    writable = false;
                }
            }
        }
        boolean watch = writable;
        io.execute(() -> {
            try {
                List<String> paths = new ArrayList<>();
                for (Uri uri : uris) {
                    File copy = copyIn(uri);
                    paths.add(copy.getAbsolutePath());
                    if (watch) main.post(() -> watchForSaves(copy, uri));
                }
                String json = new JSONArray(paths).toString();
                onMain(() -> Native.fileDialogAnswer(app(), id, kind, paths.isEmpty() ? null : json));
            } catch (IOException | SecurityException e) {
                Log.w(TAG, "copy picked files", e);
                onMain(() -> Native.fileDialogFailed(app(), id, "The file couldn't be read: " + e.getMessage()));
            }
        });
    }

    /** A copy of {@code uri} in the inbox, in a folder of its own so names never collide. */
    private File copyIn(Uri uri) throws IOException {
        ContentResolver resolver = activity.getContentResolver();
        String name = displayName(uri);
        File dir = new File(inbox(), Long.toString(System.nanoTime(), 36));
        if (!dir.mkdirs()) throw new IOException("no room in the app's cache");
        File out = new File(dir, name);
        try (InputStream in = resolver.openInputStream(uri); OutputStream o = new FileOutputStream(out)) {
            if (in == null) throw new IOException("the provider returned nothing");
            copy(in, o);
        }
        return out;
    }

    private String displayName(Uri uri) {
        String name = null;
        try (Cursor c = activity.getContentResolver().query(uri, new String[]{OpenableColumns.DISPLAY_NAME}, null, null, null)) {
            if (c != null && c.moveToFirst()) name = c.getString(0);
        } catch (RuntimeException e) {
            Log.w(TAG, "display name", e);
        }
        if (name == null || name.isEmpty()) name = uri.getLastPathSegment();
        return safeName(name == null ? "Picture" : name);
    }

    static String safeName(String name) {
        String s = name.replace('/', '_').replace('\\', '_').replace('\0', '_').trim();
        if (s.isEmpty() || s.equals(".") || s.equals("..")) s = "Untitled";
        return s.length() > 200 ? s.substring(s.length() - 200) : s;
    }

    private static void copy(InputStream in, OutputStream out) throws IOException {
        byte[] buf = new byte[1 << 16];
        int n;
        while ((n = in.read(buf)) > 0) out.write(buf, 0, n);
    }

    /**
     * When the engine saves over a file opened from a provider (Drive, a USB stick, Downloads),
     * write the copy back there. The engine saves atomically (a temporary file renamed over the
     * original), so the folder is watched for the name arriving, not the file for writes.
     */
    private void watchForSaves(File copy, Uri uri) {
        File dir = copy.getParentFile();
        if (dir == null) return;
        String name = copy.getName();
        FileObserver observer = new FileObserver(dir, FileObserver.CLOSE_WRITE | FileObserver.MOVED_TO) {
            @Override
            public void onEvent(int event, String path) {
                if (name.equals(path)) io.execute(() -> writeBack(copy, uri, true));
            }
        };
        observer.startWatching();
        observers.add(observer);
    }

    private void writeBack(File copy, Uri uri, boolean tell) {
        try (InputStream in = new FileInputStream(copy);
             OutputStream out = activity.getContentResolver().openOutputStream(uri, "wt")) {
            if (out == null) throw new IOException("the provider refused the file");
            copy(in, out);
            Log.i(TAG, "wrote " + copy.getName() + " back to " + uri);
        } catch (IOException | SecurityException | IllegalArgumentException e) {
            Log.w(TAG, "write back", e);
            if (tell) {
                String msg = "Saved in CarterCanvas, but " + copy.getName() + " couldn't be updated where it came from: " + e.getMessage();
                onMain(() -> Native.notice(app(), false, msg));
            }
        }
    }

    private void folderPicked(long id, Uri tree) {
        String path = tree == null ? null : treePath(tree);
        if (path == null || !new File(path).isDirectory()) {
            Native.fileDialogFailed(app(), id, "CarterCanvas can only use folders on this device's storage.");
            return;
        }
        String media = mediaReadPermission();
        if (activity.checkSelfPermission(media) != PackageManager.PERMISSION_GRANTED) {
            int code = nextRequest++;
            pendingFolder.put(code, new Object[]{id, path});
            activity.requestPermissions(new String[]{media}, code);
            return;
        }
        Native.fileDialogAnswer(app(), id, FOLDER, new JSONArray(List.of(path)).toString());
    }

    void onPermissionResult(int code) {
        Object[] folder = pendingFolder.remove(code);
        if (folder == null) return;
        Native.fileDialogAnswer(app(), (long) folder[0], FOLDER, new JSONArray(List.of((String) folder[1])).toString());
        activity.scheduleFrame();
    }

    /** The file-system path of an external-storage document tree ("primary:Pictures/Trip"). */
    private static String treePath(Uri tree) {
        if (!"com.android.externalstorage.documents".equals(tree.getAuthority())) return null;
        String doc;
        try {
            doc = DocumentsContract.getTreeDocumentId(tree);
        } catch (IllegalArgumentException e) {
            return null;
        }
        int colon = doc.indexOf(':');
        if (colon < 0) return null;
        String volume = doc.substring(0, colon), rel = doc.substring(colon + 1);
        File root = "primary".equalsIgnoreCase(volume) ? Environment.getExternalStorageDirectory() : new File("/storage", volume);
        return rel.isEmpty() ? root.getAbsolutePath() : new File(root, rel).getAbsolutePath();
    }

    /** Save: a name, then Documents/CarterCanvas (asking before replacing a file). */
    private void saveSheet(long id, String suggested) {
        EditText name = new EditText(activity);
        name.setSingleLine(true);
        name.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS);
        name.setText(safeName(suggested));
        int dot = name.getText().toString().lastIndexOf('.');
        name.setSelection(0, dot > 0 ? dot : name.getText().length());
        FrameLayout box = new FrameLayout(activity);
        int pad = (int) (20 * activity.scale());
        box.setPadding(pad, pad / 2, pad, 0);
        box.addView(name);
        File dir = documentsDir();
        new AlertDialog.Builder(activity)
                .setTitle("Save As")
                .setMessage("Saves in " + friendly(dir) + ".")
                .setView(box)
                .setPositiveButton("Save", (d, w) -> {
                    File target = new File(dir, safeName(name.getText().toString()));
                    if (target.exists()) confirmReplace(id, target);
                    else Native.fileDialogAnswer(app(), id, SAVE, new JSONArray(List.of(target.getAbsolutePath())).toString());
                    activity.scheduleFrame();
                })
                .setNegativeButton("Cancel", (d, w) -> {
                    Native.fileDialogAnswer(app(), id, SAVE, null);
                    activity.scheduleFrame();
                })
                .setOnCancelListener(d -> {
                    Native.fileDialogAnswer(app(), id, SAVE, null);
                    activity.scheduleFrame();
                })
                .show();
        name.requestFocus();
    }

    private void confirmReplace(long id, File target) {
        new AlertDialog.Builder(activity)
                .setTitle("Replace “" + target.getName() + "”?")
                .setMessage("A file with this name already exists in " + friendly(target.getParentFile()) + ".")
                .setPositiveButton("Replace", (d, w) -> {
                    Native.fileDialogAnswer(app(), id, SAVE, new JSONArray(List.of(target.getAbsolutePath())).toString());
                    activity.scheduleFrame();
                })
                .setNegativeButton("Cancel", (d, w) -> {
                    Native.fileDialogAnswer(app(), id, SAVE, null);
                    activity.scheduleFrame();
                })
                .setOnCancelListener(d -> {
                    Native.fileDialogAnswer(app(), id, SAVE, null);
                    activity.scheduleFrame();
                })
                .show();
    }

    private static String friendly(File dir) {
        String root = Environment.getExternalStorageDirectory().getAbsolutePath();
        String p = dir == null ? "" : dir.getAbsolutePath();
        return p.startsWith(root) ? "Internal storage" + p.substring(root.length()).replace("/", " › ") : "CarterCanvas";
    }

    // ---- files the system hands over --------------------------------------------------------

    void openIntent(Intent intent) {
        String action = intent.getAction();
        List<Uri> uris = new ArrayList<>();
        if (Intent.ACTION_VIEW.equals(action) || Intent.ACTION_EDIT.equals(action)) {
            if (intent.getData() != null) uris.add(intent.getData());
        } else if (Intent.ACTION_SEND.equals(action)) {
            Uri u = streamUri(intent);
            if (u != null) uris.add(u);
        } else if (Intent.ACTION_SEND_MULTIPLE.equals(action)) {
            ArrayList<Uri> list = streamUris(intent);
            if (list != null) uris.addAll(list);
        }
        if (uris.isEmpty()) return;
        io.execute(() -> {
            List<String> paths = new ArrayList<>();
            for (Uri uri : uris) {
                try {
                    paths.add(copyIn(uri).getAbsolutePath());
                } catch (IOException | SecurityException e) {
                    Log.w(TAG, "open " + uri, e);
                }
            }
            if (paths.isEmpty()) {
                onMain(() -> Native.notice(app(), false, "The shared file couldn't be read."));
            } else {
                String json = new JSONArray(paths).toString();
                onMain(() -> Native.openPaths(app(), json));
            }
        });
    }

    // ---- links, clipboard, haptics, share --------------------------------------------------

    /** callbacks.rs {@code open_url}. */
    @SuppressWarnings("unused")
    boolean openUrl(String url) {
        try {
            Uri uri = Uri.parse(url);
            if ("file".equals(uri.getScheme()) || url.startsWith("/")) {
                // Reveal a folder: there's no Files-app deep link to a path; show where it is.
                String path = uri.getPath() == null ? url : uri.getPath();
                Native.notice(app(), true, "In the Files app: " + friendly(new File(path)));
                return true;
            }
            activity.startActivity(new Intent(Intent.ACTION_VIEW, uri).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
            return true;
        } catch (ActivityNotFoundException | SecurityException e) {
            return false;
        }
    }

    /** callbacks.rs {@code clipboard_set_image}: straight-alpha RGBA8. */
    @SuppressWarnings("unused")
    boolean clipboardSetImage(int width, int height, byte[] rgba) {
        if (width <= 0 || height <= 0 || rgba == null || rgba.length != width * height * 4) return false;
        io.execute(() -> {
            try {
                byte[] px = rgba.clone();
                premultiply(px);
                Bitmap bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888);
                bitmap.copyPixelsFromBuffer(ByteBuffer.wrap(px));
                File dir = new File(activity.getCacheDir(), "Clipboard");
                //noinspection ResultOfMethodCallIgnored
                dir.mkdirs();
                File file = new File(dir, "Copied image.png");
                try (OutputStream out = new FileOutputStream(file)) {
                    bitmap.compress(Bitmap.CompressFormat.PNG, 100, out);
                }
                bitmap.recycle();
                Uri uri = FileProvider.getUriForFile(activity, activity.getPackageName() + ".files", file);
                main.post(() -> {
                    ClipboardManager cm = activity.getSystemService(ClipboardManager.class);
                    if (cm != null) cm.setPrimaryClip(ClipData.newUri(activity.getContentResolver(), "Image", uri));
                });
            } catch (IOException | RuntimeException e) {
                Log.w(TAG, "copy image", e);
            }
        });
        return true;
    }

    /** callbacks.rs {@code clipboard_get_image}: width and height (big-endian) then RGBA8, or null. */
    @SuppressWarnings("unused")
    byte[] clipboardImage() {
        ClipboardManager cm = activity.getSystemService(ClipboardManager.class);
        if (cm == null || !cm.hasPrimaryClip()) return null;
        ClipData clip = cm.getPrimaryClip();
        if (clip == null) return null;
        for (int i = 0; i < clip.getItemCount(); i++) {
            Uri uri = clip.getItemAt(i).getUri();
            if (uri == null) continue;
            try {
                Bitmap bitmap = ImageDecoder.decodeBitmap(ImageDecoder.createSource(activity.getContentResolver(), uri), (decoder, info, source) -> {
                    decoder.setAllocator(ImageDecoder.ALLOCATOR_SOFTWARE);
                    int w = info.getSize().getWidth(), h = info.getSize().getHeight();
                    int side = Math.max(w, h);
                    if (side > MAX_CLIPBOARD_SIDE) decoder.setTargetSampleSize((side + MAX_CLIPBOARD_SIDE - 1) / MAX_CLIPBOARD_SIDE);
                });
                if (bitmap.getConfig() != Bitmap.Config.ARGB_8888) bitmap = bitmap.copy(Bitmap.Config.ARGB_8888, false);
                int w = bitmap.getWidth(), h = bitmap.getHeight();
                ByteBuffer buf = ByteBuffer.allocate(8 + w * h * 4);
                buf.putInt(w).putInt(h);
                ByteBuffer pixels = ByteBuffer.allocate(w * h * 4);
                bitmap.copyPixelsToBuffer(pixels);
                byte[] px = pixels.array();
                unpremultiply(px);
                buf.put(px);
                return buf.array();
            } catch (IOException | RuntimeException | OutOfMemoryError e) {
                Log.w(TAG, "paste image", e);
            }
        }
        return null;
    }

    private static void premultiply(byte[] px) {
        for (int i = 0; i + 3 < px.length; i += 4) {
            int a = px[i + 3] & 0xff;
            if (a == 255) continue;
            for (int c = 0; c < 3; c++) px[i + c] = (byte) (((px[i + c] & 0xff) * a + 127) / 255);
        }
    }

    private static void unpremultiply(byte[] px) {
        for (int i = 0; i + 3 < px.length; i += 4) {
            int a = px[i + 3] & 0xff;
            if (a == 0 || a == 255) continue;
            for (int c = 0; c < 3; c++) px[i + c] = (byte) Math.min(255, ((px[i + c] & 0xff) * 255 + a / 2) / a);
        }
    }

    /** callbacks.rs {@code clipboard_set_text}. */
    @SuppressWarnings("unused")
    void clipboardSetText(String text) {
        ClipboardManager cm = activity.getSystemService(ClipboardManager.class);
        if (cm != null) cm.setPrimaryClip(ClipData.newPlainText("CarterCanvas", text));
    }

    /** callbacks.rs {@code request_paste}. */
    @SuppressWarnings("unused")
    void requestPaste() {
        ClipboardManager cm = activity.getSystemService(ClipboardManager.class);
        ClipData clip = cm == null ? null : cm.getPrimaryClip();
        if (clip == null || clip.getItemCount() == 0) return;
        CharSequence text = clip.getItemAt(0).coerceToText(activity);
        if (text != null && text.length() > 0) {
            String s = text.toString();
            main.post(() -> {
                if (app() != 0) Native.paste(app(), s);
                activity.scheduleFrame();
            });
        }
    }

    /** callbacks.rs {@code set_keyboard}. */
    @SuppressWarnings("unused")
    void setKeyboard(int kind) {
        main.post(() -> activity.setKeyboard(kind));
    }

    /** callbacks.rs {@code haptic}: 0 tick, 1 success, 2 warning. */
    @SuppressWarnings("unused")
    void haptic(int kind) {
        int feedback = kind == 1 ? HapticFeedbackConstants.CONFIRM : kind == 2 ? HapticFeedbackConstants.REJECT : HapticFeedbackConstants.CLOCK_TICK;
        activity.view.performHapticFeedback(feedback);
    }

    private Uri shareable(File file) {
        return FileProvider.getUriForFile(activity, activity.getPackageName() + ".files", file);
    }

    private static String mimeOf(File file) {
        String name = file.getName();
        int dot = name.lastIndexOf('.');
        String mime = dot < 0 ? null : mimeFor(name.substring(dot + 1).toLowerCase(Locale.ROOT));
        return mime == null ? "application/octet-stream" : mime;
    }

    /** callbacks.rs {@code share_file}: Export › Share. */
    @SuppressWarnings("unused")
    void shareFile(String path) {
        File file = new File(path);
        main.post(() -> {
            try {
                Uri uri = shareable(file);
                Intent send = new Intent(Intent.ACTION_SEND).setType(mimeOf(file)).putExtra(Intent.EXTRA_STREAM, uri)
                        .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
                send.setClipData(ClipData.newRawUri(file.getName(), uri));
                activity.startActivity(Intent.createChooser(send, file.getName()));
            } catch (IllegalArgumentException | ActivityNotFoundException e) {
                Log.w(TAG, "share", e);
                if (app() != 0) Native.notice(app(), false, "That file can't be shared: " + e.getMessage());
            }
        });
    }

    /** callbacks.rs {@code save_to_photos}: File › Save to Photos (Pictures/CarterCanvas). */
    @SuppressWarnings("unused")
    void saveToPhotos(String path) {
        File file = new File(path);
        String mime = mimeOf(file);
        if (!mime.startsWith("image/")) {
            Native.notice(app(), false, "Only pictures can go to Photos; " + file.getName() + " isn't one.");
            return;
        }
        io.execute(() -> {
            ContentResolver resolver = activity.getContentResolver();
            ContentValues values = new ContentValues();
            values.put(MediaStore.Images.Media.DISPLAY_NAME, file.getName());
            values.put(MediaStore.Images.Media.MIME_TYPE, mime);
            values.put(MediaStore.Images.Media.RELATIVE_PATH, Environment.DIRECTORY_PICTURES + "/CarterCanvas");
            values.put(MediaStore.Images.Media.IS_PENDING, 1);
            Uri uri = null;
            try {
                uri = resolver.insert(MediaStore.Images.Media.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY), values);
                if (uri == null) throw new IOException("the photo library refused the picture");
                try (InputStream in = new FileInputStream(file); OutputStream out = resolver.openOutputStream(uri)) {
                    if (out == null) throw new IOException("the photo library refused the picture");
                    copy(in, out);
                }
                values.clear();
                values.put(MediaStore.Images.Media.IS_PENDING, 0);
                resolver.update(uri, values, null, null);
                onMain(() -> Native.notice(app(), true, "Saved to Photos"));
            } catch (IOException | RuntimeException e) {
                if (uri != null) resolver.delete(uri, null, null);
                String msg = "Couldn't save to Photos: " + e.getMessage();
                onMain(() -> Native.notice(app(), false, msg));
            }
        });
    }

    /** callbacks.rs {@code store}: a {@code StoreAction}. */
    @SuppressWarnings("unused")
    void store(int action) {
        main.post(() -> activity.store.perform(action));
    }

    /** The system photo picker arrived in Android 13, and on some Android 11 and 12 phones through a system update. */
    static boolean photoPickerAvailable() {
        if (Build.VERSION.SDK_INT >= 33) return true;
        return Build.VERSION.SDK_INT >= 30 && SdkExtensions.getExtensionVersion(Build.VERSION_CODES.R) >= 2;
    }

    /** Pictures from the photo picker, or from the document picker on a phone that has no photo picker. */
    @android.annotation.SuppressLint("NewApi")
    static Intent photoIntent(String type, boolean multiple) {
        if (photoPickerAvailable()) {
            Intent intent = new Intent(MediaStore.ACTION_PICK_IMAGES).setType(type);
            if (multiple) intent.putExtra(MediaStore.EXTRA_PICK_IMAGES_MAX, MediaStore.getPickImagesMaxLimit());
            return intent;
        }
        Intent intent = new Intent(Intent.ACTION_GET_CONTENT).setType(type).addCategory(Intent.CATEGORY_OPENABLE);
        intent.putExtra(Intent.EXTRA_ALLOW_MULTIPLE, multiple);
        return intent;
    }

    /** Android 13 split storage into media permissions; older phones use the one storage permission. */
    static String mediaReadPermission() {
        return Build.VERSION.SDK_INT >= 33 ? Manifest.permission.READ_MEDIA_IMAGES : Manifest.permission.READ_EXTERNAL_STORAGE;
    }

    @SuppressWarnings("deprecation")
    static Uri streamUri(Intent intent) {
        if (Build.VERSION.SDK_INT >= 33) return intent.getParcelableExtra(Intent.EXTRA_STREAM, Uri.class);
        return intent.getParcelableExtra(Intent.EXTRA_STREAM);
    }

    @SuppressWarnings("deprecation")
    static ArrayList<Uri> streamUris(Intent intent) {
        if (Build.VERSION.SDK_INT >= 33) return intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM, Uri.class);
        return intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM);
    }
}
