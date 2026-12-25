/* As firmware.ld, for a part whose ROM starts at address 0, with a two-word vector table there. */
MEMORY {
  ROM (rx)  : ORIGIN = 0x00000000, LENGTH = 64K
  RAM (rwx) : ORIGIN = 0x20000000, LENGTH = 16K
}

SECTIONS {
  .text : { LONG(ORIGIN(RAM) + LENGTH(RAM)) LONG(main | 1) *(.text*) } > ROM
  .rodata : { *(.rodata*) } > ROM
  .data : { *(.data*) } > RAM AT> ROM
  .bss (NOLOAD) : { *(.bss*) *(COMMON) } > RAM
}
