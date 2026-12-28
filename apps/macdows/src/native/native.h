#pragma once
#include <stdint.h>
#include <stddef.h>
#ifdef __cplusplus
extern "C" {
#endif

// The dashboard owns one menu on the UI thread. The native layer copies all
// labels during a refresh and drops the callback before returning from stop.
typedef void (*MdTrayCallback)(const void *context, int action);
typedef struct {
    const char *label;
    int action, enabled, checked;
} MdTrayItem;
int md_tray_start(void *window, const void *context, MdTrayCallback callback);
void md_tray_update(const char *tip, const MdTrayItem *items, size_t count);
int md_tray_show(int visible);
void md_tray_stop(void);
#ifdef _WIN32
int md_tray_reopen(void);
void md_tray_wake(void);
void md_tray_pairing_tick(void);
#endif

// Clipboard data is borrowed only for the duration of the callback.
enum { MD_CLIP_TEXT = 1, MD_CLIP_PNG = 2, MD_CLIP_DIB = 3 };

typedef void (*MdClipReceiver)(void *, int, const uint8_t *, size_t);
uint64_t md_clip_revision(void);
int md_clip_read(uint64_t expected, void *context, MdClipReceiver receive);
uint64_t md_clip_write(uint64_t expected, int kind, const uint8_t *data, size_t len,
                       const uint8_t *bitmap, size_t size);

typedef struct {
    int x, y;
} MdPoint;

typedef struct {
    int x, y, w, h;
} MdRect;

typedef struct {
    int w, h, scale;
    MdRect work;
} MdScreen;

typedef struct {
    uint32_t window, pid;
} MdSource;

typedef struct {
    const uint8_t *pixels;
    int w, h, stride;
} MdPixels;

// Only windows owned by this app forward keyboard input. While actively
// driving Windows the Mac can route pointer events without keyboard focus.
enum { MD_PAD = 0, MD_VIEW = 1 };

enum {
    MD_MOVE = 1,
    MD_BUTTON,
    MD_SCROLL,
    MD_TEXT,
    MD_KEY,
    MD_BLUR,
    MD_DISMISS,
    MD_SIZE,
    MD_WATCHDOG,
    MD_ACTIVATE,
    MD_ZOOM,
    MD_MINIMIZED,
    MD_PHYSICAL,
    MD_PAUSE_KEYS,
    MD_RELAY_BUTTON,
    MD_DEFERRED_RESULT,
    MD_RETURN_RESULT
};

#define MD_OWN_POINTER INT64_C(0x4d446f7773507472)

enum { MD_SHIFT = 1, MD_PRIMARY = 2, MD_ALT = 4, MD_CTRL = 8 };

enum { MD_LEFT = 1, MD_RIGHT = 2, MD_MIDDLE = 4 };

enum { MD_FOLLOW = 0, MD_PARK = 1, MD_RESTORE = 2, MD_RESIZE = 3 };

enum { MD_TRANSIT = 0, MD_WINDOW = 1, MD_DROP = 2 };

// Async notifications from owned windows to the session thread.
void md_emit(int target, int kind, int a, int b, int c, int d, const char *utf8);
MdScreen md_display(void);
MdPoint md_pointer(void);
int md_buttons(void);
void md_place_cursor(MdPoint p);
// Normal desktop input, used only by the paired machine's active cursor.
void md_mouse(MdPoint p, int kind, int a, int b, int held);
void md_physical(int code, int down);
int md_unlocked(void);
// Native source window. All changes revalidate both the window ID and owner.
MdSource md_pick(MdPoint p);
int md_bounds_of(MdSource s, MdRect *out);
// 1 is minimized, 0 is still open, -1 is no longer the same window.
int md_source_state(MdSource s);
int md_reopen_source(MdSource s);
int md_minimize_source(MdSource s);
int md_close_source(MdSource s);
int md_source_scale(MdSource s);
int md_caption(MdSource s, char *out, int size);
void md_end_drag(MdSource s);
int md_moving(MdSource s);
int md_place(MdSource s, MdRect rect, int mode);
int md_target(MdSource s, MdPoint pos, int kind, int a, int b, int held, const char *utf8);
void md_forget(MdSource s);

enum { MD_WEST = 0, MD_EAST = 1, MD_NORTH = 2, MD_SOUTH = 3 };

int md_arrange(int edge, int width, int height, MdRect *out);
int md_slot_active(MdRect expected);
int md_borrowing_pointer(void);
void md_return_cursor(MdPoint point);
void md_close_slot(void);
int md_over_source(MdSource s, MdPoint point);
#ifdef _WIN32
int md_frame_hit(MdSource s, MdPoint local);
int md_closed_frame(MdSource s);
#endif
int md_direct_begin(MdSource s, MdPoint point);
int md_direct_end(void);

enum { MD_ARROW = 0, MD_IBEAM = 1, MD_HAND = 2, MD_CROSS = 3 };

int md_shape(MdSource s, MdPoint point);
void md_view_shape(int value);
// Local geometry only. No text, selection offsets or OS handles cross the wire.
int md_read_caret(MdSource s, MdRect *out);
void md_view_caret(MdRect r);
#ifdef _WIN32
void md_interacting(MdSource s);
void md_end_interaction(MdSource s);
void md_remember_focus(MdSource s);
void md_resume_edit(MdSource s);
int md_pad_owns_source(MdSource s);
int md_native_content(MdSource s);
int md_pad_menu(MdSource s);
int md_context_active(MdSource s);

// A successful deferred context click can transfer the active pointer
// to the session. It then owns the matching md_direct_end call.
enum { MD_CONTEXT_HELD = 2 };

int md_context_release(MdSource s, MdPoint local, MdPoint *at);
int md_direct_active(void);
void md_expect_menu(void);
void md_menu_point(MdSource s, MdPoint point);
int md_menu_origin(MdSource s, MdPoint *point);
void md_end_edit(MdSource s);
void md_shortcut(int key, int modifiers);
int md_windows_slot(MdRect *out);
int md_recovery_slot(MdRect *out);
int md_is_zako(int x, int y);
int md_pad_active(void);
int md_view_motion(uint32_t since_ms);
void md_poll_pointer(void);
int md_display_source(MdSource s);
#endif
int md_local_target(MdSource s, MdPoint pos, int kind, int a, int b, int held, const char *text);
void md_hover_state(MdSource s, int keep);
#ifdef __APPLE__
int md_drive_buttons(void);
int md_pointer_stream(void);
void md_resume_source_keys(MdSource s);
void md_end_pointer_stream(void);
int md_on_auxiliary(MdPoint p);
void md_menu_begin(MdSource s, MdPoint anchor, uint32_t display);
void md_menu_end(MdSource s);
int md_menu_map(MdSource s, MdPoint local, MdPoint *screen);
int md_menu_owns(MdSource s, uint32_t window);
void md_check_pointer(void);
int md_auxiliary(MdRect *r);
void md_remove_auxiliary(void);
uint32_t md_linked_display(void);
void md_recovery_prepare(uint32_t onlyPID);
void md_recovery_watch(MdSource source, MdRect home);
void md_recovery_release(MdSource source);
#endif
void md_recovery_poll(void);
void md_recovery_stop(void);
void *md_camera(MdSource s);
int md_next_frame(void *camera, MdPixels *frame);
void md_close_camera(void *camera);

// Desktop clients create these windows lazily, only after mutual approval.
void md_language(int english);
void md_init(void);
void md_select_view(int token);
void md_poll(void);
void md_shutdown(void);
int md_start_pad(void);
void md_stop_pad(MdPoint p);
MdPoint md_delta(void);
void md_view_position(MdRect r, int phase, const char *title);
void md_view_pixels(const uint8_t *bgra, int w, int h);
#ifdef _WIN32
void md_view_patch(const uint8_t *bgra, int w, int h, MdRect dirty);
#endif
void md_view_hide(void);
void md_view_conceal(void);
void md_view_minimize(void);
void md_view_focus(MdPoint p);
int md_view_focused(void);
int md_view_at(MdPoint p);
#ifdef __cplusplus
}
#endif
