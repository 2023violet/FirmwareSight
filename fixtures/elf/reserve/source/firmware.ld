/* ADR-0048 fixture. RESERVE comes from --defsym: 1 keeps the heap and stack check, 0 leaves it empty. */
ENTRY(Reset_Handler)

_Min_Heap_Size = 0x200;
_Min_Stack_Size = 0x400;

MEMORY
{
  RAM (xrw) : ORIGIN = 0x20000000, LENGTH = 32K
  ROM (rx)  : ORIGIN = 0x08000000, LENGTH = 64K
}

SECTIONS
{
  .text : { *(.text*) } >ROM
  .data : { *(.data*) } >RAM AT>ROM
  .noinit (NOLOAD) : { *(noinit) } >RAM
  .asmstack (NOLOAD) : { *(asmstack) } >RAM
  .bss : { *(.bss.history) *(.bss*) *(COMMON) } >RAM
  ._user_heap_stack :
  {
    PROVIDE(end = .);
    . = RESERVE ? ALIGN(8) : .;
    . = . + (RESERVE ? _Min_Heap_Size : 0);
    . = . + (RESERVE ? _Min_Stack_Size : 0);
  } >RAM
}
