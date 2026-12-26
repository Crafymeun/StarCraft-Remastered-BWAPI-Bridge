/* A program outside the game decorates its screen from what happens in the match: health bars that stay on the
   damaged units of the local player and shrink with their hit points, the minimap's own unit dots hidden and drawn
   again by the program, and an alert panel (glass over the game's world, sliding in and out) with a beep for each unit
   lost and for an attack. Run it for <seconds> (default 60): unit_alerts <pid> [seconds].
   The game must run the in-game DLL of this build with BWR_CAP_SCREEN, BWR_CAP_SCREEN_PARTS and BWR_CAP_EVENTS (a game
   started with bwr_start has it, or inject it as submit_move.c says); BWR_CAP_SOUND gives the beep and BWR_CAP_COMPOSER
   the glass. Nothing is injected by this program itself.
   Build in a Visual Studio developer prompt, <zip> being the unpacked bwrapi-windows.zip:
     x64 prompt: cl /I<zip>\include unit_alerts.c <zip>\x64\bwrapi.lib
     x86 prompt: cl /I<zip>\include unit_alerts.c <zip>\x86\bwrapi.lib
   Run it with the bwrapi.dll of the same folder as the .lib beside unit_alerts.exe. */
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <windows.h>

#include "bwrapi.h"

#define RGBA(r, g, b, a) ((uint32_t)(r) | (uint32_t)(g) << 8 | (uint32_t)(b) << 16 | (uint32_t)(a) << 24)
#define FONT 1
#define BEEP 1
#define MAX_BARS 100
#define MAX_DOTS 400
#define MAX_ALERTS 3
#define ALERT_LIFE_MS 3000
#define ALERT_PAUSE_MS 3000 /* the game flags a unit as attacked again and again while the fight goes on */
#define ALERT_KEY_BASE (1u << 24)

typedef struct Alert {
    char text[32];
    uint32_t key;
    ULONGLONG until;
} Alert;

static Alert alerts[MAX_ALERTS]; /* newest first */
static int alert_count;
static uint32_t alert_serial;
static ULONGLONG last_attack_alert;

static BwrShape shapes[2 * MAX_BARS + MAX_DOTS + 2 * MAX_ALERTS];
static uint32_t shape_count;
static char text[MAX_ALERTS * 32];
static uint32_t text_bytes;

/* A 0.2 second beep as a WAV file: 16-bit mono PCM at 22050 Hz. */
static uint8_t beep[44 + 2 * 4410];

static void put32(uint8_t* at, uint32_t value) {
    at[0] = (uint8_t)value, at[1] = (uint8_t)(value >> 8), at[2] = (uint8_t)(value >> 16), at[3] = (uint8_t)(value >> 24);
}

static void make_beep(void) {
    uint32_t i;

    memcpy(beep, "RIFF", 4);
    put32(beep + 4, sizeof(beep) - 8);
    memcpy(beep + 8, "WAVEfmt ", 8);
    put32(beep + 16, 16);
    beep[20] = 1, beep[22] = 1; /* PCM, one channel */
    put32(beep + 24, 22050);
    put32(beep + 28, 22050 * 2);
    beep[32] = 2, beep[34] = 16; /* block bytes, bits */
    memcpy(beep + 36, "data", 4);
    put32(beep + 40, 2 * 4410);
    for (i = 0; i < 4410; i++) {
        double fade = 1.0 - (double)i / 4410.0;
        int16_t sample = (int16_t)(sin(6.2831853 * 880.0 * i / 22050.0) * 9000.0 * fade);
        beep[44 + 2 * i] = (uint8_t)sample, beep[45 + 2 * i] = (uint8_t)((uint16_t)sample >> 8);
    }
}

static uint32_t key_of(uint64_t unit) { return 1 + (uint32_t)(unit & 0x7FFFFF); }

/* A bar under a unit: the shape's first point is 3 pixels below the unit's rectangle, its second corner is `fraction` of
   the rectangle's width to the right of that point and 7 pixels below the rectangle. The fill carries the unit's key, so a change of
   hit points is a change of its width that the game eases over 250 milliseconds. */
static void bar(uint64_t unit, float fraction, uint32_t color, uint32_t key) {
    BwrShape shape = {0};

    shape.kind = BWR_SHAPE_BOX;
    shape.solid = 1;
    shape.color = color;
    shape.radius = 2;
    shape.target = BWR_TARGET_UNIT;
    shape.target_id = unit;
    shape.layer = BWR_LAYER_SPRITES;
    shape.target_y = 1.0f;
    shape.y1 = 3;
    shape.y2 = 7;
    shape.span_x = fraction;
    if (key) {
        shape.key = key;
        shape.duration = 250;
        shape.ease = BWR_EASE_OUT;
        shape.enter_alpha = 0; /* fades in and out */
    }
    shapes[shape_count++] = shape;
}

/* A dot on the minimap's map: the first point is the unit's map pixel, the corners 2 pixels around it. */
static void dot(int x, int y, uint32_t color) {
    BwrShape shape = {0};

    shape.kind = BWR_SHAPE_BOX;
    shape.solid = 1;
    shape.color = color;
    shape.target = BWR_TARGET_MINIMAP;
    shape.target_x = (float)x;
    shape.target_y = (float)y;
    shape.x1 = shape.y1 = -2;
    shape.x2 = shape.y2 = 2;
    shapes[shape_count++] = shape;
}

/* An alert: a glass panel and its text at the top middle of the screen, `slot` panels down. A key the last list had
   moves to its new slot; a new one slides down from above, and one that the list leaves out slides up and fades. */
static void alert_shapes(const Alert* alert, int slot) {
    BwrShape panel = {0};
    BwrShape label = {0};
    int top = 24 + slot * 48;

    panel.kind = BWR_SHAPE_BOX;
    panel.solid = 1;
    panel.color = RGBA(20, 30, 50, 110);
    panel.radius = 12;
    panel.backdrop_blur = 14; /* glass: the game's world under the panel, blurred */
    panel.backdrop_darken = 50;
    panel.target = BWR_TARGET_SCREEN;
    panel.target_x = 0.5f;
    panel.x1 = -170, panel.x2 = 170;
    panel.y1 = top, panel.y2 = top + 40;
    panel.key = alert->key;
    panel.duration = 300;
    panel.ease = BWR_EASE_SPRING;
    panel.enter_alpha = 0;
    panel.enter_y = -30;
    shapes[shape_count++] = panel;

    label = panel;
    label.kind = BWR_SHAPE_TEXT;
    label.solid = 0;
    label.color = RGBA(255, 255, 255, 255);
    label.radius = 0;
    label.backdrop_blur = 0;
    label.backdrop_darken = 0;
    label.x1 = label.x2 = 0;
    label.y1 = label.y2 = top + 20;
    label.font = FONT;
    label.align = BWR_ALIGN_CENTER;
    label.valign = BWR_VALIGN_MIDDLE;
    label.key = alert->key + 1;
    label.data_offset = text_bytes;
    label.data_len = (uint32_t)strlen(alert->text);
    memcpy(text + text_bytes, alert->text, label.data_len);
    text_bytes += label.data_len;
    shapes[shape_count++] = label;
}

static void add_alert(BwrSession* session, const char* message, int beeps) {
    ULONGLONG now = GetTickCount64();

    if (alert_count == MAX_ALERTS) {
        alert_count--;
    }
    memmove(alerts + 1, alerts, (size_t)alert_count * sizeof(alerts[0]));
    snprintf(alerts[0].text, sizeof(alerts[0].text), "%s", message);
    alerts[0].key = ALERT_KEY_BASE + 2 * alert_serial++;
    alerts[0].until = now + ALERT_LIFE_MS;
    alert_count++;
    if (beeps) {
        uint32_t voice;

        bwr_sound_play(session, BEEP, 0.6f, 0.0f, 0, &voice); /* silent when the game's sound is off */
    }
}

int main(int argc, char** argv) {
    BwrSession* session;
    BwrStatus status;
    uint64_t capabilities = 0, screen_updates = 0;
    int sound;
    const uint64_t wanted = BWR_CAP_SCREEN | BWR_CAP_SCREEN_PARTS | BWR_CAP_EVENTS;
    const BwrFont font = {sizeof(BwrFont), BWR_FONT_SOURCE_SYSTEM, 0, 20.0f, 600, 0, "Segoe UI"};
    ULONGLONG end;

    if (argc < 2) {
        fprintf(stderr, "usage: unit_alerts <pid> [seconds]\n");
        return 2;
    }
    end = GetTickCount64() + 1000ull * (argc > 2 ? atoi(argv[2]) : 60);
    if (bwr_open((uint32_t)strtoul(argv[1], NULL, 10), &session) != BWR_OK) {
        fprintf(stderr, "open: %s\n", bwr_last_error(NULL));
        return 1;
    }
    if (bwr_capabilities(session, &capabilities) != BWR_OK || (capabilities & wanted) != wanted) {
        fprintf(stderr, "the game lacks capabilities 0x%llx of 0x%llx: it needs the in-game DLL of this build\n",
                (unsigned long long)(wanted & ~capabilities), (unsigned long long)wanted);
        bwr_close(session);
        return 1;
    }
    make_beep();
    if (bwr_subscribe(session, BWR_SOURCE_UNITS | BWR_SOURCE_DAT_UNITS) != BWR_OK ||
        bwr_font_set(session, FONT, &font) != BWR_OK ||
        bwr_events_subscribe(session, 1ull << BWR_EVENT_UNIT_DESTROY | 1ull << BWR_EVENT_UNDER_ATTACK) != BWR_OK ||
        /* The game's own dots are one picture on the minimap: hide them all and draw the program's. */
        bwr_ui_hide(session, BWR_PART_MINIMAP_UNITS) != BWR_OK) {
        fprintf(stderr, "setup: %s\n", bwr_last_error(session));
        bwr_close(session);
        return 1;
    }
    sound = (capabilities & BWR_CAP_SOUND) != 0;
    if (sound && bwr_sound_set(session, BEEP, beep, sizeof(beep)) != BWR_OK) {
        fprintf(stderr, "sound: %s\n", bwr_last_error(session));
        sound = 0;
    }

    for (;;) {
        BwrEvent events[16];
        BwrDrawList list = {0};
        const BwrFrame* frame;
        ULONGLONG now;
        uint32_t count, i, bars = 0, dots = 0;
        uint64_t lost;
        int slot;

        status = bwr_render_wait(session, 200, &screen_updates); /* a screen update of the game */
        now = GetTickCount64();
        if (now >= end) {
            break;
        }
        if (status == BWR_TIMEOUT) {
            continue;
        }
        if (status != BWR_OK) {
            fprintf(stderr, "wait: %s\n", bwr_last_error(session)); /* BWR_GONE: the game ended */
            break;
        }

        status = bwr_acquire(session, &frame);
        if (status == BWR_NOT_IN_GAME || status == BWR_TIMEOUT) {
            continue;
        }
        if (status != BWR_OK) {
            fprintf(stderr, "acquire: %s\n", bwr_last_error(session));
            break;
        }

        do { /* the events since the last poll: of units of the local player only */
            count = 0;
            if (bwr_events_poll(session, events, sizeof(events[0]), 16, &count, &lost) != BWR_OK) {
                break;
            }
            for (i = 0; i < count; i++) {
                if (events[i].player != frame->local_player) {
                    continue;
                }
                if (events[i].kind == BWR_EVENT_UNIT_DESTROY) {
                    add_alert(session, "Unit lost", sound);
                } else if (events[i].kind == BWR_EVENT_UNDER_ATTACK && now >= last_attack_alert + ALERT_PAUSE_MS) {
                    last_attack_alert = now;
                    add_alert(session, "Under attack", sound);
                }
            }
        } while (count == 16);

        shape_count = 0;
        text_bytes = 0;
        if (frame->units != NULL && frame->dat_units != NULL) {
            size_t row;

            for (row = 0; row < frame->units->rows; row++) {
                uint8_t owner = frame->units->owner[row];
                uint16_t type = frame->units->unit_type[row];

                if (dots < MAX_DOTS && owner < 8) {
                    dot(frame->units->x[row], frame->units->y[row],
                        owner == frame->local_player ? RGBA(90, 230, 110, 255) : RGBA(240, 80, 70, 255));
                    dots++;
                }
                if (owner == frame->local_player && bars < MAX_BARS && type < frame->dat_units->rows) {
                    uint32_t full = frame->dat_units->hit_points[type];
                    float fraction = full ? (float)frame->units->hit_points[row] / (float)full : 1.0f;

                    if (fraction < 1.0f) { /* only damaged units have a bar */
                        uint64_t unit = frame->units->id[row];
                        float red = 1.0f - fraction;

                        fraction = fraction < 0.0f ? 0.0f : fraction;
                        bar(unit, 1.0f, RGBA(0, 0, 0, 170), 0);
                        bar(unit, fraction, RGBA((int)(80 + 175 * red), (int)(220 - 150 * red), 70, 255), key_of(unit));
                        bars++;
                    }
                }
            }
        }
        bwr_release(frame);

        while (alert_count > 0 && alerts[alert_count - 1].until <= now) {
            alert_count--; /* an expired alert's keys leave the list */
        }
        for (slot = 0; slot < alert_count; slot++) {
            alert_shapes(&alerts[slot], slot);
        }

        list.size = sizeof(list);
        list.shapes = shapes;
        list.count = shape_count;
        list.shape_size = sizeof(shapes[0]);
        list.text = text;
        list.text_bytes = text_bytes;
        list.colors = BWR_COLORS_RGBA;
        list.resolution = BWR_RESOLUTION_RENDER;
        if (bwr_draw(session, &list) != BWR_OK) {
            fprintf(stderr, "draw: %s\n", bwr_last_error(session));
            break;
        }
    }
    bwr_draw(session, NULL); /* the drawing, the hidden minimap dots, the sounds and the event queue also end with the session */
    bwr_ui_hide(session, 0);
    bwr_close(session);
    return 0;
}
