/* D11-2 layout fixture: globals of every type, so the compiler describes each one. */
#include "types.h"

/* A static type whose name other.c also uses, with another layout: ambiguous in a comparison. */
struct state {
    int32_t a;
    char b;
};

static volatile struct state main_state;
struct sensor_frame frame;
volatile ctrl_reg_t ctrl;
union word word;
uart_regs_t uart;
struct shared_cfg main_cfg;
struct calib calib;
struct log_entry log_entry;

int other(void);

int main(void)
{
    main_state.b = 1;
    ctrl.enable = 1;
    return main_state.b + frame.id + other();
}
