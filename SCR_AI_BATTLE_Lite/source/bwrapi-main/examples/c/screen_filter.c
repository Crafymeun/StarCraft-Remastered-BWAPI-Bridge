/* An in-game module in C: the player types /tint, /scanline, /vignette or /off in the game's chat to
   put a filter over the whole game screen (bwr_filter_set) or take it away. It keeps those lines from
   the game with the chat capture (bwr_chat_capture) and sends every other typed line on.
   Build in a Visual Studio developer prompt of the game's bit width, <zip> being the unpacked
   bwrapi-windows.zip (the module goes beside bwrapi.dll):
     x64: cl /LD /I<zip>\include screen_filter.c /Fe<zip>\x64\screen_filter.dll /link <zip>\x64\bwrapi.lib user32.lib
     x86: cl /LD /I<zip>\include screen_filter.c /Fe<zip>\x86\screen_filter.dll /link <zip>\x86\bwrapi.lib user32.lib
   Load it into a running game with the bwrapi-inject.exe of the same folder:
     <zip>\x64\bwrapi-inject <game PID> <zip>\x64\screen_filter.dll screen_filter_callwndproc */
#include <string.h>
#include <windows.h>

#include "bwrapi.h"

#ifdef _M_IX86
#pragma comment(linker, "/EXPORT:screen_filter_callwndproc=_screen_filter_callwndproc@12")
#else
#pragma comment(linker, "/EXPORT:screen_filter_callwndproc")
#endif

static BwrSession* session;
/* The command takes the line by pointer and runs after the callback returns, so the line is static. */
static char chat_text[2048];

/* Returns 1 when `text` is one of the module's commands, 0 for any other line. */
static int apply(const char* text) {
    /* Tint: red, green, blue and alpha, each 0 to 1; its opacity is the strength times the alpha. */
    static const float red[4] = {1.0f, 0.0f, 0.0f, 1.0f};

    if (strcmp(text, "/tint") == 0) {
        bwr_filter_set(session, BWR_FILTER_TINT, 0.25f, red, 4);
    } else if (strcmp(text, "/scanline") == 0) {
        bwr_filter_set(session, BWR_FILTER_SCANLINE, 0.5f, NULL, 0);
    } else if (strcmp(text, "/vignette") == 0) {
        bwr_filter_set(session, BWR_FILTER_VIGNETTE, 0.8f, NULL, 0);
    } else if (strcmp(text, "/off") == 0) {
        bwr_filter_set(session, BWR_FILTER_NONE, 0.0f, NULL, 0);
    } else {
        return 0;
    }
    return 1;
}

/* Called by the game once per game frame, on the game thread, while the game waits. */
static void on_frame(void* user) {
    BwrCommand say = {0};
    BwrChat line;
    uint32_t length;
    uint64_t id;

    (void)user;
    for (;;) {
        line.size = sizeof(line);
        if (bwr_chat_next(session, &line, chat_text, sizeof(chat_text), &length) != BWR_OK || line.kind == 0) {
            break;
        }
        if (length >= sizeof(chat_text)) {
            break; /* longer than any line the chat box takes: it stays the next line */
        }
        if (line.kind != BWR_CHAT_SENT) {
            continue; /* a line another player sent */
        }
        if (!apply(chat_text)) {
            say = bwr_command_send_text(chat_text, 0);
            bwr_submit(session, &say, 1, sizeof(say), &id); /* runs when this callback returns */
            break; /* the next line would overwrite the text the command points at */
        }
    }
}

LRESULT CALLBACK screen_filter_callwndproc(int code, WPARAM wparam, LPARAM lparam) {
    HMODULE self;

    if (session == NULL) {
        /* The injector removes its hook right after this message, but the frame callback keeps
           running from this DLL, so it must stay loaded. */
        if (GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_PIN,
                               (LPCWSTR)on_frame, &self) &&
            bwr_open_self(&session) == BWR_OK &&
            (bwr_frame_callback_set(session, on_frame, NULL) != BWR_OK ||
             bwr_chat_capture(session, 1) != BWR_OK)) {
            bwr_close(session);
            session = NULL;
        }
    }
    return CallNextHookEx(NULL, code, wparam, lparam);
}
