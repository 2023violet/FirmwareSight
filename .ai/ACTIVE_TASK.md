---
title: "Active Task"
doc_id: "FS-AI-005"
product: "FirmwareSight"
version: "0.6.0"
status: "ACTIVE_TASK"
owner: "Engineering"
last_updated: "2026-12-03"
---

# Active Task

```text
RELEASE_V0_10_0
```

- **Asked by:** the Owner in chat on 2026-12-03 ("先准备 v0.10.0"). Preparing the release is not publishing it: the tag, the GitHub release and the push each wait for the Owner's confirmation.
- **Branch:** `release/v0.10.0` from `main` `2f1facd`.
- **What it does:**
  - version 0.10.0 on every declared surface; the goldens and the pinned release id move with it;
  - `scripts/update_goldens.py` leaves the CLI's DWARF objects (`inlining`, `layout`, `frames`) out of `golden/core/p2-diff.json`, which is Core's document; their own CLI tests pin them;
  - the CHANGELOG's Unreleased section becomes 0.10.0: D10a (LTO-aware comparison, A1, A2), D10b (baseline freshness), D10c (several images per commit) and D11 (inlining, layout, frames).
- **Open before publishing:** the macOS jobs (`macOS Core Smoke`, `Package macOS`) were cancelled on `084627c` and `2f1facd` because no hosted macOS runner took them. The release ships a macOS build, so it needs a green macOS run on the release commit.
- **Last task:** `D11_3_FRAME_SIZES`, on `main` at `2f1facd` (CI run `47128924758`: 9 of 11 jobs passed, the two macOS jobs cancelled for runner capacity).

The history of earlier pointers is in [archive/2026-10-14/ACTIVE_TASK.md](archive/2026-10-14/ACTIVE_TASK.md).
