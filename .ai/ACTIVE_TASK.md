---
title: "Active Task"
doc_id: "FS-AI-005"
product: "FirmwareSight"
version: "0.6.0"
status: "ACTIVE_TASK"
owner: "Engineering"
last_updated: "2026-12-24"
---

# Active Task

```text
D12_LTO_NAMES
```

- **Authorized by:** the Owner, who started the task from its card on 2026-12-24 and asked for the merge with `main` in chat ("Merge 71fe98c"). The push is not part of it.
- **Branch:** `claude/affectionate-wing-da6054`, two commits from `5915673`, merged with `main` `7ed79a1`.
- **What it is:** two corrections under [ADR-0043](../09_ADR/ADR-0043-lto-aware-symbol-and-object-comparison.md) D4: the randomly named `ccXXXXXX.debug.temp.o` objects of a `-g` LTO link are no object rows, and History's Trends show LTO partitions as one object. Evidence: [D12-LTO-DEBUG-TEMP](../evidence/D12-LTO-DEBUG-TEMP/README.md).
- **Next:** the Owner decides on the push; then CI. A separate session corrects the inlining figure for functions discarded at address 0, on `claude/keen-agnesi-71efb5`.
- **Last task:** `D12_SOURCE_FILES`, `7ed79a1`. CI run `51741232724`: 11 of 11 jobs passed.

The history of earlier pointers is in [archive/2026-10-14/ACTIVE_TASK.md](archive/2026-10-14/ACTIVE_TASK.md).
