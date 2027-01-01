// CarterCanvas engine: the C ABI of the `cartercanvas-ios` Rust crate (src/ffi.rs).
//
// Every function runs on the main thread. `CCApp *` is the handle `cc_create` returns; pass it
// until `cc_destroy`. Strings are NUL-terminated UTF-8 and only need to live for the call.
// Coordinates are in points within the Metal view, origin at the top left.

#ifndef CARTERCANVAS_H
#define CARTERCANVAS_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct CcApp CCApp;

/// File dialog kinds (`file_dialog`'s `kind`).
enum {
    CC_DIALOG_OPEN_ONE = 0,
    CC_DIALOG_OPEN_MANY = 1,
    CC_DIALOG_FOLDER = 2,
    CC_DIALOG_SAVE = 3,
    CC_DIALOG_PHOTOS_ONE = 4,   // pictures from the photo library, copied into json's "folder"
    CC_DIALOG_PHOTOS_MANY = 5,
};

/// `cc_frame` result bits.
enum {
    CC_FRAME_DREW = 1,
    CC_FRAME_WANTS_KEYBOARD = 2,
};

/// Touch phases and kinds (`CCTouch`).
enum {
    CC_TOUCH_BEGAN = 0,
    CC_TOUCH_MOVED = 1,
    CC_TOUCH_ENDED = 2,
    CC_TOUCH_CANCELLED = 3,
};
enum {
    CC_TOUCH_FINGER = 0,
    CC_TOUCH_PENCIL = 1,
};

/// On-screen keyboards (`set_keyboard`).
enum {
    CC_KEYBOARD_HIDDEN = 0,
    CC_KEYBOARD_TEXT = 1,
    CC_KEYBOARD_NUMBERS = 2,   // a value field: numbers, units and sums
    CC_KEYBOARD_LINES = 3,     // text where Return starts a new line (type on the canvas)
};

/// Haptic kinds (`haptic`).
enum {
    CC_HAPTIC_TICK = 0,
    CC_HAPTIC_SUCCESS = 1,
    CC_HAPTIC_WARNING = 2,
};

/// One touch or Apple Pencil sample.
typedef struct CCTouch {
    uint64_t id;          // stable for the touch's lifetime
    uint32_t phase;       // CC_TOUCH_BEGAN…
    uint32_t kind;        // CC_TOUCH_FINGER or CC_TOUCH_PENCIL
    float x, y;           // points
    float pressure;       // Pencil: force / maximumPossibleForce (0…1)
    float altitude;       // Pencil: radians, 0 flat … π/2 upright
    float azimuth;        // Pencil: radians in the view (0 = pointing right)
    float roll;           // Pencil Pro barrel roll, radians (0 if unknown)
    double timestamp;     // UITouch.timestamp
} CCTouch;

/// Services the host provides. Any entry may be NULL (the feature reports itself unavailable).
/// Each gets `user_data` first. Called on the main thread, from inside `cc_*` calls.
typedef struct CCHostCallbacks {
    void *user_data;
    /// Show a document picker. `json`: {"extensions":[…]|null,"initialDir":…} for open/folder,
    /// {"suggested":name,"folder":path,"documents":path} for save, {"folder":path} for the photo
    /// library (copy the picked originals there and answer their paths). Answer later with
    /// `cc_file_dialog_answer` (or `cc_file_dialog_failed`) and the same `request_id`.
    void (*file_dialog)(void *user_data, uint64_t request_id, uint32_t kind, const char *json);
    bool (*open_url)(void *user_data, const char *url);
    /// Put RGBA8 (unpremultiplied) pixels on the pasteboard.
    bool (*clipboard_set_image)(void *user_data, uint32_t width, uint32_t height, const uint8_t *rgba, size_t len);
    /// Read the pasteboard image: call `cc_image_sink_put(sink, …)` before returning if there is one.
    void (*clipboard_get_image)(void *user_data, void *sink);
    void (*clipboard_set_text)(void *user_data, const char *text);
    /// Show the keyboard a focused field wants (CC_KEYBOARD_*), or hide it.
    void (*set_keyboard)(void *user_data, uint32_t keyboard);
    void (*haptic)(void *user_data, uint32_t kind);
    void (*share_file)(void *user_data, const char *path);
    /// A text field wants the pasteboard text: answer with `cc_paste`.
    void (*request_paste)(void *user_data);
    /// Add a picture file to the photo library; report the outcome with `cc_notice`.
    void (*save_to_photos)(void *user_data, const char *path);
    /// Ask the App Store (CC_STORE_*); report back with `cc_set_unlock`, `cc_store_busy`, `cc_store_message`.
    void (*store)(void *user_data, uint32_t action);
} CCHostCallbacks;

/// `store` action codes (Rust paywall → Swift UnlockStore).
enum {
    CC_STORE_RESTORE = 0,
    CC_STORE_BUY_CR3 = 1,
    CC_STORE_BUY_WATERMARK = 2,
    CC_STORE_BUY_LUT = 3,
    CC_STORE_BUY_RENAME = 4,
    CC_STORE_BUY_GALLERY = 5,
};

/// Start the engine on `metal_layer` (a CAMetalLayer, unretained; it must outlive the app).
/// Returns NULL on failure; the reason is in <config_dir>/Logs/cartercanvas.log.
CCApp *cc_create(void *metal_layer, uint32_t width_px, uint32_t height_px, float scale,
                 const char *config_dir, const char *documents_dir, const CCHostCallbacks *callbacks);
void cc_destroy(CCApp *app);

/// Size in pixels, scale, and safe-area insets in points.
void cc_resize(CCApp *app, uint32_t width_px, uint32_t height_px, float scale,
               float inset_top, float inset_left, float inset_bottom, float inset_right);
/// The scene's bar edge and reserved areas in view points. `edge`: 0 unknown, 1 horizontal bars,
/// 2 left, 3 right. `rects` holds `count` rectangles of x, y, width, height: the fold, the bar
/// region, then each covered area. An empty rectangle is absent.
void cc_set_scene(CCApp *app, uint32_t edge, const float *rects, size_t count);
/// Call on every display-link tick with CACurrentMediaTime(). Returns CC_FRAME_* bits.
uint32_t cc_frame(CCApp *app, double timestamp);
/// The open document for the other screen. Writes width and height. Returns 1 when copied, 0
/// when the buffer is too small, and -1 when nothing is open.
int32_t cc_viewer_frame(CCApp *app, uint32_t *width, uint32_t *height, uint8_t *rgba, size_t len);

void cc_touches(CCApp *app, const CCTouch *touches, size_t count);
void cc_hover(CCApp *app, float x, float y, bool active);
void cc_pointer_button(CCApp *app, float x, float y, uint32_t button, bool pressed);
void cc_scroll(CCApp *app, float dx, float dy);
void cc_pinch(CCApp *app, float x, float y, float factor);

void cc_modifiers(CCApp *app, uint32_t modifier_flags);
/// A hardware key (UIKeyboardHIDUsage). Returns whether the engine used it.
bool cc_key(CCApp *app, uint32_t hid_usage, bool pressed, uint32_t modifier_flags, bool repeat, const char *text);
void cc_text(CCApp *app, const char *text);
void cc_delete_backward(CCApp *app);
/// The system hid the keyboard by itself (the iPad's hide-keyboard key, a hardware keyboard
/// attaching): the engine lets go of the field, and a later tap on it shows the keyboard again.
void cc_keyboard_hidden(CCApp *app);
void cc_paste(CCApp *app, const char *text);

/// `paths_json`: a JSON array of paths, or NULL when the user cancelled.
void cc_file_dialog_answer(CCApp *app, uint64_t request_id, uint32_t kind, const char *paths_json);
void cc_file_dialog_failed(CCApp *app, uint64_t request_id, const char *message);
void cc_open_paths(CCApp *app, const char *paths_json);
/// A message for the user from the host (Save to Photos finished, or why it couldn't).
void cc_notice(CCApp *app, bool ok, const char *text);
void cc_image_sink_put(void *sink, uint32_t width, uint32_t height, const uint8_t *rgba, size_t len);

void cc_set_focused(CCApp *app, bool focused);
/// The iPad app runs on a Mac: desktop layout and size (mouse and keyboard, not fingers).
void cc_set_desktop(CCApp *app, bool desktop);
void cc_background(CCApp *app);
void cc_memory_warning(CCApp *app);
bool cc_has_unsaved(CCApp *app);

/// StoreKit unlocks (product id = ASC / CarterCanvas.storekit id).
void cc_set_unlock(CCApp *app, const char *product_id, bool unlocked);
void cc_set_unlock_price(CCApp *app, const char *product_id, const char *price);
void cc_set_gallery_credits(CCApp *app, int32_t credits);
void cc_store_busy(CCApp *app, bool busy);
void cc_store_message(CCApp *app, const char *message_or_null);
/// Host action from the paywall: 0 = restore, 1 = buy CR3, 2 = watermark, 3 = LUT, 4 = rename, 5 = gallery credit.
void cc_store_action(CCApp *app, uint32_t action);

#ifdef __cplusplus
}
#endif

#endif
