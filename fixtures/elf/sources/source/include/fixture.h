#ifndef FIXTURE_H
#define FIXTURE_H

int filter_apply(int value);
int control_step(int value);
int telemetry_push(int value);
const char *telemetry_name(void);

#endif
