# PERF-02: links with many objects, and a Git reader on a busy machine

Authorized by the Owner in chat on 2026-12-10 ("开下一轮"), after PERF-01 reached `main` at `708a43a`. No ADR: no output, schema or semantics change. Two commits: the object-count paths, and a stability defect the gate run exposed.

## 1. What was slow

| Step | Cause | Before (release, 20,000 objects) | After |
|---|---|---|---|
| Core `attribution::aggregate` | Each MAP row found its object's and its library's total by scanning the totals so far | 1.53 s | 0.07 s |
| Core `composition::build` | Grouping rows by object scanned the keys so far; placing an object's symbols scanned the symbols already placed | 0.76 s | 0.19 s |
| Core object and library comparison (`diff`) | Each base object scanned the target list, and each target object the base list | 1.58 s for the whole Core `compare` | 0.80 s (the rest is symbol pairing, close to linear) |
| Desktop `sort_and_split` (every Compare and Objects table page) | The sort key, which can own a formatted string, was built twice per comparison | not timed | one key per row |

The fixes are a key index, a lookup per side, and a set. Std collections only; no dependency.

## 2. Proof that nothing changed

Old code is `main` `708a43a`; new code is this branch. Windows x64, release builds. No store was opened.

| Group | Cases | Identical |
|---|---|---|
| `fwsight analyze --map`, text and `--json`: every fixture MAP with its ELF (GNU ld, armlink, LTO, compat) | 34 | 34 |
| The same on four real FalconFOC builds (AT32F415, Arm GNU Toolchain 14.3) | 8 | 8 |
| `fwsight diff` with both MAPs, text plus `--markdown`, and `--json`: fixture pairs (armlink, M2 objects, P2, LTO in both directions) | 18 | 18 |
| The same on four real FalconFOC pairs | 8 | 8 |
| Synthetic 20,000-object link, `analyze --map` and `diff` | 2 | 2 |
| **CLI, all** | **70** | **70** |
| Core, through a throwaway tool outside the repository linked against each tree: the attribution summary and both composition trees of 21 builds (17 fixtures, 4 FalconFOC), the object attribution of 20 consecutive pairs, printed in full (2.5 MB) | 41 | 41 |
| The same for the synthetic 20,000-object pair (140 MB) | 3 | 3 |

Composition is not on the CLI path (the desktop and its Markdown export use it), which is why the Core tool prints it. The FalconFOC worktree was read, not written to. Only names and counts are recorded here.

The synthetic link: 19,500 one-function C files per build, compiled with `arm-none-eabi-gcc -Os`; odd-numbered objects go into 50 static libraries. The target build drops 500 objects, adds 500 and grows every third function.

| CLI case, wall time, process start included | Old | New |
|---|---|---|
| `analyze --map`, 20,000 objects (warm, three runs) | 2.0 s | 0.53 s |
| `diff` with both MAPs (two runs) | 5.7 s | 1.97 s |

## 3. Regression tests

| Test | Old code (debug) | New code (debug) |
|---|---|---|
| `attribution::tests::a_large_link_aggregates_every_object_without_quadratic_work` (40,000 rows, 20,000 objects, 100 libraries) | 3.1 s | 0.13 s |
| `diff::tests::a_large_object_comparison_pairs_every_key_without_quadratic_work` (20,000 a side) | 3.7 s | 0.11 s |
| `composition::tests::a_large_section_groups_every_object_and_symbol_without_quadratic_work` (20,001 objects, one with 20,000 symbols) | 2.8 s | 0.23 s |
| `compare::sort_tests::each_row_key_is_built_once_and_unmeasured_rows_stay_last` | fails: 14 key builds for 5 rows | 5 |

Each asserts the counts, sums and order, not a time. All three Core tests pass on the old code too, so they pin the output as well as the shape.

## 4. The Git reader on a busy machine (commit 2)

`check.py` failed two `bundle_ipc` tests while release builds ran beside it: a Gate run's id no longer matched its recomputation (`ERR-BUNDLE-6102`). Printing the canonical Gate input showed why. Under load, `git.available=false` with the reason "`git rev-parse HEAD` produced more output than the Gate reads", for a 41-byte answer.

`git::run_bounded` gave the output reader a fixed 250 ms after the child exited, and reported a reader that missed it as overlong. Under load the reader thread is scheduled later than that. The rule dates from `f1516b8` (2026-09-29), and the file was last changed in `2f787d4` (D10b), so this is not a regression of this branch.

| `bundle_ipc` (28 tests) under a 16-process CPU busy loop | Runs | Passing per run |
|---|---|---|
| `main` `708a43a` | 3 | 13, 13, 13 |
| This branch | 3 | 28, 28, 28 |

The reader now gets what is left of the command's 5 s budget, and never less than 250 ms. A reader that never answers is `TimedOut`, which says what was observed. The worst-case wall time of one command stays bounded, at about 5.5 s as before. One case now waits longer: if a process Git started keeps the output pipe open after Git exits, the wait runs to the 5 s deadline instead of 250 ms, with the same Unknown result. Two unit tests pin the rule:

- `a_reader_late_on_a_busy_machine_still_delivers_the_output`: a reader 400 ms late still delivers;
- `a_reader_that_never_answers_is_a_timeout_not_overlong_output`.

Both failed on the old rule, extracted as the same function, with `Err(Overlong)`.

## 5. Review

An independent review read commit 1 against `708a43a` and found nothing at confidence 80 or above. It checked five points:

- the attribution index;
- the object comparison, with duplicate keys in either input;
- the composition index and the short-circuit of the symbol set;
- the sort comparator, its stability and the window arithmetic;
- the tests' expected values.

A second review read commit 2 and found nothing at confidence 80 or above. It confirmed four things: the bound, every caller's handling of `TimedOut`, that large output is still `Overlong`, and that the tests are deterministic. Its one documentation note, that `TimedOut` now also covers output not handed back in time, is applied.
