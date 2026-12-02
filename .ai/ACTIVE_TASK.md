---
title: "Active Task"
doc_id: "FS-AI-005"
product: "FirmwareSight"
version: "0.6.0"
status: "ACTIVE_TASK"
owner: "Engineering"
last_updated: "2026-12-01"
---

# Active Task

```text
D10C3_STORE_BASE
```

- **Authorized by:** the Owner in chat on 2026-12-02 ("都批准"; `.ai/DECISIONS.md` G10), together with ADR-0046.
- **Branch:** `feature/d10c3-store-base` from `main` `c132b13`.
- **What it does:**
  - `fwsight diff --images --base-from-store --base-commit SHA [--store FILE]`: each image's base is its stored build of that commit, matched by the entry's name and file name, read from the store alone;
  - several stored builds with different bytes, or only unnamed ones, leave the image uncompared, with the INCONSISTENT or configuration-indistinguishable verdict in its row;
  - a found base is assessed by Core like any other side, so a STALE one exits 7 under `--require-fresh-baseline`;
  - `Database::images_of_commit`, which `provenance_peers` now reads through;
  - ADR-0046 moves to BASELINE.
- **Next:** the Owner decides on the push. Each D11 slice (inline attribution, struct/union layout, frame sizes) needs its own approval.
- **Last task:** `D11_DWARF_SPIKE`, on `main` at `c132b13` (CI run `46832222702`, 11/11).

The history of earlier pointers is in [archive/2026-10-14/ACTIVE_TASK.md](archive/2026-10-14/ACTIVE_TASK.md).
