/* D11-3 frame size fixture, version 1: a second file with its own static helper. */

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

__attribute__((noinline)) int retired(int x)
{
    volatile int window[4];
    window[x & 3] = x;
    return window[0];
}
