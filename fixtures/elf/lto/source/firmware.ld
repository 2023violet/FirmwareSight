/*
 * Controlled ROM/RAM layout for the D10 LTO fixture set. RAM (rwx) is live storage, ROM (rx) the load image.
 * .bss is 8-byte aligned and follows a 4-byte .data, so the RAM region holds a 4-byte alignment gap.
 */
MEMORY {
  ROM (rx)  : ORIGIN = 0x08000000, LENGTH = 64K
  RAM (rwx) : ORIGIN = 0x20000000, LENGTH = 16K
}

SECTIONS {
  .text : { *(.text*) } > ROM
  .rodata : { *(.rodata*) } > ROM
  .data : { *(.data*) } > RAM AT> ROM
  .bss (NOLOAD) : ALIGN(8) { *(.bss*) *(COMMON) } > RAM
}
