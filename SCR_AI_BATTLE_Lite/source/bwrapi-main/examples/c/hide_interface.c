/* An in-game module in C: it hides the game's own interface so a custom overlay (bwr_draw) can stand
   in its place, as a streaming or observer tool does. On load it hides the HUD; the player toggles the
   HUD with 'H' and the world with 'J'. It shows bwr_ui_hide with an input callback, with no new offsets.
   Build in a Visual Studio developer prompt of the game's bit width, <zip> being the unpacked
   bwrapi-windows.zip (the module goes beside bwrapi.dll):
     x64: cl /LD /I<zip>\include hide_interface.c /Fe<zip>\x64\hide_interface.dll /link <zip>\x64\bwrapi.lib user32.lib
     x86: cl /LD /I<zip>\include hide_interface.c /Fe<zip>\x86\hide_interface.dll /link <zip>\x86\bwrapi.lib user32.lib
   Load it into a running game with the bwrapi-inject.exe of the same folder:
     <zip>\x64\bwrapi-inject <game PID> <zip>\x64\hide_interface.dll hide_interface_callwndproc */
#include <windows.h>

#include "bwrapi.h"

#ifdef _M_IX86
#pragma comment(linker, "/EXPORT:hide_interface_callwndproc=_hide_interface_callwndproc@12")
#else
#pragma comment(linker, "/EXPORT:hide_interface_callwndproc")
#endif

static BwrSession* session;
/* The parts hidden now, an OR of BWR_PART_*. */
static uint32_t hidden;

static void apply(void) {
    bwr_ui_hide(session, hidden);
}

/* Called by the game on the game thread for each key and mouse message of the player, before the game
   handles it. 'H' toggles the HUD, 'J' the world; the module keeps those keys from the game. */
static int32_t on_input(const BwrInput* event, void* user) {
    (void)user;
    if (event->kind != BWR_INPUT_KEY_DOWN) {
        return 0;
    }
    if (event->key == 'H') {
        hidden ^= BWR_PART_HUD;
        apply();
        return 1;
    }
    if (event->key == 'J') {
        hidden ^= BWR_PART_WORLD;
        apply();
        return 1;
    }
    return 0;
}

LRESULT CALLBACK hide_interface_callwndproc(int code, WPARAM wparam, LPARAM lparam) {
    HMODULE self;
    if (session == NULL) {
        if (GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_PIN,
                               (LPCWSTR)on_input, &self) &&
            bwr_open_self(&session) == BWR_OK) {
            if (bwr_input_callback_set(session, on_input, NULL) != BWR_OK) {
                bwr_close(session);
                session = NULL;
            } else {
                hidden = BWR_PART_HUD;
                apply();
            }
        }
    }
    return CallNextHookEx(NULL, code, wparam, lparam);
}
