# D11-2: struct and union layout on the reporting user's real build and on the fixtures

ADR: [ADR-0046](../../09_ADR/ADR-0046-dwarf-evidence-after-lto.md), "D11-2 clarifications". Decision record: `.ai/DECISIONS.md` G14. The spike that read the same image first: [D11-SPIKE](../D11-SPIKE/README.md). The inline split on the same image: [D11-1-INLINE](../D11-1-INLINE/README.md).

## Inputs

- **The same three FalconFOC builds as D11-1** (AT32F415, Arm GNU Toolchain 14.3.Rel1), copied into a scratch directory. The project's worktree was read, not written to. Only hashes are committed here.

  | Build | ELF SHA-256 | DWARF | LTO |
  |---|---|---|---|
  | `rom-default` | `389807eb2c660613546753c5cf9c18398a34a2dfca9fe8ad5c1aee0e90fabfb1` | no | no |
  | `res-g` | `d0cc060b26c1febcf22d800df21dc90da41ada959ce653f4832e5ce75836c687` | yes | partial |
  | `res-nog` | `aa07fa1da23629150a53ce72e255b3fc23b25a9c4521725be6528247ca3f1bf8` | no | partial |

- **What these builds are not.** `res-g` and `res-nog` come from source that was not committed (D10B, "Inputs"). They show what the reader finds in a real `-g` LTO image. Neither is a baseline.
- **Only one real `-g` build exists.** A layout comparison needs DWARF on both sides, so on real builds every comparison here has an unavailable base. The two-sided comparison is shown on the fixtures below; on the project's builds it needs a second `-g` build.
- **Build.** A release build of `feature/d11-2-layout`, Windows x64. No store was opened.

## Results

| Check | Command | Result |
|---|---|---|
| `analyze` reads the `-g` image's types | `analyze res-g.elf` | 207 struct and union types after merging the copies units repeat, none ambiguous. 484 B of padding in 106 types; no type's padding is unknown. **PASS** |
| The record the spike checked | `analyze res-g.elf --layout foc_board_calibration` | `struct foc_board_calibration`: 6,784 B, 108 members, 43 B of padding, described by 2 units. Equal to the spike. **PASS** |
| The vendor's register types | `analyze res-g.elf --layout gpio_type` | 28 B, 7 anonymous union members at 0, 4, … 24, no padding. The bitfield structs inside those unions are nested and anonymous: counted, not listed. **PASS** |
| Most padding | `analyze res-g.elf` | `struct foc_board_calibration` 43 B, `struct foc_runtime` 27 B, `struct foc_runtime_snapshot` 18 B, `struct foc_motor_id_result` 15 B, `struct foc_can` 13 B. **PASS** |
| A base without DWARF compares nothing | `diff rom-default.elf res-g.elf --json` | `layout.base` is `unavailable` with the no-`.debug_info` reason, `types` is empty and `unchangedTypes` is 0: no type is called "added". **PASS** |
| D11-1 is unchanged | same, and `diff res-nog.elf res-g.elf --json` | Each document's `inlining` object equals the one D11-1 recorded. **PASS** |
| Deterministic | each command twice | identical stdout. `analyze` text `2e310511fb1ccd24ffee2aab87f17dae36f7562251e62f0d8f2b775ce32443f0`; `--layout foc_board_calibration` text `4499f18ab53e001b69ee1d3ea79952359cab51265a3b7629c726400d11c23bd4`; `diff rom-default → res-g` JSON `0cb99b3fdd97bcb4e84aaeee846b4209751849faaae6cce935ff42fe36ffa8d1`; `diff res-nog → res-g` JSON `09f94078e626ac16133a01ea6a98927a95d2aab67722266babc8151c34a583b3`. **PASS** |
| Cost | `analyze`, parse stage, five warm runs each | `res-g` 18–21 ms with both DWARF passes, `res-nog` 0 ms. **PASS** |
| No host path | every output above | No scratch, user or worktree path in any output. **PASS** |

### Fixtures (`fixtures/elf/layout`)

One two-file program in two versions (`source/v1`, `source/v2`), built with `-g`. Both files define a `struct state` of their own, so the name is ambiguous in every build.

| Variant | ELF SHA-256 |
|---|---|
| `v1` (DWARF 5) | `ed25004c7ef2ae3eeac6cb8292565b5d65081c2773c4c7eef9389c566ae3537d` |
| `v2` (DWARF 5) | `4ead1135a41119833e0d5e884cc26876e2ece8109015ee10f8886cf4176d5e3d` |
| `v1-dwarf4` (DWARF 4) | `34a2026d52e3f284566410d443ed519fd8537c080f997e4f9eb4431e484d9eb8` |

`diff v1 v2` (JSON `72eca276be0bb31c47f53204b70ee1bda65e7ef351841421076cd5ea8947c4f5`, twice): 5 types differ, 3 unchanged (`union word`, `struct shared_cfg`, and `uart_regs_t`, an anonymous struct named through `typedef volatile struct`), `struct state` not compared.

| Type | Size Δ | Padding Δ | Members |
|---|---:|---:|---|
| `struct calib` | +16 B | 0 B | `k` resized 64 → 80 B; `trim` moved 64 → 80 |
| `struct log_entry` | added, 8 B | | |
| `struct sensor_frame` | −4 B | −4 B | `timestamp` moved 4 → 0, `value` 8 → 4, `id` 0 → 6 |
| `struct legacy` | removed, 4 B | | |
| `ctrl_reg_t` | 0 B | −1 bit | `fault` added at bit 4, 1 bit; `reserved` moved from bit 4 to bit 5 |

Reordering `sensor_frame` largest member first saved 4 B; the bitfield added to the register took one of its 8 spare bits. `v1-dwarf4` gives exactly the layout of `v1`: its bitfields carry `DW_AT_bit_offset` from the storage unit's most significant bit, `v1`'s carry `DW_AT_data_bit_offset`.
