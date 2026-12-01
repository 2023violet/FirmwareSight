# D10a-1: LTO-aware comparison on the reporting user's real builds

ADR: [ADR-0043](../../09_ADR/ADR-0043-lto-aware-symbol-and-object-comparison.md). Decision record: `.ai/DECISIONS.md` G1–G5.

- **Inputs.** Two builds of the FalconFOC firmware (AT32F415, Arm GNU Toolchain 14.3.Rel1, `-Os`, nano.specs). They are the open-source project's own builds, reproducible from its public commits (G5); only hashes are committed here.
  - Base: before LTO, at commit `2a2f3b5`, build `rom-default`.
    - ELF `389807eb2c660613546753c5cf9c18398a34a2dfca9fe8ad5c1aee0e90fabfb1`
    - MAP `da49a07a29eb51989fafaecc8cfc2a90a2260f96196980e80533395f94edd6b1`
  - Target: partial LTO, at commit `10858bc` (RES-01), build `res-default`.
    - ELF `0c519fc244f82bd87b3de33a37fc1ad052fce5f14dc14af372e05555fe0db10c`
    - MAP `b5229aa9ac3509d0a3234979991e7101347ffa9aafaa25e87983f8639d881d5e`
- **Command, both binaries:**

  ```bash
  fwsight diff base.elf target.elf --old-map base.map --new-map target.map [--json]
  ```

  The "before" column is the published v0.9.0 Windows CLI; the "after" column is a debug build of `feature/d10a1-lto`.
- **Outputs.** [D10-LTO-outputs.zip](D10-LTO-outputs.zip), SHA-256 `c5275496fa972e3107eaa2a65cf09d7052453982c71fbc7775dfb03a1c19bae9`. It holds:
  - `fwsight-0.9.0-diff.txt` (`aab29c92…`);
  - `fwsight-d10a1-diff.txt` (`afcff5ac…`);
  - `fwsight-d10a1-diff.json` (`4c64dc5a…`).
  None contains a host path.

## What changed

| Check (plan r3, "真实样本") | v0.9.0 | D10a-1 | Result |
|---|---|---|---|
| Ambiguous symbol rows | 1,616 | 4 | PASS. All four are `foc_inverse_park_cached`: the base holds two file-local statics of that name, and the target one static plus `foc_inverse_park_cached.lto_priv.0`, so no pairing is provable. The renamed copy counts as ambiguous, not added, because its counterpart is (review fix) |
| Bookkeeping symbols compared | all | none; counted instead: 855 + 721 mapping, 83 + 45 FILE, 16 + 16 SECTION | PASS |
| `foc_parameter_table` (`R` → `r`) | Added | one Changed row, `bindingChange: localized` | PASS |
| `foc_current_step_internal` (`t` → `T ….lto_priv.0`) | Added (as `.lto_priv.0`) | `pairing: renamed`, `bindingChange: globalized`, +168 B | PASS |
| `foc_runtime_trip_resolve.part.0` (→ `….part.0.lto_priv.0`) | Removed + Added | `pairing: renamed`, `globalized`, +100 B. Its parent was inlined away on both sides, so per ADR-0043 D2 the fragment stays a row of its own | PASS |
| Objects | 41 removed, 3 `cccIVI6e.ltransN.ltrans.o` added | 0 removed, 0 added; one `LTO partitions` group, 93,259 → 87,289 B (−5,970), 41 objects folded; library `libfalconfoc-wire.a` named as having gone into the partitions | PASS |
| LTO evidence | none | target: 3 partitions, 42 objects outside LTO, 41 `.lto_priv` symbols; warning `LTO` | PASS |
| RAM 14,036 B against the linker's 14,040 B | unexplained | "sections 14036 bytes; span 14040 bytes … gaps 4 bytes at 0x20000054" (base: 22,132 / 22,136, same gap) | PASS |
| `foc_board_calibration_poll` +5,416 B | ranked first, no context | still ranked first (a per-function fact), now under the LTO note: 30,892 B of functions disappeared and 18,998 B grew (3 more changed functions have an unknown size change) | PASS (no inlining claim; needs DWARF, D11) |
| Pairs by round | — | 525 exact, 38 renamed; 18 localized, 44 globalized; 6 unpaired clones | recorded |

Budgets are unchanged: Flash 109,916 → 103,920 B (−5,996), RAM 22,132 → 14,036 B (−8,096), both `[exact]`.

## Committed fixtures

`fixtures/elf/lto/` (generator `scripts/gen_lto_fixtures.py`) reproduces every shape above on a three-file program:
- **variants:** no LTO, full LTO with eight partitions, partial LTO with one `-fno-lto` anchor, and a single partition;
- **symbol cases:** `t f.part.0` → `T f.part.0.lto_priv.0`, `R table` → `r table`, a global and a static of one name, and `.isra` / `.constprop` clones;
- **RAM:** the 4-byte alignment gap.

`apps/cli/tests/lto_cli.rs` asserts these shapes through the shipped CLI.

## D10a-3 (ADR-0043 A1): fragments pair across sides

The project re-ran D10a on the pair above and found one open case:
- the base holds `foc_board_encoder_lut_fit` (1,068 B);
- the target holds only `foc_board_encoder_lut_fit.part.0` (932 B);
- they were reported as one removed and one added function.

Same inputs, same command, debug build of `feature/d10a3-fragments`. The outputs are not committed, only their hashes:
- JSON `71cf9132de220ea6f335c00baf7515a2093e13eac07df3d6539b37735d01bb64`;
- text `a6108afe149587315a777fd2ed7d4ecd0fd1c88fec582a952252fe012ed19bb3`.

Neither contains a host path.

| Check | D10a-2 | D10a-3 | Result |
|---|---|---|---|
| `foc_board_encoder_lut_fit` | Removed (1,068 B) + `….part.0` Added (932 B) | one Changed row, `pairing: withFragments`, `parentAbsent: target`, 1,068 → 932 B (−136); `baseName` is the parent, `targetName` is empty, and no binding change is claimed | PASS |
| Symbol counts | +18 −116 ~451 | +17 −115 ~452 | PASS (the one pair moved) |
| Ambiguous rows | 4 | 4 | PASS (unchanged) |
| `foc_runtime_trip_resolve.part.0` (no parent on either side) | `renamed` | `renamed` | PASS (round 3 still decides it) |
| Pairing tally | exact 525, renamed 38, with fragments 0; 18 localized, 44 globalized | exact 525, renamed 38, with fragments 1; 18 localized, 44 globalized | PASS (a round-4 pair counts neither as paired by name nor as a binding change) |
