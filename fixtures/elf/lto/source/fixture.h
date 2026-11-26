#ifndef FIXTURE_H
#define FIXTURE_H

struct sample {
    int gain;
    int offset;
    int bias;
};

int control_step(struct sample *s, int i);
int control_idle(struct sample *s);
int telemetry_flush(int value);

#endif
