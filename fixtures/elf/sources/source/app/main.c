/* FirmwareSight ADR-0049 fixture: the anchor, built with -fno-lto, so it stays an ordinary object in the MAP. */
#include "fixture.h"

int main(void)
{
    int acc = 0;
    for (int i = 0; i < 8; ++i) {
        acc += control_step(i);
        acc += telemetry_push(acc);
    }
    return acc + telemetry_name()[acc & 3];
}
