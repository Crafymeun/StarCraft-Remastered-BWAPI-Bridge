/* An in-game module in C: draws at the resolution the game renders in (BWR_RESOLUTION_RENDER) with the
   game's renderer: a rounded translucent panel with a soft shadow, a sprite of an image the module
   registered (bwr_image_set), a badge that stays on a place of the map (BWR_COORDINATES_MAP_ANCHOR) and a
   background box sized to its text by bwr_text_size (the game's own font is measured on the game thread, which is why this is a module in the game).
   Build in a Visual Studio developer prompt of the game's bit width, <zip> being the unpacked
   bwrapi-windows.zip (the module goes beside bwrapi.dll):
     x64: cl /LD /I<zip>\include sharp_overlay.c /Fe<zip>\x64\sharp_overlay.dll /link <zip>\x64\bwrapi.lib user32.lib
     x86: cl /LD /I<zip>\include sharp_overlay.c /Fe<zip>\x86\sharp_overlay.dll /link <zip>\x86\bwrapi.lib user32.lib
   Load it into a running game with the bwrapi-inject.exe of the same folder:
     <zip>\x64\bwrapi-inject <game PID> <zip>\x64\sharp_overlay.dll sharp_overlay_callwndproc */
#include <windows.h>

#include "bwrapi.h"

#ifdef _M_IX86
#pragma comment(linker, "/EXPORT:sharp_overlay_callwndproc=_sharp_overlay_callwndproc@12")
#else
#pragma comment(linker, "/EXPORT:sharp_overlay_callwndproc")
#endif

#define TITLE "Sharp overlay"
#define BADGE "Base"
#define ICON 1
#define SIDE 32
#define RGBA(r, g, b, a) ((uint32_t)(r) | (uint32_t)(g) << 8 | (uint32_t)(b) << 16 | (uint32_t)(a) << 24)

static BwrSession* session;
static uint8_t icon[SIDE * SIDE * 4];
static int anchored;
static int32_t anchor_x, anchor_y;

/* A disc that shades from orange to yellow; alpha 0 outside it. */
static void make_icon(void) {
    int x, y;

    for (y = 0; y < SIDE; y++) {
        for (x = 0; x < SIDE; x++) {
            uint8_t* pixel = icon + (y * SIDE + x) * 4;
            int dx = 2 * x - (SIDE - 1), dy = 2 * y - (SIDE - 1);

            pixel[0] = 255;
            pixel[1] = (uint8_t)(120 + y * 4);
            pixel[2] = 40;
            pixel[3] = dx * dx + dy * dy < SIDE * SIDE ? 255 : 0;
        }
    }
}

static BwrShape box(int x1, int y1, int x2, int y2, uint32_t color, int radius, int feather) {
    BwrShape shape = {0};

    shape.kind = BWR_SHAPE_BOX;
    shape.coordinates = BWR_COORDINATES_SCREEN;
    shape.solid = 1;
    shape.x1 = x1;
    shape.y1 = y1;
    shape.x2 = x2;
    shape.y2 = y2;
    shape.color = color;
    shape.radius = radius;
    shape.feather = feather;
    return shape;
}

static BwrShape sprite(int x1, int y1, int x2, int y2) {
    BwrShape shape = box(x1, y1, x2, y2, RGBA(255, 255, 255, 255), 0, 0);

    shape.kind = BWR_SHAPE_SPRITE;
    shape.image = ICON;
    return shape;
}

static BwrShape text_at(int x, int y, int size, uint32_t offset, uint32_t length) {
    BwrShape shape = {0};

    shape.kind = BWR_SHAPE_TEXT;
    shape.coordinates = BWR_COORDINATES_SCREEN;
    shape.text_size = (uint8_t)size;
    shape.x1 = x;
    shape.y1 = y;
    shape.data_offset = offset;
    shape.data_len = length;
    return shape;
}

/* The shape's coordinates count from the map point the badge stands on. */
static BwrShape on_map(BwrShape shape) {
    shape.coordinates = BWR_COORDINATES_MAP_ANCHOR;
    shape.anchor_x = anchor_x;
    shape.anchor_y = anchor_y;
    return shape;
}

/* Called by the game once per game frame, on the game thread, while the game waits. */
static void on_frame(void* user) {
    static const char text[] = TITLE BADGE;
    const uint32_t badge_offset = sizeof(TITLE) - 1;
    const BwrFrame* frame;
    const BwrViewport* view;
    BwrShape shapes[16], title_shape, badge_shape;
    BwrDrawList list = {0};
    int32_t title_width, title_height, badge_width, badge_height;
    int height, unit, pad, n = 0, i;

    (void)user;
    if (bwr_acquire(session, &frame) != BWR_OK) {
        return;
    }
    view = frame->viewport;
    height = view != NULL && view->rows >= 1 ? view->render_height[0] : 0;
    if (height > 0 && !anchored) {
        /* The badge stands on the map point at the middle of the screen when the module starts. */
        anchor_x = view->x[0] + view->width[0] / 2;
        anchor_y = view->y[0] + view->height[0] / 2;
        anchored = 1;
    }
    bwr_release(frame);
    /* The render size is unknown until the game has drawn a screen, and bwr_text_size fails until then. */
    title_shape = text_at(0, 0, 1, 0, 0);
    badge_shape = text_at(0, 0, 0, 0, 0);
    if (height <= 0 ||
        bwr_text_size(session, &title_shape, sizeof(title_shape), TITLE, sizeof(TITLE) - 1, BWR_RESOLUTION_RENDER, &title_width, &title_height) != BWR_OK ||
        bwr_text_size(session, &badge_shape, sizeof(badge_shape), BADGE, sizeof(BADGE) - 1, BWR_RESOLUTION_RENDER, &badge_width, &badge_height) != BWR_OK) {
        return;
    }
    unit = height / 480 > 1 ? height / 480 : 1; /* sizes are in render pixels: scale them with the screen */
    pad = 6 * unit;

    /* (a) The shadow is the panel's shape, moved and faded; the panel above it is translucent. */
    shapes[n++] = box(24 * unit, 28 * unit, 324 * unit, 108 * unit, RGBA(0, 0, 0, 170), 12 * unit, 16 * unit);
    shapes[n++] = box(20 * unit, 20 * unit, 320 * unit, 100 * unit, RGBA(16, 32, 72, 190), 12 * unit, 0);
    /* (b) The registered image, which the renderer smooths at any size. */
    shapes[n++] = sprite(32 * unit, 32 * unit, 64 * unit, 64 * unit);
    /* (d) The box is as big as the measured text and its padding; the text goes above every box. */
    shapes[n++] = box(76 * unit, 32 * unit, 76 * unit + title_width + 2 * pad, 32 * unit + title_height + 2 * pad, RGBA(0, 0, 0, 150), 6 * unit, 0);
    shapes[n++] = text_at(76 * unit + pad, 32 * unit + pad, 1, 0, sizeof(TITLE) - 1);
    /* (c) The badge keeps its size on the screen and follows its map point as the screen scrolls. */
    if (anchored) {
        int top = -(badge_height + 2 * pad + 8 * unit);

        shapes[n++] = on_map(box(-badge_width / 2 - pad, top, badge_width / 2 + pad, top + badge_height + 2 * pad, RGBA(0, 0, 0, 180), 6 * unit, 0));
        shapes[n++] = on_map(text_at(-badge_width / 2, top + pad, 0, badge_offset, sizeof(BADGE) - 1));
        shapes[n++] = on_map(sprite(-4 * unit, -4 * unit, 4 * unit, 4 * unit));
    }

    list.size = sizeof(list);
    list.shapes = shapes;
    list.count = (uint32_t)n;
    list.shape_size = sizeof(shapes[0]);
    list.text = text;
    list.text_bytes = sizeof(text) - 1;
    list.colors = BWR_COLORS_RGBA;
    list.resolution = BWR_RESOLUTION_RENDER;
    for (i = 0; i < 32; i++) {
        list.text_colors[i] = RGBA(255, 255, 255, 255);
    }
    bwr_draw(session, &list);
}

LRESULT CALLBACK sharp_overlay_callwndproc(int code, WPARAM wparam, LPARAM lparam) {
    HMODULE self;

    if (session == NULL) {
        /* The injector removes its hook right after this message, but the frame callback keeps
           running from this DLL, so it must stay loaded. */
        if (GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_PIN,
                               (LPCWSTR)on_frame, &self) &&
            bwr_open_self(&session) == BWR_OK) {
            make_icon();
            if (bwr_image_set(session, ICON, SIDE, SIDE, icon, 0) != BWR_OK ||
                bwr_subscribe(session, BWR_SOURCE_VIEWPORT) != BWR_OK ||
                bwr_frame_callback_set(session, on_frame, NULL) != BWR_OK) {
                bwr_close(session);
                session = NULL;
            }
        }
    }
    return CallNextHookEx(NULL, code, wparam, lparam);
}
