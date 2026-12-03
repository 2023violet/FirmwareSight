/* D11-3 frame size fixture: an assembly function with no CFI directives, so no FDE describes it. */
    .syntax unified
    .thumb
    .text
    .global asm_step
    .type asm_step, %function
asm_step:
    adds r0, r0, #1
    bx lr
    .size asm_step, .-asm_step
