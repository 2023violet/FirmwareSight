/*
 * FirmwareSight D10 LTO fixture: telemetry. Holds the global ``scale`` and the 8-byte aligned RAM buffer.
 */
#include "fixture.h"

/* .bss, 8-byte aligned: with boot_flags (4 bytes of .data) in front, RAM has a 4-byte alignment gap. */
static unsigned long long frames[24] __attribute__((aligned(8)));

int scale(int v)
{
    return v * 5 + 1;
}

int telemetry_flush(int value)
{
    struct sample s = { value, value >> 1, value >> 2 };
    frames[value & 15] += (unsigned long long)value;
    return (int)frames[3] + control_idle(&s);
}
