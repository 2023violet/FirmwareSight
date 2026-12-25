/* FirmwareSight ADR-0049 fixture: an ordinary object (-fno-lto) with one function in use and one the linker
 * discards. The discarded one holds inlined code, whose DWARF stays in the image, moved to address 0. */
extern volatile unsigned hal_port;
volatile unsigned hal_port;

static inline __attribute__((always_inline)) unsigned hal_mask(unsigned value, unsigned bit)
{
    hal_port = value;
    value = (value << 3) ^ (hal_port + bit);
    hal_port = value | bit;
    return value * 7u;
}

unsigned hal_ready(void)
{
    return hal_port;
}

unsigned hal_unused(unsigned a, unsigned b, unsigned c)
{
    unsigned sum = hal_mask(a, 1u) + b;
    sum ^= hal_mask(sum + c, 2u);
    sum += hal_mask(b ^ sum, 4u);
    sum -= hal_mask(c + sum, 8u);
    sum ^= hal_mask(a - sum, 16u);
    return sum + hal_mask(sum, 32u);
}
