/* Controlled ROM/RAM layout for the ADR-0049 fixture set. */
MEMORY {
  ROM (rx)  : ORIGIN = 0x08000000, LENGTH = 64K
  RAM (rwx) : ORIGIN = 0x20000000, LENGTH = 16K
}

SECTIONS {
  .text : { *(.text*) } > ROM
  .rodata : { *(.rodata*) } > ROM
  .data : { *(.data*) } > RAM AT> ROM
  .bss (NOLOAD) : { *(.bss*) *(COMMON) } > RAM
}
