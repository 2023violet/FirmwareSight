---
title: "Active Task"
doc_id: "FS-AI-005"
product: "FirmwareSight"
version: "0.6.0"
status: "ACTIVE_TASK"
owner: "Engineering"
last_updated: "2026-12-10"
---

# Active Task

```text
PERF_03_CI_ROBUSTNESS_MEMORY
```

- **Authorized by:** the Owner in chat on 2026-12-10 ("开下一轮"), after PERF-02 reached `main` at `6358b09` (CI run `48699775107`, 11/11) and its closing note named the three audit items it had left out.
- **Branch:** `perf/ci-robustness` from `main` `6358b09`.
- **What it does (no product code changes, no ADR):**
  - **CI tool cache.** The two CI tools installed with `cargo install` (tauri-cli 2.12.1 in the three package jobs, cargo-deny 0.20.2 in `deny`) are restored from `actions/cache` instead of compiled on every run. In run `48699775107` that compile took 654 s of the Windows package job (the run's critical path, 22 min), 359 s and 367 s on macOS and Ubuntu, and 142 s in `deny`. The install step checks the restored binary's `--version` against the pin and falls back to the same `--locked` source build on a miss or a mismatch. First-party action only; versions named once in the workflow `env`.
  - **Committed robustness tests.** `crates/firmwaresight-artifact/tests/mutation_robustness.rs` derives damaged copies of the committed fixtures with fixed seeds (truncations, byte flips, hostile words in every ELF header and section-header field, dropped, repeated and swapped MAP lines, hostile numbers, stray characters) and requires every ELF, DWARF, MAP (GNU ld, armlink, IAR) and `.su` reader, and the whole pipeline on damaged ELF+MAP pairs, to return a result or an error, never panic. None panics today.
  - **Peak memory, measured.** Peak working set and peak commit of the release CLI on fixtures, a real FalconFOC build and a synthetic 50,000-function link, recorded in evidence only.
- **Proof:** see [evidence/PERF-03-CI-ROBUSTNESS-MEMORY](../evidence/PERF-03-CI-ROBUSTNESS-MEMORY/README.md).
- **Not provable before the push:** the cache's effect. The first run on `main` after the push is a cold miss and compiles as before; the run after it is the measurement.
- **Next:** the Owner decides on the push.
- **Last task:** `PERF_02_OBJECT_SCALE`, `ac37b0b`, `e9c77d2` and `6358b09` (CI run `48699775107`, 11/11).

The history of earlier pointers is in [archive/2026-10-14/ACTIVE_TASK.md](archive/2026-10-14/ACTIVE_TASK.md).
