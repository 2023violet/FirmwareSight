# PERF-03: CI tool cache, committed robustness tests, peak memory

Authorized by the Owner in chat on 2026-12-10 ("开下一轮"), after PERF-02 reached `main` at `6358b09` and its closing note named these three audit items. No ADR: no product code changes. One commit.

## 1. CI: the two pinned tools come from a cache

The slowest steps of run `48699775107`, the last run before this branch (all 11 jobs green):

| Job | Step | Seconds |
|---|---|---|
| Package Windows | Install the pinned Tauri CLI (`cargo install tauri-cli@2.12.1 --locked`) | 654 |
| Package Windows | Build and verify the Windows package | 657 |
| Rust (windows-latest) | `check.py --only rust` | 440 |
| Package Ubuntu | Install the pinned Tauri CLI | 367 |
| Package macOS | Install the pinned Tauri CLI | 359 |
| Dependency policy | Install cargo-deny (`cargo install cargo-deny@0.20.2 --locked`) | 142 |

The run took 22 minutes from first job start to last job end, and Package Windows was the last job. Half of it was compiling a CI tool that does not change between runs.

What changed in `.github/workflows/p0-check.yml`:

- **The versions are named once.** `TAURI_CLI_VERSION` and `CARGO_DENY_VERSION` sit in the workflow `env`, and every step reads them from there.
- **The binary is restored first.** Each job restores `~/.cargo/bin/cargo-tauri` (or `cargo-deny`) with `actions/cache@v4`, a first-party action. The key is the tool version, `runner.os`, `runner.arch` and the hash of `rust-toolchain.toml`.
- **The restored binary is checked before use.** The install step compares the binary's own `--version` with the pin. On a miss or a mismatch it runs the same `cargo install … --locked`, with `--force` so a wrong binary is replaced. A cold or stale cache costs time, never correctness.
- **Pull requests cannot feed `main`.** Caches are scoped by ref, and a pull request writes only to its own scope, which `main` never reads. The package jobs, the only users of tauri-cli, do not run on pull requests.

What was checked here: the workflow parses and still holds nine jobs. Both comparisons match the installed tools on this machine, `tauri-cli 2.12.1` and `cargo-deny 0.20.2`, run through `bash` as the workflow runs them. An absent tool gives an empty string, which takes the install branch.

**Not proven before the push.** The first run on `main` after the push misses the cache, compiles as before and saves the binaries. The run after it is the measurement: there, each `--version` line should print without a compile before it. Expected saving: about 11 minutes on the Windows package job, which leaves its own 657 s package build as the critical path.

**Not done:** caching `target/` or the Cargo registry. The package and Rust jobs build several GB per runner, and the repository's 10 GB cache budget would evict them across three platforms. The tool binaries are a few MB each.

## 2. Damaged inputs never panic a reader

`crates/firmwaresight-artifact/tests/mutation_robustness.rs` turns the audit's one-off mutation sweep into four committed tests. Each derives damaged copies of committed fixtures from a fixed seed (xorshift64\*), so a failure names a case that reproduces on any machine. Each runs the reader inside `catch_unwind`. A debug build also turns integer overflow into a panic, so an unchecked size or offset fails here even where release would wrap.

| Test | Inputs | Damage | Cases | Outcome |
|---|---|---|---|---|
| `damaged_elfs_never_panic_the_elf_or_dwarf_readers` | 11 ELFs: symbols, DWARF inline/layout/frames, LTO, armlink, Clang, provenance, stripped, long preamble | truncations; byte flips; hostile 32-bit words at random offsets and in every header and section-header field (name, type, offset, size, link, info, entry size) | 11,964 | 10,481 parsed, 1,483 refused, 0 panics |
| `damaged_maps_never_panic_any_map_adapter` | 5 GNU ld MAPs, 1 armlink MAP, 1 IAR sample | truncations; lines dropped, repeated, swapped; numbers replaced by `0x0`, `u64::MAX`, one past `u64`, `0x`, `0xg`, `-1`, nothing; stray characters | 2,548 | 2,355 parsed, 193 refused, 0 panics |
| `damaged_stack_usage_rows_never_panic_the_row_reader` | 3 `.su` files | every prefix of every row; hostile numbers; stray tabs, colons, NUL | 1,530 | 0 panics |
| `damaged_elf_and_map_pairs_never_panic_the_pipeline` | 3 ELF+MAP pairs (GNU ld, LTO, armlink) through `pipeline::analyze` | every fourth damaged ELF with the intact MAP, every fourth damaged MAP with the intact ELF | 1,038 | 0 panics |

The two counting tests also require both outcomes in volume, so that damage which never got past the header (all refused) or never touched anything read (all parsed) cannot pass as a proof. The pipeline test writes its files under Cargo's `CARGO_TARGET_TMPDIR` and removes them. The four tests take about 10 s in a debug build.

**Do the tests catch what they claim?** Each was run once against a deliberately broken reader:

| Injected defect | Caught by |
|---|---|
| `map::parse_any` panics on the text `0x10000000000000000` | MAP test (case 160) and pipeline test |
| `elf::parse` panics when `e_shnum` is `0xffff` | ELF test (field at offset 48) and pipeline test |
| `stack_usage::parse_row` panics on a NUL | `.su` test |
| `.debug_frame` reading unwraps the FDE iterator instead of returning its error | ELF test: gimli `UnknownVersion(171)` after a byte flip in `.debug_frame` |
| inline reading unwraps the DIE iterator instead of returning its error | ELF test: gimli `InvalidAbbreviationCode(1867)` after a byte flip in `.debug_info` |

The last two show that damage reaches inside the DWARF readers, not only the container. Every injection was reverted. None of the four tests found a panic in the unchanged readers, which agrees with the audit's earlier sweep of 3,000 mutants.

## 3. Peak memory

`04_TECH/06_PERFORMANCE_BUDGETS.md` asks P0 to record peak RSS at about 100, 256 and 512 MiB. `P0_TECHNICAL_VALIDATION/P0_PERFORMANCE_REPORT.md` left it NOT MEASURED, for two reasons:

- polling misses the peak of a process that lives a few hundred milliseconds;
- the alternative was Win32 code inside the CLI.

`scripts/measure_workloads.py` now reads each child's own peak from the operating system after the child exits:

- **Windows:** `GetProcessMemoryInfo` on the process handle `subprocess` still holds. Peak working set, and peak commit beside it.
- **Linux and macOS:** the `ru_maxrss` that `os.wait4` returns for that child. On Linux it also counts the high-water mark of the memory the child replaced at exec, which under vfork is the harness's own, so a reading never falls below the harness's peak (some tens of MiB). Large rows are the child's own; a few-MiB fixture row is not. The figures below are from Windows, where the reading is the child's alone.

The CLI is unchanged and takes no dependency. Two new `scripts/tests` cases pin the reading:

- a child that writes 256 MiB, then exits, must report at least 256 MiB, and 200 MiB more than an idle child. The margin is wide on purpose, for the Linux floor above;
- the exit code and UTF-8 stderr must come back unchanged.

New options:

- `--extra ELF[,MAP]` analyzes a real build or a large link;
- `--diff OLD,NEW[,OLD_MAP,NEW_MAP]` times `diff --json` on a pair.

The rewrite also fixed a defect that was already in the script. The warm-up run decoded the CLI's UTF-8 output with the console code page, and on a Chinese Windows that raised `UnicodeDecodeError` in the reader thread.

Windows 10 x64, 8 logical CPUs, release `fwsight.exe` from this branch, three runs per row. Peak is the largest of the three; the spread was at most 0.4 MiB.

| Workload | File | Total (median) | Peak working set | Peak commit | Result |
|---|---|---|---|---|---|
| `p0-basic` fixture | 7,288 B | 9 ms | 4.9 MiB | 1.0 MiB | accepted |
| `p0-dual-region` fixture + MAP | 10,960 B | 9 ms | 5.1 MiB | 1.0 MiB | accepted |
| `guard-100mib.elf` (P0 synthetic: a real header, then padding) | 100 MiB | 559 ms | 104.5 MiB | 101.1 MiB | accepted |
| `guard-256mib.elf` | 256 MiB | 1,408 ms | 260.5 MiB | 257.4 MiB | accepted |
| `guard-512mib.elf` | 512 MiB | 2,808 ms | 516.6 MiB | 513.9 MiB | accepted |
| `guard-over-512mib.elf` | 512 MiB + 1 KiB | 7 ms | 4.4 MiB | 1.0 MiB | refused, `ERR-GUARD-0001` |
| FalconFOC `res-default` (AT32F415) + MAP | 147,808 B | 16 ms | 5.9 MiB | 2.1 MiB | accepted |
| Synthetic 50,000-function link | 48.0 MB | 684 ms | 120.4 MiB | 121.2 MiB | accepted |
| The same + its 8.1 MB MAP | 48.0 MB | 1,016 ms | 169.5 MiB | 171.9 MiB | accepted |

| `diff --json` | Total (median) | Peak working set | Peak commit |
|---|---|---|---|
| P2 fixture pair, both MAPs | 10 ms | 5.4 MiB | 1.2 MiB |
| Synthetic pair, ELF only | 3,125 ms | 472.2 MiB | 525.5 MiB |
| Synthetic pair, both MAPs | 3,826 ms | 571.4 MiB | 628.6 MiB |

What the numbers say:

- **The guard bound holds as derived.** P0 derived "at most one full buffer per input" from the code path. Measured, the guard workloads peak at the file size plus 4.5 MiB, and an input over the limit is refused at 4.4 MiB, before any buffer exists.
- **Structure costs memory beyond the buffer.** The guard files are padding, so they parse in under a millisecond. A real-shaped image costs 2.6 times its size: 120 MiB for 48 MB (45.8 MiB) holding 164,024 symbols, 50,001 functions with frames and 480,000 inlined bytes. Its MAP adds 49 MiB.
- **`diff` is the largest consumer.** Two such images peak at 472 MiB, about twice the two single analyses (2 × 120 MiB). The `--json` document is 41 MB, and the comparison compares about 56,000 symbols a side after leaving out 108,000 ARM mapping and FILE symbols each. `diff` prints no stage timings, so the time cannot be split by measurement. By subtraction (derived, not observed), the comparison and rendering take about 1.8 s of the 3.1 s. The budget's target is "about 1 s" for a core diff of 100k-symbol snapshots.
- **Extrapolating from these numbers (derived, not measured):** at the 512 MiB guard limit, a real-shaped image of that size would need about 1.3 GiB to analyze and about 5 GiB to diff against another. No real firmware near that size exists in this repository's evidence; FalconFOC's image is 148 KB.

The synthetic link has 2,000 C files of 25 functions each, every function with an inlined helper, plus data. It was compiled by `arm-none-eabi-gcc` 14.3.1 with `-mcpu=cortex-m4 -mthumb -O1 -g -ffunction-sections -fdata-sections` and linked by GNU ld with a MAP. The target build grows every tenth file's functions and adds one function to each. The generator stays outside the repository.

| Input | SHA-256 |
|---|---|
| synthetic base ELF | `36390f6f83a31f6da17ae5ec15a956485cd8889b3bfcf5e025b9772ec78433af` |
| synthetic base MAP | `d11d5c989178c5818c80da37ef8c4d663c12d80e8e73729f7a08b4d3a39c2672` |
| synthetic target ELF | `431ba2e3f86adf2085cfc602e97902ccdc8d3400c1ecc4c8d9da0e1369206da3` |
| synthetic target MAP | `93ea9e75b96d819014114973a83f918474e3cc0ae67d9aafc5ab9678f956e937` |
| FalconFOC `res-default` ELF | `0c519fc244f82bd87b3de33a37fc1ad052fce5f14dc14af372e05555fe0db10c` |
| FalconFOC `res-default` MAP | `b8b8da8a2bef5a6af168bfb88f93c363e121f96f1ce5e975374ac94e0d723b05` |

The FalconFOC worktree was read, not written to.

## 4. Gate and review

- **Gate:** `python scripts/check.py`, 19 of 19 steps PASS. The first run stopped at `rust/fmt` on the new test file's layout. After `cargo fmt`, the full rerun passed, including clippy with `--all-targets --all-features` and the new tests in `rust/test` and `drift/python regressions`.
- **Owner store:** the desktop store was not opened. The hash of `firmwaresight-p0.sqlite` is unchanged before and after this work.
- **Independent review:** one finding at confidence 80 or above, which is applied. On Linux, a child's `ru_maxrss` also counts the high-water mark of the memory it replaced at exec (under vfork, the harness's own). The first version of the Python test asked for 60 MiB above an idle child out of 64 MiB written, which could fail on `ubuntu-latest`. It now writes 256 MiB and asks for 200 MiB above idle, and the script and this file state the floor. Everything else was confirmed:
  - the workflow: `actions/cache` with a path that does not exist on one OS, `~` on Windows, `env` in the key, a failed install never cached, `--force`, `shell: bash`;
  - the determinism and helper arithmetic of the Rust tests;
  - the Windows `PROCESS_MEMORY_COUNTERS` layout;
  - how the POSIX branch reaps its child;
  - the evidence arithmetic.

  Its two precision notes are also applied: the guard overhead is 4.5 MiB, and the real-shaped ratio is 2.6.
- **Not run here:** the POSIX branch of the harness. This host has no Linux. The `drift` job on `ubuntu-latest` runs the two Python tests after the push.
