/* FirmwareSight ADR-0049 fixture: a static buffer, a string literal, a header function, a merged function. */
#include "fixture.h"
#include "ring.h"

static int frames[RING_SLOTS];

/* The same body as control_limit in loop.c: LTO merges the two. */
static int __attribute__((noinline)) telemetry_limit(int value)
{
    if (value > 4000) {
        return 4000 + (value >> 4);
    }
    if (value < -4000) {
        return -4000 - (value >> 4);
    }
    return value * 3 + 1;
}

int __attribute__((noinline)) telemetry_push(int value)
{
    int slot = (value & 0x7fffffff) % RING_SLOTS;
    frames[slot] = ring_mix(slot, value);
    return telemetry_limit(frames[(slot + 1) % RING_SLOTS]) + telemetry_limit(value);
}

const char *telemetry_name(void)
{
    return "adr-0049";
}
