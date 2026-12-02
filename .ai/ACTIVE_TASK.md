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
D10C_MULTI_IMAGE_ADR
```

- **Authorized by:** the Owner in chat on 2026-12-01 ("开始 D10c"; `.ai/DECISIONS.md` G6 step 3: ADR-0045 design first, implementation approved separately).
- **Branch:** `feature/d10c-multi-image` from `main` `2f787d4`.
- **What it does:** writes ADR-0045 (PROPOSED): `[[images]]` in `firmwaresight.toml`, `--images` with `--root` / `--base-root` / `--baseline-root` on analyze, diff and gate, the `images` JSON envelope, per-image JUnit suites, aggregated exit codes, and the entry name as the weakest configuration-name source (amends ADR-0044 D3). No code changes.
- **Next:** the Owner reviews ADR-0045; then D10c-1, D10c-2 and D10c-3, each on its own approval.
- **Last task:** `D10B_BASELINE_FRESHNESS`, on `main` at `2f787d4` (CI run `46793730262`, 11/11).

The history of earlier pointers is in [archive/2026-10-14/ACTIVE_TASK.md](archive/2026-10-14/ACTIVE_TASK.md).
