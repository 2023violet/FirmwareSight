/* D11-3 frame size fixture, version 1 (ADR-0046). Each function is kept out of line so its frame is its
 * own: a leaf that reserves nothing, a large local buffer, a function that grows its frame with alloca,
 * a static helper whose name other.c uses too, an assembly function without call frame information, and
 * a default handler with weak aliases. */

int other(int x);
int retired(int x);
int asm_step(int x);

volatile int sink;

static __attribute__((noinline)) int helper(int x)
{
    return x * 3 + sink;
}

__attribute__((noinline)) int leaf(int x)
{
    return x + 1;
}

__attribute__((noinline)) int big_local(int n)
{
    volatile char buf[256];
    for (int i = 0; i < n && i < 256; i++) {
        buf[i] = (char)i;
    }
    return buf[n & 255] + helper(n);
}

__attribute__((noinline)) int scratch(int n)
{
    volatile char *p = __builtin_alloca(n);
    p[0] = 1;
    return p[0] + leaf(n);
}

void Default_Handler(void)
{
    for (;;) {
    }
}

void IRQ_Timer(void) __attribute__((weak, alias("Default_Handler")));
void IRQ_Uart(void) __attribute__((weak, alias("Default_Handler")));

int main(void)
{
    sink = leaf(1) + big_local(10) + scratch(8) + other(4) + retired(5) + asm_step(2);
    for (;;) {
    }
}
