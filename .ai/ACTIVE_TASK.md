---
title: "Active Task"
doc_id: "FS-AI-005"
product: "FirmwareSight"
version: "0.6.0"
status: "ACTIVE_TASK"
owner: "Engineering"
last_updated: "2026-11-26"
---

# Active Task

```text
D10A1_LTO_AWARE_DIFF
```

- **Authorized by:** the Owner in chat on 2026-11-26 (approved plan r3; `.ai/DECISIONS.md` G1–G5).
- **Branch:** `feature/d10a1-lto` from `main` `7e7f15f`.
- **What it does:** ADR-0043, Core and CLI text/JSON only:
  - ARM mapping, FILE and SECTION symbols leave the symbol comparison (the snapshot keeps them);
  - three-round symbol pairing (exact, binding change, suffix class: rename, clone, fragment);
  - LTO evidence and a note that per-function deltas include inlining;
  - GNU ld ltrans partitions folded into one "LTO partitions" row;
  - RAM span and alignment gaps per region;
  - diff schema major 2, with major 1 still verified inside old release bundles.
- **Next:** D10a-2 (desktop and HTML), then D10b (ADR-0044), each on its own approval.
- **Last task:** `RELEASE_V0_9_0`, published 2026-11-10 at `7e7f15f` (CI run `42825519314`, 11/11).

The history of earlier pointers is in [archive/2026-10-14/ACTIVE_TASK.md](archive/2026-10-14/ACTIVE_TASK.md).
