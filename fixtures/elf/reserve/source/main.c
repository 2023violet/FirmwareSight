/* ADR-0048 fixture: ordinary variables next to a reservation made by the linker script. */
#ifndef HISTORY
#define HISTORY 32
#endif

int speed_limit = 1200;
int history[HISTORY];
char armed;

/* A C array under an input section name without a leading dot. An object's bytes, not a reservation. */
__attribute__((section("noinit"), used)) int crash_log[16];

int step(int index) { return history[index % HISTORY] + speed_limit + crash_log[index % 16] + armed; }

void Reset_Handler(void) {
    for (;;) {
        history[0] = step(history[0]);
    }
}
