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

## Found on the way, not changed

**History's Trends still list LTO partitions under their random names.** The store sums objects for a trend by their stored key and does not apply D4's folding. With three LTO builds in one store, every partition reads as an object that appears once and disappears. This happens without `-g` too, and is older than this change. The early-debug files are not among them, because an object that never moves is not listed. Correcting it changes History for every LTO project, which this task excludes.

## Gate

`scripts/check.py`, its four groups run separately on Windows: rust 3/3 (1,684 tests passed, 2 ignored), frontend 6/6, deny 1/1, drift 9/9. The first rust run failed the two checks that count the committed ELF fixtures; the counts now include the new pair. The desktop window was not opened, and CI has not run.
