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
D10C2_GATE_IMAGES
```

- **Authorized by:** the Owner in chat on 2026-12-01 ("Start D10c-2"; `.ai/DECISIONS.md` G8).
- **Branch:** `feature/d10c2-gate-images` from `main` `b586a6d`.
- **What it does:**
  - `fwsight gate --images [--root] [--baseline-root] [--image]`: one complete Gate per `[[images]]` entry, under that entry's budgets;
  - Git and the Release Notes are observed once and shared by every image;
  - per-image JUnit suites, with `<error>` for an image that was not judged;
  - the `images:1` schema gains the `gate` verb;
  - `action.yml` gains `images`, `root` and `baseline-root` inputs;
  - real-sample evidence is added to `evidence/D10C-MULTI-IMAGE/`.
- **Next:** the Owner decides on the push. D10c-3 (the store as a base) and the D11 spike each need their own approval.
- **Last task:** `D10C1_MULTI_IMAGE`, on `main` at `b586a6d` (CI run `46808225530`, 11/11).

The history of earlier pointers is in [archive/2026-10-14/ACTIVE_TASK.md](archive/2026-10-14/ACTIVE_TASK.md).
