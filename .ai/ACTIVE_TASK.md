---
title: "Active Task"
doc_id: "FS-AI-005"
product: "FirmwareSight"
version: "0.6.0"
status: "ACTIVE_TASK"
owner: "Engineering"
last_updated: "2026-12-11"
---

# Active Task

```text
PERF_04_DIFF_SCALE
```

- **Authorized by:** the Owner in chat on 2026-12-11 ("开下一轮"), after PERF-03 reached `main` at `710cda7` (CI run `48734856947`, 11/11). PERF-03 had measured `diff` of two 48 MB images at 472 MiB (571 MiB with both MAPs) and 3.1 s.
- **Branch:** `perf/diff-scale` from `main` `710cda7`.
- **What it does (no output change, no ADR):**
  - **Symbol pairing borrows its keys.** Map keys are `&str` tuples, which order exactly as the `String` tuples they replace. One table per round holds both counts and the target row. Fragment folding and row building no longer clone entries.
  - **An analysis drops the file's bytes.** `Analysis.input` and `map_input` are an `InputRecord`, every fact of `GuardedInput` but its bytes. The parsed tables move into the snapshot instead of being copied.
  - **`diff --json` streams.** `diff_render::write_json` writes the same bytes as `render_json` to a buffered stdout.
- **Proof:** see [evidence/PERF-04-DIFF-SCALE](../evidence/PERF-04-DIFF-SCALE/README.md). 251 CLI cases are byte-identical between `710cda7` and this branch.
- **Next:** the Owner decides on the push.
- **Last task:** `PERF_03_CI_ROBUSTNESS_MEMORY`, `710cda7` (CI run `48734856947`, 11/11).

The history of earlier pointers is in [archive/2026-10-14/ACTIVE_TASK.md](archive/2026-10-14/ACTIVE_TASK.md).
