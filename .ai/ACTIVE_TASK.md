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
D12_SCRIPT_RESERVE
```

- **Authorized by:** the Owner in chat on 2026-12-23 ("Start step 3", then "Implement as drafted"), step 3 of the plan drawn from how FalconFOC uses the tool. Step 4 is not authorized.
- **Branch:** `docs/adr-0048` from `main` `f897d5f`.
- **What it is:** [ADR-0048](../09_ADR/ADR-0048-ram-reserved-by-the-linker-script.md), BASELINE, implemented on the branch. Evidence: [evidence/D12-SCRIPT-RESERVE](../evidence/D12-SCRIPT-RESERVE/README.md).
- **Next:** the push to `main` needs the Owner's own approval; then CI.
- **Last task:** `D12_ACCEPTED_GROWTH` (ADR-0047), `f897d5f`. CI run `51344875299`: 9 of 11 jobs passed; both macOS jobs were cancelled twice without a runner, so macOS is not verified for it.

The history of earlier pointers is in [archive/2026-10-14/ACTIVE_TASK.md](archive/2026-10-14/ACTIVE_TASK.md).
