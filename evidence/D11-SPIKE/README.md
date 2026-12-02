# D11 spike: what DWARF survives GCC's link-time optimization

Draft ADR: [ADR-0046](../../09_ADR/ADR-0046-dwarf-evidence-after-lto.md) (PROPOSED). Decision record: `.ai/DECISIONS.md` G6 step 4, G9.

This is a capability spike. It asks one question: does the DWARF in a real `-g` LTO image carry the three facts D11 would need? It is not a baseline, it changes nothing in the product, and the throwaway reader it used is not in the workspace.

## Inputs

- **Two builds of one configuration**, copied from the reporting project's worktree (FalconFOC, AT32F415, Arm GNU Toolchain 14.3.Rel1, GCC 14.3.1). The worktree was read, not written to.

  | Build | File | SHA-256 | Size |
  |---|---|---|---:|
  | `res-g` (with `-g`) | `falconfoc-v2-at32f415.elf` | `d0cc060b26c1febcf22d800df21dc90da41ada959ce653f4832e5ce75836c687` | 987,196 B |
  | `res-g` | `falconfoc-v2-at32f415.bin` | `86960e707c686e2ab40a3af8ae9a1e1580f2421a53612a25760023f3be84260c` | |
  | `res-nog` (without `-g`) | `falconfoc-v2-at32f415.elf` | `aa07fa1da23629150a53ce72e255b3fc23b25a9c4521725be6528247ca3f1bf8` | 147,824 B |
  | `res-nog` | `falconfoc-v2-at32f415.bin` | `86960e707c686e2ab40a3af8ae9a1e1580f2421a53612a25760023f3be84260c` | |

- **Both builds come from source that was not committed** (see [D10B](../D10B-FRESHNESS/README.md), "Inputs"). They are fit for this question, what the compiler emits, and for nothing else. Neither is a baseline for any comparison.
- **Stack usage files:** 48 rows from the 5 `.su` files the build produced, concatenated (SHA-256 `727bba78edf621a431c270f763a552eeb4b41aa811cdd22aedf25299d6365664`).
- **The reader:** a 439-line Rust binary in its own Cargo workspace in a scratch directory, outside this repository. `gimli` `=0.31.1` (`read`, `std`) and `object` `=0.40.0` (`read_core`, `elf`, `std`, the version the product already uses). Release build, Windows x64. Only hashes are kept here: `src/main.rs` `37d999cb54b5a1bf7866dc698df6d925914d93cd83f5ed3061867e812a6d8cc1`, `Cargo.toml` `0cc032826ab1e5c02a6c1473ed1fd32a834e53fcc0bd5537372b8a2d9f1967c6`, `Cargo.lock` `ff2986007ebfad72961f761500521d9fd337c03743dff0a28f05f0d7b9f3481e`.

## Results

### `-g` changes nothing that ships

The two `.bin` files are byte-identical (same SHA-256 above). `-g` adds 839,372 B to the ELF, all of it in non-allocated sections. Asking a user to build with `-g` costs them no Flash, no RAM and no change in behavior.

### What the DWARF holds

| Question | `res-g` | `res-nog` |
|---|---|---|
| DWARF version, units | 5, 49 units, 39,171 DIEs | none |
| Units by producer | 5 `GNU C11` with `-fno-lto`, 41 `GNU C11` LTO (early debug), 3 `GNU GIMPLE` (the LTO partitions, ltrans) | — |
| Concrete subprograms with code | 332; the start address of 328 of the 392 function symbols lies in one | 0 |
| `DW_TAG_inlined_subroutine` | 755. All 755 resolve their `DW_AT_abstract_origin` to a named function. 688 carry address ranges. Nesting reaches depth 5 | 0 |
| Bytes in outermost inline sites | 51,180 of 102,104 function bytes (**50.1 %**) | — |
| Struct / union types with a size | 1,292 / 245 | 0 / 0 |
| `struct foc_board_calibration` | 6,784 B, 108 members, every member sized, the last member ends at byte 6,784, 43 B of padding | not found |
| `.debug_frame` | 12,472 B, 394 FDEs; 376 of 392 function symbols have one | 2,040 B, 61 FDEs; 47 of 392 (library code only) |
| `.su` against the CFA | 44 of the 48 `.su` rows name a function in the image that has an FDE; all 44 equal its largest CFA offset | 0 matched |

**Inline attribution.** The largest outermost inline sites:

| Inlined function | Bytes | Sites |
|---|---:|---:|
| `cal_electrical` | 6,460 | 1 |
| `foc_runtime_prepare_outer` | 3,964 | 1 |
| `can_handle` | 2,396 | 1 |
| `cal_inertia` | 2,286 | 1 |
| `foc_pipeline_step_guarded` | 1,830 | 1 |

The functions holding the most inlined bytes: `foc_board_calibration_poll` 11,652 B, `foc_runtime_h1_step` 3,986 B, `foc_runtime_control` 3,982 B.

This is the case [ADR-0043](../../09_ADR/ADR-0043-lto-aware-symbol-and-object-comparison.md) row 3 could not explain: `foc_board_calibration_poll` grew by 5,416 B between the non-LTO and LTO builds because callees were inlined into it. With these records, the bytes of a function can be split into "its own" and "inlined from X, Y, Z", by address range.

**Struct layout.** Members carry `DW_AT_data_member_location` and a type whose size resolves, through typedefs and arrays. For the calibration record, the sum of the members and the padding equals `DW_AT_byte_size` exactly.

**Frame size.** For LTO code, `.debug_frame` is the only per-function source: GCC writes no `.su` for the LTO partitions, so the 5 `.su` files cover only the 5 units built with `-fno-lto`. Where both exist, they agree on all 44 functions. The largest frames: `foc_runtime_init` 1,216 B, `foc_board_init_with_calibration` 576 B, `foc_runtime_control` 576 B, `foc_board_calibration_poll` 520 B.

### Cost

| Measure | Result |
|---|---|
| Parse, in process: section load, two DIE passes, `.debug_frame` | 29.0 ms total (pass 1 9.8 ms, pass 2 3.4 ms, frames 0.17 ms) |
| Wall time, process start to exit, 15 runs | median 47.4 ms (min 43.3, max 116.4) |
| Peak working set, 15 runs | median 6.5 MiB, max 6.6 MiB, for an ELF of 964 KiB with 801,445 B of DWARF |
| Binary size of the reader | 390.5 KiB, against 158.5 KiB for the same crate built with `object` alone. The 232 KiB difference is an upper bound for `gimli`: it also holds the spike's own analysis code |
| `fwsight.exe` for scale | 9.54 MiB (a release build from the D10c-2 work) |

## Limits of this spike

- **One project, one toolchain.** GCC 14.3 with DWARF 5 and partial LTO. Clang, IAR and armcc emit DWARF differently. Nothing here says they carry the same facts.
- **The reader takes shortcuts the product must not.**
  - It does not read bitfields (`DW_AT_data_bit_offset`, `DW_AT_bit_size`). The calibration record has none; other structs might.
  - A member without a location is placed at offset 0, and a type reference that crosses units is not followed. The product must report such a member as unknown, never as 0.
  - Duplicate definitions of one struct across units were not compared. The first one found was printed.
- **Not measured:** how many `DW_AT_abstract_origin` references cross units. The reader resolves every reference by its global `.debug_info` offset, which is what made all 755 resolve; a per-unit index would not be enough.
- **67 inline records carry no ranges.** They describe inlined calls that left no code. Attribution has nothing to attribute for them, and they must not be counted as 0-byte sites.
- **64 function symbols lie in no subprogram range.** They were not listed one by one. The likely cause is library code linked without DWARF: the `-g`-less build's 61 FDEs come from exactly such functions (`__udivmoddi4`, `atanf`, `floorf` and the like). Their bytes stay unattributed.
- **The CFA offset is the static frame.** It includes the saved registers and excludes `alloca` and variable-length arrays. All 48 `.su` rows are `static`.
- **`gimli` 0.31.1 was used; 0.34.0 is the latest.** An implementation would take the current version, behind the review ADR-0046 asks for.

## Conclusion

On this image, all three facts are present and cheap to read:
- inline attribution, complete by origin, and ranged for 688 of the 755 records;
- struct and union layout, exact for the record checked;
- per-function frame size for 376 of 392 functions, equal to `.su` wherever both exist.

The proposed order and the dependency case are in ADR-0046. Implementation needs its own approval.
