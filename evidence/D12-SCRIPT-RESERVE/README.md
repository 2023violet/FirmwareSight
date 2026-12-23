# D12 step 3: RAM the linker script reserves (ADR-0048)

Authorized by the Owner in chat on 2026-12-23 ("Implement as drafted"). `fwsight analyze` and `fwsight diff` now show how much of Runtime RAM is only a setting in the linker script. No total changes.

## Real builds

24 kept builds with a GNU ld MAP, from three projects. Each has one such section, `._user_heap_stack`.

| Build | Runtime RAM | Reserved |
|---|---:|---:|
| FalconFOC, `f084b1994542` | 21,116 B | 1,028 B |
| FalconFOC, older layout | 21,204 B | 1,024 B |
| Endo-Max handle, tiny, MinSizeRel | 5,444 B | 1,028 B |

The FalconFOC change that added 6,160 bytes of RAM (14,956 to 21,116) shows the reserve at 1,028 on both sides, change 0.

## The ADR's criteria

| Criterion | Result | Where |
|---|---|---|
| 1. The figures above, totals unchanged | PASS | the table; the comparison below |
| 2. The pair that grew shows an unchanged reserve | PASS | above |
| 3. The name does not decide | PASS | unit tests of `script_reserve.rs`; the `reserve` fixtures hold two sections that must not be reported |
| 4. Another linker's MAP or none: no line in `analyze`, `unknown` in a comparison | PASS | `reserve_cli.rs`; the comparison below |
| 5. Only the new line, row and key differ | PASS | the comparison below |
| 6. The same from files and from the store | PASS | `tests/script_reserve.rs` (storage); 23 real pairs, below |
| 7. `diff:2` contract with and without the key | PASS | `diff_schema_contract.rs` |
| 8. Documents | PASS | CLI spec, memory model, schema policy, changelog |

**Comparison of old and new.** 533 runs of the binaries before (`f897d5f`) and after, over the 34 fixture images and the 24 real builds: `analyze`, `diff` and `gate`, with and without MAPs, comparing exit code, stdout, stderr, Markdown, summary, HTML and SVG. 363 are identical, all 23 of `gate` among them. The other 170 are identical once the new line, table row and JSON key are taken out. Run again after the review's fixes, with the same counts.

**Files against the store.** The 24 real builds were recorded in a new store and compared with `--base-from-store`. In 23 pairs the memory part of the JSON equals the one from files. The 24th has no baseline in the store: its ELF has the same bytes as another image's of the same commit, and the old binary answers the same.

## Independent review

A reviewer who had not written the code linked about a dozen small images to make it claim something false. The first version did, twice.

| Finding | Result |
|---|---|
| Two sections at one address: a C array was reported, because the other section's fill rows cover it | Fixed: sections that share an address are not judged, with a test |
| A stored build linked with `-Wl,-x`: a `static` array was reported, because its symbol and `$d` are both gone | Fixed: without mapping symbols a stored side is `unknown`, with a test |
| RAM at address 0: a real reservation was missed, because rows of `.debug_*` sections are counted from 0 too | Fixed: only rows of allocated sections count, with a test |
| A MAP from another build: a section with a variable was reported | Fixed: the ELF's symbols must agree when files are read too, with a test |
| A stripped stored build is `unknown` while its files give a figure; `(COPY)` sections, `.tbss` and a redefined weak array | Documented in the ADR |
| A bundle's `diff.json` never has the key, so its absence there says nothing | Documented in the schema and the policy |

The reviewer's images were run again on the fixed build and give the results above. It found no change to anything the ADR keeps unchanged: totals, Gate, run id, `analyze --json`, summaries, exports and the whole release bundle.

**Not checked:** the desktop window (no desktop source changed), real images for processors other than Arm, 64-bit images.

## Found on the way

The GNU ld adapter does not read an input section whose name has no leading dot (`noinit`, `asmstack`), so object attribution misses those bytes. The totals are not affected. This task leaves attribution unchanged (D3), so it is not fixed here.

## Gate

`scripts/check.py`, its four groups run separately on Windows: rust 3/3 (1,664 tests passed, 2 ignored), drift 9/9, frontend 6/6, deny 1/1. Rust and drift ran on the final code; frontend and deny ran before the review's fixes, which touch neither frontend sources nor dependencies. After the drift group, only this section was written and the manifests regenerated. The first Rust run failed two fixture checks: the new fixtures dropped the compiler's name from the ELF, and the fixture count was not raised. Both are fixed. CI has not run.
