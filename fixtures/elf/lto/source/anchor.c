/*
 * FirmwareSight D10 LTO fixture: the anchor. In the ``partial`` variant this file is built with -fno-lto,
 * like the startup and vector files of a real project, so it stays an ordinary object in the MAP.
 */
#include "fixture.h"

int scale(int v);                          /* the global one, in telemetry.c */

unsigned int boot_flags = 0x5aa5u;         /* .data: 4 bytes, so .bss below starts after a gap */

int main(void)
{
    struct sample s = { 3, 4, 5 };
    int acc = 0;
    for (int i = 0; i < 8; ++i) {
        acc += control_step(&s, i);
        acc += scale(i);
    }
    return acc + (int)boot_flags + telemetry_flush(acc);
}
