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
D10B_BASELINE_FRESHNESS
```

- **Authorized by:** the Owner in chat on 2026-12-01 ("Start D10b"; `.ai/DECISIONS.md` G2, G6 step 2).
- **Branch:** `feature/d10b-freshness` from `main` `2a9340f`.
- **What it does:** ADR-0044. Embedded `.fwsight.provenance`, declared and observed provenance recorded with `analyze --record`, migration 0010 `build_provenance`, `diff --base-commit / --target-commit` verdicts with an optional `freshness` object in diff major 2, `diff --record`, and exit 7 under `--require-fresh-baseline`.
- **Next:** D10c (ADR-0045, multi-image workflow), design first, G6 step 3.
- **Last task:** `D10A3_FRAGMENTS_ACROSS_SIDES`, on `main` at `2a9340f` (CI run `46754184451`, 11/11).

The history of earlier pointers is in [archive/2026-10-14/ACTIVE_TASK.md](archive/2026-10-14/ACTIVE_TASK.md).
