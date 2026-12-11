# PERF-04: `fwsight diff` of large images, less memory and less time

Authorized by the Owner in chat on 2026-12-11 ("开下一轮"), after PERF-03 reached `main` at `710cda7`. PERF-03 had measured `diff --json` of two 48 MB images, each holding 164,024 symbols. It used 472 MiB, or 571 MiB with both MAPs, and took 3.1 s. `04_TECH/06_PERFORMANCE_BUDGETS.md` asks for a core diff of 100k-symbol snapshots in about 1 s.

No ADR: no output changes. The old and new binaries print identical bytes on every case tried (section 3). One commit.

## 1. Where the time and memory went

`diff` prints no stage timings. A throwaway build of the CLI had two additions:

- a counting global allocator, giving live heap and the peak of each stage;
- a mark after each stage of `run_diff`.

It ran on the synthetic ELF pair below. The build was never committed. The table shows its marks before this change, cumulative from the start of `run_diff`:

| Stage | Done at | Live heap after | Note |
|---|---|---|---|
| analyze old | 700 ms | 76 MiB | 46 MiB of it is the ELF's own bytes, kept in `Analysis.input` |
| analyze new | 1,307 ms | 153 MiB | the same for the second image |
| diff inputs | 1,473 ms | 216 MiB | |
| core compare | 2,677 ms | 266 MiB | 1.2 s, nearly all symbol pairing |
| inline, layout, frames | 3,586 ms | 312 MiB | |
| DTO | 3,719 ms | 359 MiB | |
| JSON rendered | 3,809 ms | 423 MiB | the 41 MB document, built as one `String` before printing |

Symbol pairing (ADR-0043) compares about 56,000 symbols a side, after leaving out 108,000 ARM mapping and FILE symbols each. Split by timers in the same throwaway build:

- removing bookkeeping and folding fragments took 280 ms for both sides;
- round 1 took 335 ms;
- rounds 2, 3 and 4 took about 90 ms each;
- building the rows took 133 ms, and sorting them 88 ms.

Every round built its keys as owned `String` tuples, three allocations per row per round. Each round also looked a key up in three separate maps: the base count, the target count and the target row.

## 2. What changed

1. **Symbol pairing borrows its keys** (`crates/firmwaresight-core/src/domain/diff/symbol_match.rs`).
   - Every map key is a tuple of `&str` that borrows from the row, instead of a tuple of `String` copies.
     - A tuple of `&str` orders exactly as the same tuple of `String`, so every `BTreeMap` iterates in the order it did before.
     - That keeps round 4's group order, and with it the order of the output.
   - One `Tally` per round holds the base count, the target count and the target row, so each row costs one lookup instead of three.
     - The row is only read when the target count is 1, where it is the only row.
   - Folding fragments consumes its input instead of cloning every symbol and name.
   - Building the rows reads the paired entries in place instead of cloning both.
   - Core compare went from about 1.2 s to between 0.66 and 0.77 s, across runs of the throwaway build.
2. **An analysis no longer keeps the file's bytes** (`crates/firmwaresight-artifact/src/intake.rs`, `pipeline.rs`).
   - `Analysis.input` and `Analysis.map_input` are now an `InputRecord`: every fact of `GuardedInput` except `bytes`.
   - Nothing read the bytes after `pipeline::analyze` returned. The CLI reads the timings and whether a MAP was given; the desktop reads none of these fields; tests read the hash, format and size.
   - A type without the field, rather than an emptied buffer, means code that wants the bytes later fails to compile instead of reading nothing.
   - The parsed section and symbol tables move into the snapshot instead of being copied.
   - A `diff` frees 92 MiB of ELF bytes, and 108 MiB with both MAPs.
3. **`diff --json` streams its document** (`crates/firmwaresight-report/src/render.rs`, `diff_render.rs`, `apps/cli/src/main.rs`).
   - `write_json` serializes through `serde_json::to_writer`, the same serializer `to_json` uses, into a buffered, locked stdout.
   - The 41 MB string that `render_json` built beside the DTO is gone.
   - A failed write still ends the process, as `print!` did.
   - Every other caller (desktop export, goldens, tests) still uses `render_json`.

## 3. The output did not change

The release binary of `710cda7` and of this branch ran the same 251 command lines. For each case, stdout, the exit code and any `--markdown` export file were compared byte for byte. **All 251 are identical**; all exit 0. 77 of them wrote a Markdown export.

- **182 on committed fixtures.**
  - `analyze` of every ELF and AXF under `fixtures/elf`: text, `--json`, and with its MAP `--objects --frames --markdown`, and `--json`.
  - `diff` of 13 fixture pairs in both directions, with and without MAPs, `--json` and `--markdown`. The pairs cover P2, objects, armlink, LTO (four variants), DWARF, layout, frames (with an `-O0` pair), provenance and P5 compatibility.
- **64 on the 16 real FalconFOC builds** (AT32F415, GCC 14.3).
  - `analyze` with its MAP, text and `--json`, for every build.
  - `diff` of each build against the next, both MAPs, `--markdown` and `--json`.
  - The LTO pair `rom-default` → `res-default`, and `res-nog` → `res-g`.
- **5 on the synthetic pair**: ELF only (`--markdown`, `--json`), both MAPs (`--json`, text with `--markdown`), and `analyze --map --json`. The largest outputs are 41.3 MB each.

Three tests pin the same facts in the repository:

- `each_round_finds_its_target_row_among_many` (`symbol_match/tests.rs`).
  - A unique key reaches its own target row wherever it sits.
  - A binding change pairs in round 2.
  - A key repeated only in the target leaves every row of it ambiguous.
  - It was also run against the old code, and passes there too.
- `the_record_keeps_every_fact_but_the_bytes` (`intake.rs`).
- `the_streamed_json_is_the_rendered_json_byte_for_byte` (`diff_schema_contract.rs`).

## 4. Measured

Windows 10 x64, 8 logical CPUs. Both binaries are release builds. `scripts/measure_workloads.py`'s `run_measured` reads each child's peak from the operating system after it exits. Five runs per row; the table shows the median time and the largest peak.

| Workload | Total, old | Total, new | Peak working set, old | Peak working set, new | Peak commit, old | Peak commit, new |
|---|---|---|---|---|---|---|
| Synthetic `diff --json`, ELF only | 3,393 ms | 2,992 ms | 472.5 MiB | 313.8 MiB | 525.7 MiB | 353.4 MiB |
| Synthetic `diff --json`, both MAPs | 4,045 ms | 3,358 ms | 571.2 MiB | 396.8 MiB | 628.3 MiB | 440.0 MiB |
| Synthetic `diff`, both MAPs, text | 3,805 ms | 3,235 ms | 507.8 MiB | 397.8 MiB | 532.5 MiB | 441.0 MiB |
| Synthetic `analyze --map --json` | 858 ms | 844 ms | 158.6 MiB | 145.0 MiB | 169.6 MiB | 161.2 MiB |
| FalconFOC `diff --json` `rom-default` → `res-default`, both MAPs | 38 ms | 34 ms | 10.8 MiB | 9.1 MiB | 7.3 MiB | 6.2 MiB |

What the numbers say:

- **Memory fell by a third.**
  - ELF only: 472 → 314 MiB. The held ELF bytes account for 92 MiB, and the JSON string for 64 MiB.
  - Both MAPs: 571 → 397 MiB.
- **Time fell by 12 to 17 %.** Symbol pairing halved. The two analyses, inline attribution, frames and the DTO did not change and now make up most of the run.
- **The core diff now meets the 1 s budget at this size; the whole command does not.** In the throwaway build, core compare takes 0.66 to 0.77 s for 56,000 symbols a side, and the whole `run_diff` 2.6 s. Analyzing the two images alone takes 1.2 s.

The synthetic pair is the one from PERF-03, rebuilt. The generator is outside the repository. The ELF hashes differ from PERF-03's because the DWARF records the build directory; the MAP of the base is byte-identical.

| Input | SHA-256 |
|---|---|
| synthetic base ELF | `7b9c46b93eaf3cb4e47681a7fc002c811b330b7bf2d88a84c3709fa553ddf1ee` |
| synthetic base MAP | `d11d5c989178c5818c80da37ef8c4d663c12d80e8e73729f7a08b4d3a39c2672` |
| synthetic target ELF | `e98b8d9ac24792d513898895b89ee08971a864c2b6757dd2bf95f6aead298f47` |
| synthetic target MAP | `93ea9e75b96d819014114973a83f918474e3cc0ae67d9aafc5ab9678f956e937` |
| FalconFOC `rom-default` ELF | `389807eb2c660613546753c5cf9c18398a34a2dfca9fe8ad5c1aee0e90fabfb1` |
| FalconFOC `res-default` ELF | `0c519fc244f82bd87b3de33a37fc1ad052fce5f14dc14af372e05555fe0db10c` |
| `diff --json` synthetic pair, both MAPs (old = new) | `a898765a113703d5376a8235c2622ec27b33605a449884d006f5292d3a7c9656` |

The FalconFOC worktree was read, not written to.

**Not done, and why:**

- **`HashMap` instead of `BTreeMap` for maps used only for lookup.** A microbenchmark of 56,000 three-string keys gave 26 ms per pass with `BTreeMap` and 15 ms with `HashMap`. That is small next to the rest, and it would split one rule ("every map iterates in key order") into two.
- **The copies in `DiffSnapshotInput::from_snapshot`** (63 MiB) and **the inline and frames stages** (about 0.6 s together). Each needs its own change to a stage that this commit leaves alone. They are the next places to look if a real user's image approaches this size. FalconFOC's is 148 KB.

## 5. Gate and review

- **Gate:** `python scripts/check.py`, 21 of 21 steps PASS on the first run. It covered fmt, clippy with `--all-targets --all-features`, every Rust test including the three new ones, the frontend, drift (goldens unchanged, IPC bindings unchanged) and cargo-deny. The evidence and the changelog were written during that run, so `--only drift` ran again after the baseline was regenerated.
- **Owner store:** the desktop store was not opened. The hash of `firmwaresight-p0.sqlite` is unchanged before and after this work.
- **Independent review:** no findings. It read the change against the old `symbol_match.rs` and confirmed:
  - the `&str` keys order as the `String` keys did;
  - every indexed tally is present, and the counts equal the old per-side counts;
  - the target row is read only when it is the only one;
  - round 4's group order is unchanged;
  - nothing reads `facts.sections` or `facts.symbols` after they move;
  - the desktop reads none of the `Analysis.input` fields;
  - `to_json` is compact `serde_json::to_string` with nothing after it, so `write_json` prints the same bytes;
  - nothing else writes to stdout under `--json`, and every early return comes before the writer.

  Its one note: a serialization error would now leave part of the document on stdout before the panic, where `print!` left none. Serializing these DTOs cannot fail, as `to_json` already assumes.
