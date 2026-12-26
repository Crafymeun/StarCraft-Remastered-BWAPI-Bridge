/* An in-game module in C: the player drags the screen with the middle mouse button, and the module
   keeps the 'P' key from the game. It shows how an input callback (bwr_input_callback_set) turns the
   player's own mouse and keys into a custom interface, taking the events it uses away from the game
   and leaving the rest, with no new game offsets.
   Build in a Visual Studio developer prompt of the game's bit width, <zip> being the unpacked
   bwrapi-windows.zip (the module goes beside bwrapi.dll):
     x64: cl /LD /I<zip>\include overlay_pan.c /Fe<zip>\x64\overlay_pan.dll /link <zip>\x64\bwrapi.lib user32.lib
     x86: cl /LD /I<zip>\include overlay_pan.c /Fe<zip>\x86\overlay_pan.dll /link <zip>\x86\bwrapi.lib user32.lib
   Load it into a running game with the bwrapi-inject.exe of the same folder:
     <zip>\x64\bwrapi-inject <game PID> <zip>\x64\overlay_pan.dll overlay_pan_callwndproc */
#include <windows.h>

#include "bwrapi.h"

#ifdef _M_IX86
#pragma comment(linker, "/EXPORT:overlay_pan_callwndproc=_overlay_pan_callwndproc@12")
#else
#pragma comment(linker, "/EXPORT:overlay_pan_callwndproc")
#endif

static BwrSession* session;
/* The screen's top-left in map pixels, read each frame so the input callback can pan from it. */
static int32_t screen_x, screen_y;
/* While the middle button is held: the screen and the cursor where the drag began. */
static int dragging;
static int32_t drag_from_x, drag_from_y, drag_at_x, drag_at_y;

/* Called by the game once per game frame, on the game thread. Reads where the screen is now. */
static void on_frame(void* user) {
    const BwrFrame* frame;
    (void)user;
    if (bwr_acquire(session, &frame) != BWR_OK) {
        return;
    }
    if (frame->viewport && frame->viewport->rows >= 1) {
        screen_x = frame->viewport->x[0];
        screen_y = frame->viewport->y[0];
    }
    bwr_release(frame);
}

static void move_screen(int32_t x, int32_t y) {
    BwrCommand command = bwr_command_set_screen_position(x < 0 ? 0 : x, y < 0 ? 0 : y);
    uint64_t id;
    bwr_submit(session, &command, 1, sizeof command, &id);
}

/* Called by the game on the game thread for each mouse and key message of the player, before the
   game handles it. A nonzero result keeps the message from the game. One game pixel of the screen is
   one map pixel, so the cursor's travel since the drag began moves the screen the opposite way. */
static int32_t on_input(const BwrInput* event, void* user) {
    (void)user;
    if (event->button == BWR_BUTTON_MIDDLE && event->kind == BWR_INPUT_MOUSE_DOWN) {
        dragging = 1;
        drag_from_x = screen_x;
        drag_from_y = screen_y;
        drag_at_x = event->x;
        drag_at_y = event->y;
        return 1;
    }
    if (dragging && event->kind == BWR_INPUT_MOUSE_MOVE) {
        move_screen(drag_from_x - (event->x - drag_at_x), drag_from_y - (event->y - drag_at_y));
        return 1;
    }
    if (dragging && event->button == BWR_BUTTON_MIDDLE && event->kind == BWR_INPUT_MOUSE_UP) {
        dragging = 0;
        return 1;
    }
    /* Keep the 'P' key (down, up and the character) from the game, to show key filtering. */
    if (event->key == 'P' && (event->kind == BWR_INPUT_KEY_DOWN || event->kind == BWR_INPUT_KEY_UP)) {
        return 1;
    }
    if (event->kind == BWR_INPUT_CHAR && (event->key == 'P' || event->key == 'p')) {
        return 1;
    }
    return 0;
}

LRESULT CALLBACK overlay_pan_callwndproc(int code, WPARAM wparam, LPARAM lparam) {
    HMODULE self;
    if (session == NULL) {
        if (GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_PIN,
                               (LPCWSTR)on_frame, &self) &&
            bwr_open_self(&session) == BWR_OK) {
            if (bwr_subscribe(session, BWR_SOURCE_VIEWPORT) != BWR_OK ||
                bwr_frame_callback_set(session, on_frame, NULL) != BWR_OK ||
                bwr_input_callback_set(session, on_input, NULL) != BWR_OK) {
                bwr_close(session);
                session = NULL;
            }
        }
    }
    return CallNextHookEx(NULL, code, wparam, lparam);
}
