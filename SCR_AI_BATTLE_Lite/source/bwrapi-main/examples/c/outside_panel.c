/* A program outside the game draws on the game's screen and takes the clicks inside what it draws: a translucent
   rounded panel with text in an installed font, and a count of the left clicks in the panel, which the game does not
   see. Run it for <seconds> (default 30): outside_panel <pid> [seconds].
   The game must run the in-game DLL of this build (BWR_CAP_SCREEN): a game started with bwr_start has it, or inject
   it as submit_move.c says. Nothing is injected by this program itself.
   Build in a Visual Studio developer prompt, <zip> being the unpacked bwrapi-windows.zip:
     x64 prompt: cl /I<zip>\include outside_panel.c <zip>\x64\bwrapi.lib
     x86 prompt: cl /I<zip>\include outside_panel.c <zip>\x86\bwrapi.lib
   Run it with the bwrapi.dll of the same folder as the .lib beside outside_panel.exe. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#include "bwrapi.h"

#define RGBA(r, g, b, a) ((uint32_t)(r) | (uint32_t)(g) << 8 | (uint32_t)(b) << 16 | (uint32_t)(a) << 24)
#define FONT 1

/* The panel's rectangle in render pixels: the pixels the game renders the screen in (BWR_RESOLUTION_RENDER). */
#define LEFT 40
#define TOP 40
#define RIGHT 400
#define BOTTOM 140

static BwrShape box(uint32_t color, int solid) {
    BwrShape shape = {0};

    shape.kind = BWR_SHAPE_BOX;
    shape.coordinates = BWR_COORDINATES_SCREEN;
    shape.solid = (uint8_t)solid;
    shape.x1 = LEFT;
    shape.y1 = TOP;
    shape.x2 = RIGHT;
    shape.y2 = BOTTOM;
    shape.color = color;
    shape.radius = 16; /* rounded corners */
    shape.stroke = 2;  /* the width of the outline of a shape that is not solid */
    return shape;
}

int main(int argc, char** argv) {
    BwrSession* session;
    BwrStatus status;
    uint64_t capabilities = 0, screen_updates = 0;
    const int32_t panel[4] = {LEFT, TOP, RIGHT, BOTTOM};
    const BwrFont font = {sizeof(BwrFont), BWR_FONT_SOURCE_SYSTEM, 0, 22.0f, 600, 0, "Segoe UI"};
    int clicks = 0;
    time_t end;

    if (argc < 2) {
        fprintf(stderr, "usage: outside_panel <pid> [seconds]\n");
        return 2;
    }
    end = time(NULL) + (argc > 2 ? atoi(argv[2]) : 30);
    if (bwr_open((uint32_t)strtoul(argv[1], NULL, 10), &session) != BWR_OK) {
        fprintf(stderr, "open: %s\n", bwr_last_error(NULL));
        return 1;
    }
    if (bwr_capabilities(session, &capabilities) != BWR_OK || !(capabilities & BWR_CAP_SCREEN)) {
        fprintf(stderr, "the game runs no in-game DLL of this build that draws: %s\n", bwr_last_error(session));
        bwr_close(session);
        return 1;
    }
    /* Font 1 is the family "Segoe UI" at 22 render pixels, semi-bold; font 0 is the game's own. */
    if (bwr_font_set(session, FONT, &font) != BWR_OK ||
        /* The clicks and wheel turns inside the panel go to this session's queue and not to the game. */
        bwr_input_capture(session, 0, BWR_RESOLUTION_RENDER, panel, 1) != BWR_OK) {
        fprintf(stderr, "setup: %s\n", bwr_last_error(session));
        bwr_close(session);
        return 1;
    }

    while (time(NULL) < end) {
        BwrInput events[16];
        BwrShape shapes[3];
        BwrDrawList list = {0};
        char text[64];
        uint32_t count, i;
        uint64_t lost;
        int length;

        /* Draw once per screen update of the game, as the game's own overlays do. */
        status = bwr_render_wait(session, 200, &screen_updates);
        if (status == BWR_TIMEOUT) {
            continue;
        }
        if (status != BWR_OK) {
            fprintf(stderr, "wait: %s\n", bwr_last_error(session)); /* BWR_GONE: the game ended */
            break;
        }
        do {
            count = 0;
            if (bwr_input_poll(session, events, sizeof(events[0]), 16, &count, &lost) != BWR_OK) {
                break;
            }
            for (i = 0; i < count; i++) {
                clicks += events[i].kind == BWR_INPUT_MOUSE_DOWN && events[i].button == BWR_BUTTON_LEFT;
            }
        } while (count == 16);

        length = snprintf(text, sizeof(text), "Outside panel\nClicks: %d", clicks);
        shapes[0] = box(RGBA(10, 20, 40, 170), 1);
        shapes[1] = box(RGBA(120, 200, 255, 230), 0);
        shapes[2] = (BwrShape){0};
        shapes[2].kind = BWR_SHAPE_TEXT;
        shapes[2].coordinates = BWR_COORDINATES_SCREEN;
        shapes[2].x1 = LEFT + 20;
        shapes[2].y1 = TOP + 16;
        shapes[2].color = RGBA(255, 255, 255, 255);
        shapes[2].font = FONT;
        shapes[2].data_len = (uint32_t)length;
        shapes[2].wrap_width = RIGHT - LEFT - 40;

        list.size = sizeof(list);
        list.shapes = shapes;
        list.count = 3;
        list.shape_size = sizeof(shapes[0]);
        list.text = text;
        list.text_bytes = (uint32_t)length;
        list.colors = BWR_COLORS_RGBA;
        list.resolution = BWR_RESOLUTION_RENDER;
        if (bwr_draw(session, &list) != BWR_OK) {
            fprintf(stderr, "draw: %s\n", bwr_last_error(session));
            break;
        }
    }
    bwr_draw(session, NULL); /* the drawing and the capture also end when the session closes */
    bwr_close(session);
    printf("%d clicks in the panel\n", clicks);
    return 0;
}
