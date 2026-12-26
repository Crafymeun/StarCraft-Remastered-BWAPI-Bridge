/* An in-game module in C: once per game frame it draws the frame number, a box and a small image
   on the game screen, on the first frame of a match it sends a chat line, and a left click in the
   box, which it keeps from the game, turns the box red or green.
   Build in a Visual Studio developer prompt of the game's bit width, <zip> being the unpacked
   bwrapi-windows.zip (the module goes beside bwrapi.dll):
     x64: cl /LD /I<zip>\include in_game_module.c /Fe<zip>\x64\in_game_module.dll /link <zip>\x64\bwrapi.lib user32.lib
     x86: cl /LD /I<zip>\include in_game_module.c /Fe<zip>\x86\in_game_module.dll /link <zip>\x86\bwrapi.lib user32.lib
   Load it into a running game with the bwrapi-inject.exe of the same folder:
     <zip>\x64\bwrapi-inject <game PID> <zip>\x64\in_game_module.dll in_game_module_callwndproc
   The injector loads bwrapi.dll first when the game does not run it yet. Closing the game unloads
   the module; injecting the same file again does not load a second copy. */
#include <stdio.h>
#include <windows.h>

#include "bwrapi.h"

/* The export the injector looks up by this name. */
#ifdef _M_IX86
#pragma comment(linker, "/EXPORT:in_game_module_callwndproc=_in_game_module_callwndproc@12")
#else
#pragma comment(linker, "/EXPORT:in_game_module_callwndproc")
#endif

static BwrSession* session;
static uint32_t greeted_match;
static uint32_t box_color = 0xff00ff00u; /* opaque green: the bytes are R, G, B, A in memory order */

#define IMAGE_SIDE 16
static uint8_t image[IMAGE_SIDE * IMAGE_SIDE * 4];

/* Called by the game once per game frame, on the game thread, while the game waits. */
static void on_frame(void* user) {
    const BwrFrame* frame;
    BwrShape shapes[3] = {{0}};
    BwrDrawList list = {0};
    BwrCommand say = {0};
    char text[32];
    uint64_t id;
    int length, i, x, y;

    (void)user;
    if (bwr_acquire(session, &frame) != BWR_OK) {
        return;
    }
    length = sprintf_s(text, sizeof text, "frame %u", frame->game_frame);

    shapes[0].kind = BWR_SHAPE_TEXT;
    shapes[0].coordinates = BWR_COORDINATES_SCREEN;
    shapes[0].text_size = 1;
    shapes[0].x1 = 12;
    shapes[0].y1 = 12;
    shapes[0].data_len = (uint32_t)length;
    shapes[1].kind = BWR_SHAPE_BOX;
    shapes[1].coordinates = BWR_COORDINATES_SCREEN;
    shapes[1].x1 = 8;
    shapes[1].y1 = 8;
    shapes[1].x2 = 104;
    shapes[1].y2 = 32;
    shapes[1].color = box_color;
    /* An image is rows of R, G, B, A bytes, top row first; a pixel with alpha 0 is left out. */
    for (y = 0; y < IMAGE_SIDE; y++) {
        for (x = 0; x < IMAGE_SIDE; x++) {
            uint8_t* pixel = image + (y * IMAGE_SIDE + x) * 4;
            pixel[0] = (uint8_t)(x * 16);
            pixel[1] = (uint8_t)(y * 16);
            pixel[2] = 0x80;
            pixel[3] = (x + y) % 8 == 7 ? 0 : 0xff;
        }
    }
    shapes[2].kind = BWR_SHAPE_IMAGE;
    shapes[2].coordinates = BWR_COORDINATES_SCREEN;
    shapes[2].x1 = 112;
    shapes[2].y1 = 8;
    shapes[2].x2 = 112 + IMAGE_SIDE * 2; /* drawn at twice its size */
    shapes[2].y2 = 8 + IMAGE_SIDE * 2;
    shapes[2].extra1 = IMAGE_SIDE;
    shapes[2].extra2 = IMAGE_SIDE;
    shapes[2].data_len = sizeof(image);
    list.size = sizeof(list);
    list.count = 3;
    list.shapes = shapes;
    list.shape_size = sizeof(shapes[0]);
    list.text = text;
    list.text_bytes = (uint32_t)length;
    list.pixels = image;
    list.pixel_bytes = sizeof(image);
    list.colors = BWR_COLORS_RGBA;
    for (i = 0; i < 32; i++) {
        list.text_colors[i] = 0xffffffffu; /* white for every text color code */
    }
    bwr_draw(session, &list); /* the list is copied; it stays until this session's next call */

    if (frame->match_id != greeted_match) {
        greeted_match = frame->match_id;
        say = bwr_command_send_text("hello from an in-game module", 0);
        bwr_submit(session, &say, 1, sizeof(say), &id); /* runs at this frame boundary */
    }
    bwr_release(frame);
}

/* Called by the game on the game thread for each mouse and key message of the player, before the
   game handles it. A nonzero result keeps the message from the game. */
static int32_t on_input(const BwrInput* event, void* user) {
    (void)user;
    if (event->kind != BWR_INPUT_MOUSE_DOWN || event->button != BWR_BUTTON_LEFT ||
        event->x < 8 || event->x > 104 || event->y < 8 || event->y > 32) {
        return 0;
    }
    box_color = box_color == 0xff00ff00u ? 0xff0000ffu : 0xff00ff00u;
    return 1;
}

/* The WH_CALLWNDPROC hook procedure the injector runs on the game thread. It starts the module
   and passes the message on. */
LRESULT CALLBACK in_game_module_callwndproc(int code, WPARAM wparam, LPARAM lparam) {
    HMODULE self;

    if (session == NULL) {
        /* The injector removes its hook right after this message, but the frame callback keeps
           running from this DLL, so it must stay loaded. */
        if (GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_PIN,
                               (LPCWSTR)on_frame, &self) &&
            bwr_open_self(&session) == BWR_OK &&
            (bwr_frame_callback_set(session, on_frame, NULL) != BWR_OK ||
             bwr_input_callback_set(session, on_input, NULL) != BWR_OK)) {
            bwr_close(session);
            session = NULL;
        }
    }
    return CallNextHookEx(NULL, code, wparam, lparam);
}
