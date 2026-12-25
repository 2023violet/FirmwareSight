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
D12_SOURCE_FILES
```

- **Authorized by:** the Owner in chat on 2026-12-24 ("Start step 4", then "Implement as drafted"), step 4 of the plan drawn from how FalconFOC uses the tool. The push is not part of it.
- **Branch:** `docs/adr-0049` from `main` `5915673`.
- **What it is:** [ADR-0049](../09_ADR/ADR-0049-source-files-inside-lto-partitions.md), BASELINE: the LTO partition row split by source file, from DWARF. Evidence: [D12-SOURCE-FILES](../evidence/D12-SOURCE-FILES/README.md), and the research in [D12-SOURCE-SPIKE](../evidence/D12-SOURCE-SPIKE/README.md).
- **Next:** the Owner decides on the push; then CI. A separate session works on the `ccXXXXXX.debug.temp.o` rows such builds leave in the object comparison, on its own branch.
- **Last task:** `D12_UNDOTTED_ROWS`, `5915673`. CI run `51486996432`: 11 of 11 jobs passed.

The history of earlier pointers is in [archive/2026-10-14/ACTIVE_TASK.md](archive/2026-10-14/ACTIVE_TASK.md).
