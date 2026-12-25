/* FirmwareSight ADR-0049 fixture: holds the inlined filter, and one of two identical functions. */
#include "fixture.h"

int control_gain = 7;

/* The same body as telemetry_limit in frames.c: LTO merges the two. */
static int __attribute__((noinline)) control_limit(int value)
{
    if (value > 4000) {
        return 4000 + (value >> 4);
    }
    if (value < -4000) {
        return -4000 - (value >> 4);
    }
    return value * 3 + 1;
}

int control_step(int value)
{
    static int last;
    last = filter_apply(value + last) * control_gain;
    return control_limit(last) + control_limit(value);
}
