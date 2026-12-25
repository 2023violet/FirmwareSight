/* FirmwareSight ADR-0049 fixture: a function that lives in a header. Its code counts for the file that includes it. */
#ifndef RING_H
#define RING_H

#define RING_SLOTS 12

static inline int ring_mix(int slot, int value)
{
    int acc = value;
    for (int i = 0; i < 5; ++i) {
        acc = acc * 31 + (slot ^ i);
        acc ^= acc >> 7;
    }
    return acc;
}

#endif
