/* ADR-0048 fixture: space an assembly file sets aside, with a label and no size. Not the script's. */
    .syntax unified
    .section asmstack, "aw", %nobits
    .space 256
    .globl irq_stack_top
irq_stack_top:
