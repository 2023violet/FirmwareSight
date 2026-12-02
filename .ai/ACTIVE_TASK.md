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
D11_DWARF_SPIKE
```

- **Authorized by:** the Owner in chat on 2026-12-01 ("D11 spike"; `.ai/DECISIONS.md` G6 step 4, G9).
- **Branch:** `feature/d11-dwarf-spike` from `main` `c3ef66b`.
- **What it does:** documents only. Nothing in the product changes, and no dependency is added.
  - `evidence/D11-SPIKE/README.md`: what a throwaway `gimli` reader, kept outside the workspace, found in the reporting project's `-g` LTO image, with hashes of the inputs and of the reader;
  - `09_ADR/ADR-0046-dwarf-evidence-after-lto.md` (PROPOSED): the `gimli` dependency case and the order inline attribution, then struct/union layout and layout diff, then per-function frame size.
- **Next:** the Owner decides on the push, then on ADR-0046. Each D11 slice needs its own approval. D10c-3 (the store as a base) is still not authorized.
- **Last task:** `D10C2_GATE_IMAGES`, on `main` at `c3ef66b` (CI run `46825152814`, 11/11).

The history of earlier pointers is in [archive/2026-10-14/ACTIVE_TASK.md](archive/2026-10-14/ACTIVE_TASK.md).
