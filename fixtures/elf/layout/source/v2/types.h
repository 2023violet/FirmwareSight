/* D11-2 layout fixture, version 2: sensor_frame reordered, a bitfield added, calib grown, legacy replaced
 * by log_entry. word and shared_cfg are unchanged. */
#ifndef LAYOUT_TYPES_H
#define LAYOUT_TYPES_H

/* No system header: its path would end up in the DWARF. */
typedef signed char int8_t;
typedef unsigned char uint8_t;
typedef unsigned short uint16_t;
typedef int int32_t;
typedef unsigned int uint32_t;

/* Largest member first: 1 B of padding at the end. */
struct sensor_frame {
    uint32_t timestamp;
    uint16_t value;
    uint8_t id;
};

typedef struct {
    uint32_t enable : 1;
    uint32_t mode : 3;
    uint32_t fault : 1;
    uint32_t reserved : 20;
} ctrl_reg_t;

union word {
    uint8_t b[5];
    uint32_t u;
};

/* A peripheral's registers, named through a qualifier: typedef -> volatile -> anonymous struct. */
typedef volatile struct {
    uint32_t sr;
    uint32_t dr;
} uart_regs_t;

struct shared_cfg {
    uint16_t rate;
    uint8_t gain[3];
};

struct calib {
    float k[20];
    int8_t trim;
};

struct log_entry {
    uint32_t t;
    uint16_t code;
};

#endif
