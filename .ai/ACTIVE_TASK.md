---
title: "Active Task"
doc_id: "FS-AI-005"
product: "FirmwareSight"
version: "0.6.0"
status: "ACTIVE_TASK"
owner: "Engineering"
last_updated: "2026-12-22"
---

# Active Task

```text
D12_PROVENANCE_RECIPE
```

- **Authorized by:** the Owner in chat on 2026-12-22 ("Start step 1"), step 1 of the plan drawn from how FalconFOC uses the tool. Steps 2 to 4 (an accepted growth review in the CLI Gate, a line for linker-script reservations in RAM, a design for source-file attribution after LTO) are not authorized.
- **Branch:** `docs/provenance-recipe` from `main` `41a52cd`.
- **What it does (documentation and a test; no product code, no ADR):**
  - The CMake recipe in `docs/ci/provenance.md` reads Git after every link instead of at configure time. The old one could make a stale baseline read as FRESH; FalconFOC reproduced that on 2026-12-02.
  - All three recipes see untracked files and changed submodules that a repository's settings hide, and an unset configuration name no longer makes the section malformed.
  - `scripts/tests/test_provenance_recipe.py` takes the recipes out of the document, builds with them and reads the section back.
- **Proof:** see [evidence/D12-PROVENANCE-RECIPE](../evidence/D12-PROVENANCE-RECIPE/README.md).
- **Next:** the Owner decides on the push.
- **Last task:** `PERF_04_DIFF_SCALE`, `41a52cd` (CI run `48799294716`, 11/11 on its third attempt).

The history of earlier pointers is in [archive/2026-10-14/ACTIVE_TASK.md](archive/2026-10-14/ACTIVE_TASK.md).
