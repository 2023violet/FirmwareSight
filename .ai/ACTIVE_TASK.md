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
D10C1_MULTI_IMAGE
```

- **Authorized by:** the Owner in chat on 2026-12-01 ("批准，开始 D10c-1"; `.ai/DECISIONS.md` G7). The same message approved ADR-0045, now BASELINE.
- **Branch:** `feature/d10c-multi-image` from `main` `2f787d4`, after the ADR commit `862f479`.
- **What it does:**
  - `[[images]]` in `firmwaresight.toml`;
  - `fwsight analyze --images` (with `--record --commit`) and `fwsight diff --images --base-root`;
  - the `urn:firmwaresight:schema:images:1` envelope, with text, `--summary-md` and `--markdown` over the set;
  - per-image statuses, including `configMismatch` (the ADR-0044 D3 amendment in Core);
  - `project doctor` image listing, docs and `docs/ci/multi-image.md`;
  - real-sample evidence in `evidence/D10C-MULTI-IMAGE/`.
- **Next:** the Owner decides on the push. D10c-2 (`gate --images`) and D10c-3 (the store as a base) each need their own approval.
- **Last task:** `D10C_MULTI_IMAGE_ADR` (ADR-0045 PROPOSED, `862f479`). Before it, `D10B_BASELINE_FRESHNESS` on `main` at `2f787d4` (CI run `46793730262`, 11/11).

The history of earlier pointers is in [archive/2026-10-14/ACTIVE_TASK.md](archive/2026-10-14/ACTIVE_TASK.md).
