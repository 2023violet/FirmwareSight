/* D11-3 frame size fixture, version 2: `retired` is gone, `log_event` is new. */

extern volatile int sink;

static __attribute__((noinline)) int helper(int x)
{
    return x - sink;
}

__attribute__((noinline)) int other(int x)
{
    volatile int pad[6];
    pad[0] = x;
    return pad[0] + helper(x);
}

__attribute__((noinline)) int log_event(int x)
{
    volatile int ring[8];
    ring[x & 7] = x;
    return ring[0];
}
