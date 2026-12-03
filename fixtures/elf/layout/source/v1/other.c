/* D11-2 layout fixture: a second unit that repeats shared_cfg and defines its own struct state. */
#include "types.h"

struct state {
    char x;
    char y;
};

static volatile struct state other_state;
struct shared_cfg other_cfg;

int other(void)
{
    other_state.x = 2;
    return other_state.x + other_cfg.rate;
}
