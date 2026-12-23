---
title: "Active Task"
doc_id: "FS-AI-005"
product: "FirmwareSight"
version: "0.6.0"
status: "ACTIVE_TASK"
owner: "Engineering"
last_updated: "2026-12-23"
---

# Active Task

```text
D12_UNDOTTED_ROWS
```

- **Started by:** the session that implemented ADR-0048, on 2026-12-23, as a separate defect fix for the gap its evidence recorded. Not confirmed by the Owner in this session.
- **Branch:** `claude/focused-cannon-9f8248` from `main` `ad793e0`.
- **What it is:** the GNU ld MAP adapter reads input sections whose name has no leading dot (`noinit`, `asmstack`), as ADR-0033 D1 already says. Evidence: [evidence/D12-UNDOTTED-ROWS](../evidence/D12-UNDOTTED-ROWS/README.md).
- **Next:** the push to `main` needs the Owner's own approval; then CI.
- **Last task:** `D12_SCRIPT_RESERVE` (ADR-0048), `ad793e0`. CI run `51392945382`: 10 of 11 jobs passed; `macOS Core Smoke` was cancelled.

The history of earlier pointers is in [archive/2026-10-14/ACTIVE_TASK.md](archive/2026-10-14/ACTIVE_TASK.md).
