# D11-1: inline attribution on the reporting user's real builds

ADR: [ADR-0046](../../09_ADR/ADR-0046-dwarf-evidence-after-lto.md), "D11-1 clarifications". Decision record: `.ai/DECISIONS.md` G11. The spike that measured the same image first: [D11-SPIKE](../D11-SPIKE/README.md).

## Inputs

- **Three FalconFOC builds** (AT32F415, Arm GNU Toolchain 14.3.Rel1), copied into a scratch directory. The project's worktree was read, not written to. Only hashes are committed here.

  | Build | ELF SHA-256 | DWARF | LTO |
  |---|---|---|---|
  | `rom-default` | `389807eb2c660613546753c5cf9c18398a34a2dfca9fe8ad5c1aee0e90fabfb1` (commit `2a2f3b5`, as in [D10-LTO](../D10-LTO/README.md)) | no | no |
  | `res-g` | `d0cc060b26c1febcf22d800df21dc90da41ada959ce653f4832e5ce75836c687` (as in D11-SPIKE) | yes | partial |
  | `res-nog` | `aa07fa1da23629150a53ce72e255b3fc23b25a9c4521725be6528247ca3f1bf8` (as in D11-SPIKE) | no | partial |

- **What these builds are not.** `res-g` and `res-nog` come from source that was not committed (D10B, "Inputs"). They show what the reader finds in a real `-g` LTO image. Neither is a baseline. `res-g` and `res-nog` produce the same `.bin`.
- **No real non-LTO `-g` build exists yet.** So on real builds only the target side of a comparison is split. A two-sided split is shown on the fixtures below; on the project's builds it needs `rom-default` rebuilt with `-g`.
- **Build.** A release build of `feature/d11-1-inline-attribution`, Windows x64. No store was opened.

## Results

| Check | Command | Result |
|---|---|---|
| `analyze` splits the `-g` image | `analyze res-g.elf` | 51,180 of 108,912 function bytes (47.0 %) are inlined code, in 119 functions. That is the spike's 51,180 B; the spike divided by 102,104 B, the function bytes its own reader counted. 154 functions (14,632 B) have no DWARF and are not split. 22 inline records left no code, and none fails to name its function. **PASS** |
| The function from ADR-0043 row 3 | same | `foc_board_calibration_poll`: 11,652 of 12,772 B inlined: `cal_electrical` 6,460 B, `cal_inertia` 2,286 B, `cal_cogging` 1,286 B, 8 more. Equal to the spike. **PASS** |
| A base without DWARF is unknown, not 0 | `diff rom-default.elf res-g.elf --json` | `inlining.base` is `unavailable` with the no-`.debug_info` reason. 112 changed functions hold inlined code: 20 are listed and 92 counted. In every listed row, `base` and each origin's `base` are `null`. **PASS** |
| The size change stays known | same | `foc_board_calibration_poll` `sizeDelta` +5,416, equal to its symbol row (7,356 → 12,772 B). The text table shows `+5416 B` beside `unknown` own and inlined changes. **PASS** |
| `-g` changes no function | `diff res-nog.elf res-g.elf --json` | No changed function holds inlined code: `inlining.functions` is empty, base unavailable. **PASS** |
| Deterministic | each command twice | identical stdout. `analyze` text `0d9cb7957ae6a7e64327f478632d6de20268b124aa366b8fde19d7a8cce32d81`; `diff rom-default → res-g` JSON `f9d578bc27bdfe729b2b8a1a5005880df5693a51871fb057ae365202d7ca100e`; `diff res-nog → res-g` JSON `49b4a7f8ce4b033558f115291e662e65dd227ec5ad861574492093618dc5ba1f`. **PASS** |
| Cost | `analyze`, five warm runs each | `res-g` 28–37 ms, `res-nog` 10–11 ms: reading DWARF adds about 20–25 ms. **PASS** |
| No host path | every output above | No scratch, user or worktree path in any output. **PASS** |

### Fixtures (`fixtures/elf/dwarf`)

The same three-file program as `fixtures/elf/lto`, built with `-g`, without LTO (`nolto`) and with partial LTO (`partial`). `diff nolto partial`:

| Function | Size Δ | Own Δ | Inlined Δ | Inlined functions |
|---|---:|---:|---:|---|
| `telemetry_flush` | +12 B | −16 B | +28 B | `control_idle` 0 → 28 B |
| `control_step` | +2 B | +2 B | 0 B | `trip_resolve` 8 → 8 B |

Partial LTO inlined `control_idle`, from another file, into `telemetry_flush`. The function grew by 12 B while its own code shrank by 16 B.

## Found on the way (not in this slice)

A `-g` build carries symbols defined in the non-allocated debug sections: unnamed local labels and, with LTO, a weak `<file>.c.<hash>` anchor per unit. ADR-0043 does not exclude them, so they enter the symbol comparison as `Added` rows of kind `Unknown`, most of them ambiguous:

- `res-nog → res-g`: 1,597 added rows, all `Unknown`, 1,556 of them ambiguous, for two builds whose `.bin` is identical;
- `fixtures/elf/dwarf` `nolto → partial`: 48 ambiguous rows, against 2 between the same builds without `-g` (`fixtures/elf/lto`).

Users are now asked to build with `-g`, so this comes back as soon as they do. Excluding symbols that live in non-allocated sections would be an ADR-0043 amendment. It is left to its own decision.
