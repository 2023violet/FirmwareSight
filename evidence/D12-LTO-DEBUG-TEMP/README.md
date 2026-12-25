# D12: early-debug objects of a `-g` LTO build

With `-flto` and `-g`, GCC gives the linker one early-debug object per LTO input. It is a temporary file with a random name (`cctZjkaR.debug.temp.o`) and holds only `.comment` and `.debug_*` content. FirmwareSight knew the names of LTO partitions but not these, so they were listed and compared as objects of the project. ADR-0043 D4 already says no such name may reach a key, a comparison or a chart, so this is a defect fix. The defect was found on 2026-12-24 while researching ADR-0049.

## Before and after

Three FalconFOC builds with `-g` LTO (Arm GNU Toolchain 14.3.Rel1, GCC 14.3.1), copied from the project's build folder, which was only read. `5915673` against this change:

| | Before | After |
|---|---:|---:|
| `diff` dry → locked, objects | 3 changed, 47 added, 47 removed | 3 changed, 0 added, 0 removed |
| `diff` locked → power, objects | 3 changed, 49 added, 47 removed | 3 changed, 0 added, 0 removed |
| Objects outside LTO, locked / power | 73 / 75 | 26 / 26 |
| `analyze --objects` on power, object rows | 76 | 27 |
| `LTO partitions` on power, Flash / RAM | 108,359 B / 1,432 B | the same |
| Not attributed on power, Flash / RAM | 105 B / 1,042 B | the same |

## The rule

- The name must be `cc`, six letters or digits, and `.debug.temp.o`. With `-save-temps` GCC uses the LTO input's name instead. Links made for this task gave `control.o.debug.temp.o` and `libt.a@0xa2.debug.temp.o`, and those are recognized too. `sensor.debug.temp.o` and any library member stay ordinary objects.
- A row that costs no Flash and no RAM is left out. A row with bytes, or with an unknown charge, is folded into `LTO partitions`, in the tables and in the composition tree. No real build here has such a row; unit tests cover it.
- It applies when rows are summed (`attribution::aggregate`, `grouping_key`), so builds already in a store follow it. The stored rows do not change.

## Checks

| Check | Result |
|---|---|
| Fixture pair `fixtures/elf/lto-debug/v1`, `v2` (generator `scripts/gen_lto_debug_fixtures.py`), two builds with different random names | 2 added, 2 removed before; 0 and 0 after, `anchor.o` unchanged |
| Text, `--json`, `--html`, `--markdown`, `--summary-md`, `--report-html`, `--svg` of that pair | no `debug.temp` in any; counts right (`lto_cli.rs`) |
| Desktop IPC from the store: Objects table, object changes, LTO evidence | right (`lto_compare_ipc.rs`) |
| Composition tree, a file with bytes | one `LTO partitions` node (Core unit test) |
| Growth waterfall | reads the compared rows and skips a change of 0, so it never showed these files |
| `locked` recorded into a scratch store by the old binary, compared with `power` by the new one (`diff --images --base-from-store`) | 0 added, 0 removed, 26 outside on both sides; the store still holds the 47 names |
| Old and new binaries on every fixture image without such files: 228 `analyze` and 200 `diff` runs, with stdout, stderr and every written report except PNG | 428 of 428 identical |
| The same on the new fixtures | 16 of 16 differ, as intended |

In that comparison only the operation id and the timing line were removed from stderr.

## History's Trends

Found on the way and corrected in a second commit. The trend summed objects by their stored key and did not fold LTO partitions, with or without `-g`. It is older than the change above. It now asks Core for the name of each object row, the rule the Objects table uses.

The five biggest Flash movers over the three FalconFOC builds (dry, locked, power, in that order):

| Before | After |
|---|---|
| `ccL9iARx.ltrans0.ltrans.o`: 0, 0, 108,359 B | `LTO partitions`: 107,655, 107,879, 108,359 B |
| `ccPCLhL5.ltrans0.ltrans.o`: 0, 107,879, 0 B | |
| `cczGMIdJ.ltrans0.ltrans.o`: 107,655, 0, 0 B | |
| `src/main.c.obj`: 5,507, 4,879, 5,199 B | the same |
| `libfalconfoc-board1.a(foc_board.c.obj)`: 4,757, 4,601, 4,621 B | the same |

| Check | Result |
|---|---|
| The trend's object rows against the Objects table of the same stored build, three LTO fixtures and one without | equal, also with an unknown charge added (`region_usage_trend.rs`) |
| Desktop IPC, Flash movers of the fixture pair | one line, `LTO partitions` +8 B (`lto_compare_ipc.rs`) |
| Old query against the new read on the 18 stored fixture builds without LTO | 18 of 18 equal |
| The 428 `analyze` and `diff` runs above, repeated with this code | 428 of 428 identical |

In a history that crosses the switch to LTO, the source objects drop to 0 and `LTO partitions` rises from 0. That is what the MAPs say; the trend does not group them.

## Merge with ADR-0049

Both commits were made from `5915673` and merged with `main` `7ed79a1`, which splits the LTO partitions by source file.

- **One correction.** An early-debug object goes under the folded `LTO partitions` key, and the split asked that key whether a build has partitions. A build with `-g` and `-flto-partition=none` has such objects and no partition, so the merged code would have shown it as split into no files. The split now asks for a partition by name, with a test.
- **`main`'s binary against the merged one,** 226 `analyze` and `diff` runs over the fixtures and ten builds outside the repository, comparing stdout, stderr, Markdown, HTML and the summary: the 162 without early-debug objects are identical. In the other 64, no `debug.temp` name is left and the source-file block is the same.

## Gate

After the merge, `scripts/check.py`, its four groups run separately on Windows: rust 3/3 (1,719 tests passed, 2 ignored), frontend 6/6, deny 1/1, drift 9/9. The desktop window was not opened, and CI has not run.
