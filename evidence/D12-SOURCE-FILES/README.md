# D12 step 4: source files inside LTO partitions (ADR-0049)

Authorized by the Owner in chat on 2026-12-24 ("Implement as drafted"). `fwsight analyze` and `fwsight diff` split the `LTO partitions` row by source file, for an ELF built with `-g` and a GNU ld MAP. No total changes. The research behind the rule is in [D12-SOURCE-SPIKE](../D12-SOURCE-SPIKE/README.md).

## Real builds

Nine FalconFOC images (AT32F415, GCC 14.3, partial LTO, `-g`). In each, the files and the remainder equal the `LTO partitions` row of the object table to the byte, in Flash and in RAM.

| Build | Partition row, Flash / RAM | Files | Not attributed |
|---|---:|---:|---:|
| accept-power | 108,359 / 1,432 B | 49 | 179 B |
| accept-locked | 107,879 / 1,432 B | 47 | 179 B |
| accept-dry | 107,655 / 1,432 B | 47 | 179 B |
| flash | 106,560 / 1,368 B | 46 | 287 B |
| resonance | 87,555 / 1,368 B | 41 | 209 B |
| rebuilt, one partition | 102,159 / 1,432 B | 47 | 177 B |
| the same, `foc_flux_id.c` edited | 102,283 / 1,432 B | 47 | 177 B |
| rebuilt, balanced partitions | 102,289 / 1,432 B | 47 | 239 B |
| rebuilt, `1to1` partitions | 102,309 / 1,432 B | 47 | 237 B |

The 72 comparisons between them: in each, the listed changes and the change of the remainder add up to the change of the row.

**The edit.** `foc_flux_id.c` +120 B, `foc_board_calibrate.c` +6 B, `foc_motor_id.c` −2 B, row +124 B. By function, the edited file would have been credited with 0 B.

## The ADR's criteria

| Criterion | Result | Where |
|---|---|---|
| 1. Files and remainder add up to the row | PASS | the table; `sources_cli.rs` |
| 2. The edited pair credits `foc_flux_id.c` with 120 of 124 B | PASS | above |
| 3. The fixture and its cases | PASS | four builds in `fixtures/elf/sources`, `sources_cli.rs`, `dwarf_fixtures.rs` |
| 4. No `-g`, no MAP and a stored base say why | PASS | `sources_cli.rs` |
| 5. Outputs without partitions keep their bytes; time measured | PASS | below |
| 6. `check.py`, real-sample comparison, independent review | PASS | below |

**Comparison of old and new.** 757 runs of the binaries before (`5915673`) and after, over the 38 fixture images and 44 real builds: `analyze`, `diff` and `gate`, with and without MAPs, comparing exit code, stdout, stderr, Markdown, summary, HTML and SVG. 470 are identical, all 43 of `gate` among them. The other 287 are identical once the new block, section, JSON key and diagnostics line are taken out. None of those 287 is a build without LTO. This is the run after the review's fixes.

**Time.** `analyze`, median of 25 interleaved runs, before and after. The machine was busier the second time.

| Build | First run | After the review's fixes |
|---|---:|---:|
| accept-power | 57 → 63 ms | 107 → 118 ms |
| rebuilt, one partition | 80 → 92 ms | 92 → 105 ms |
| rebuilt without LTO, does not run the pass | 126 → 131 ms | 96 → 106 ms |

The pass costs roughly 5 to 13 ms on these images. The build that does not run it moved by 5 to 10 ms as well, so part of that is noise.

## Independent review

A reviewer who had not written the code linked about 40 small images to make it claim something false. The sums and the unchanged outputs held in all of them. The first version did state three false things; each was reproduced and is fixed, with a test.

| Finding | Result |
|---|---|
| Memory at address 0, an ordinary object with a discarded function: code inlined into that function claimed 48 B of live LTO code, because DWARF 5 states its addresses relative to 0 | Fixed: a function at 0 counts as discarded with everything inlined into it. New fixture `sources/zero`; without the fix it credits 18 B to `hal.c`, which has none |
| Files compiled without `-g` but linked with it: "available, 0 files", and `diff` called files "not present" that were there | Fixed: such a side is "not available" with the reason; a file on one side only is "not named" on the other |
| Files under two home directories mounted deeper (`/mnt/c/Users`, `/var/home`, a UNC share) kept the users' names | Fixed: a name that would show a user's directory is cut to its file name |
| Drive paths that differ in case shared no directory | Fixed: compared without case on a drive |
| `-flto-partition=none` prints nothing; C++ vtables are "not attributed" | Documented in the ADR and the CLI spec |
| Range ends are rounded to even addresses, which could move a border by one byte on a processor with odd instruction addresses (read, not run) | Open. The rounding is older than this change, and no such image is available |

The images behind these findings were run again on the fixed build and give the right results.

**Not checked:** a real overlay image (unit test only), Clang, processors other than Arm. The desktop window was not opened: no desktop source changed.

## Found on the way

- The "Inlining (DWARF)" figure of ADR-0046 has the same flaw with discarded functions where memory starts at 0. It printed "48 of 232 function bytes" for an image whose true figure is 0. It is older than this change and left as it is. *(Fixed afterwards: [D11-DISCARDED-AT-ZERO](../D11-DISCARDED-AT-ZERO/README.md).)*

## Gate

`scripts/check.py`, its four groups run separately on Windows: rust 3/3 (1,709 tests passed, 2 ignored), drift 9/9, frontend 6/6, deny 1/1. Rust and drift ran on the final code. Frontend and deny ran before the review's fixes, which touch neither frontend sources nor dependencies. CI has not run.
