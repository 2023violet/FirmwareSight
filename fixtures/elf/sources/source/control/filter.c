/* FirmwareSight ADR-0049 fixture: called from one place in another file, so LTO inlines it there. */
#include "fixture.h"

static const short filter_table[10] = { 3, 9, 27, 81, 243, 729, 2187, 6561, 19683, 59 };

int filter_apply(int value)
{
    int acc = 0;
    for (int i = 0; i < 10; ++i) {
        acc += (value >> i) * filter_table[i];
        acc ^= acc << 3;
#ifdef EDITED
        acc -= (acc >> 5) * filter_table[(i * 3) % 10];
#endif
    }
    return acc;
}
