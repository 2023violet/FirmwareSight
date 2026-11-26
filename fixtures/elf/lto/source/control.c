/*
 * FirmwareSight D10 LTO fixture: the control loop. Statics here are called from more than one function, so
 * with -flto-partition=max they are referenced across partitions and promoted as ``name.lto_priv.N``.
 */
#include "fixture.h"

/* A global table read only in this file: LTO sees every use and localizes it (R -> r). */
const int filter_table[16] = { 1, 3, 5, 7, 9, 11, 13, 15, 17, 19, 21, 23, 25, 27, 29, 31 };

/* Same name as the global ``scale`` in telemetry.c: a static and a global of one name. */
static int __attribute__((noinline)) scale(int v)
{
    return v * filter_table[v & 15];
}

/* Uses one field of a struct passed by pointer: a candidate for IPA-SRA (``.isra``). */
static int __attribute__((noinline)) gain_of(const struct sample *s)
{
    return s->gain * 7 + filter_table[s->gain & 15];
}

/* Always called with mode 2: a candidate for constant-propagation cloning (``.constprop``). */
static int __attribute__((noinline)) shaped(int v, int mode)
{
    if (mode == 1) {
        return v + filter_table[3];
    }
    if (mode == 2) {
        return v * 3 - filter_table[5];
    }
    return v ^ filter_table[7];
}

/* A cheap, likely test in front of a large cold body, and not marked noinline: partial inlining copies the
 * test into each caller and splits the body off as ``trip_resolve.part.0`` (a fragment). */
static int trip_resolve(int v)
{
    if (__builtin_expect(v < 100, 1)) {
        return v;
    }
    int acc = 0;
    for (int i = 0; i < 48; ++i) {
        acc += (v >> (i & 7)) * filter_table[i & 15];
        acc ^= acc << 3;
        acc += i * filter_table[(i * 5) & 15];
        acc -= (acc >> 5) * filter_table[(i * 3) & 15];
        if (acc & 0x100) {
            acc = acc * 7 + filter_table[(i + v) & 15];
        }
    }
    return acc;
}

int control_step(struct sample *s, int i)
{
    return scale(i) + gain_of(s) + shaped(i, 2) + trip_resolve(i * 13);
}

int control_idle(struct sample *s)
{
    return gain_of(s) + shaped(s->offset, 2) + trip_resolve(s->offset);
}
