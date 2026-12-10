# PERF-01: two quadratic paths removed, with identical output

Authorized by the Owner in chat on 2026-12-10 ("开始修复"), after a performance and stability audit of `main` `cb44991`. No ADR: no output, schema or semantics change.

## What was slow

| Step | Cause | Before |
|---|---|---|
| `map::normalize_contributions` (GNU ld, armlink, IAR) | Each row naming an object by an absolute path scanned a list with one entry per such row; the owner check scanned a list per row | 2,000 functions 0.47 s, 4,000 1.9 s, 8,000 8.5 s (MAP parse alone); 50,000 an estimated 5 min |
| `domain::frames::compare` | The "aliases split" check counted over every pair, once per pair | 5.06 s of a 50,000-function `diff` |

The fix uses a set looked up by directory prefix, a set of seen (key, object) pairs, and counts taken once. Std collections only; no dependency.

## Proof that nothing changed

Release builds of `cb44991` (base) and of this branch's tip (fix, which also carries the `serde` 1.0.230 and `serde_json` 1.0.157 lock update), Windows x64. Stdout and exit code compared byte for byte. No store was opened.

| Group | Cases | Identical |
|---|---|---|
| Real FalconFOC builds (AT32F415, Arm GNU Toolchain 14.3), `analyze --map --json` | 16 | 16 |
| Real FalconFOC pairs, `diff` JSON and text, with MAPs | 8 | 8 |
| D11-3 real images: `rom`→`g` frames diff, and `analyze --su` in text (`--su` does not take `--json`; the first run used it and both binaries rejected it alike, exit 2) | 2 | 2 |
| Every fixture MAP with its ELF (GNU ld, armlink, LTO, compat) | 16 | 16 |
| Synthetic 8,000-function link with MAP, `analyze` and `diff` | 2 | 2 |
| Synthetic 50,000-function `diff` (79 MB JSON) | 1 | 1 |
| **All** | **45** | **45** |

The FalconFOC worktree was read, not written to. Only names and counts are recorded here.

## Timings (one run each in the A/B pass, three for the 50,000 `analyze`; wall time, process start included)

| Case | Base | Fix |
|---|---|---|
| Real FalconFOC `analyze --map` | 30–36 ms | 15–20 ms |
| Synthetic 8,000 functions, `analyze --map` | 8.1 s | 0.10 s |
| Synthetic 8,000 functions, `diff` with both MAPs | 17.2 s | 0.53 s |
| Synthetic 50,000 functions, `analyze --map` | not run (estimated 5 min from the 1k–8k curve) | 0.79 s |
| Synthetic 50,000 functions, `diff` | 9.2 s | 3.5 s |

The remaining 50,000-function `diff` time is the Core symbol comparison (about 1.9 s, close to linear) and writing 79 MB of JSON. Neither is quadratic and neither is in this branch.

## Regression tests

| Test | Old code (debug) | New code (debug) |
|---|---|---|
| `map::attribution_tests::a_large_link_keeps_its_keys_without_quadratic_work` (22,000 rows, 2,000 colliding names) | 80 s | 0.45 s |
| `frames::tests::a_large_comparison_counts_every_function_without_quadratic_work` (20,000 functions) | 14 s | 0.31 s |

Both assert the keys and counts as well as finishing. Neither asserts a time.

## Review

An independent review read the diff against `cb44991` and found nothing at confidence 80 or above. It confirmed three equivalences: the anchor prefix lookup against the old shortest-prefix scan, the owner order (which drives the `#2`, `#3` suffixes) against the old `Vec::contains`, and the split counts.
