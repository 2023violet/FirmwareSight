/* D11-2 layout fixture, version 1: the types a layout comparison looks at. */
#ifndef LAYOUT_TYPES_H
#define LAYOUT_TYPES_H

/* No system header: its path would end up in the DWARF. */
typedef signed char int8_t;
typedef unsigned char uint8_t;
typedef unsigned short uint16_t;
typedef int int32_t;
typedef unsigned int uint32_t;

/* 3 B of padding after id, 2 B after value. */
struct sensor_frame {
    uint8_t id;
    uint32_t timestamp;
    uint16_t value;
};

/* A register: bitfields in one 32-bit word, 8 bits unused. Anonymous, named by its typedef. */
typedef struct {
    uint32_t enable : 1;
    uint32_t mode : 3;
    uint32_t reserved : 20;
} ctrl_reg_t;

/* 3 B of padding after the 5-byte array. */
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
    float k[16];
    int8_t trim;
};

struct legacy {
    uint32_t x;
};

#endif
