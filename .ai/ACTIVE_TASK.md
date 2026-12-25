---
title: "Active Task"
doc_id: "FS-AI-005"
product: "FirmwareSight"
version: "0.6.0"
status: "ACTIVE_TASK"
owner: "Engineering"
last_updated: "2026-12-25"
---

# Active Task

```text
D11_DISCARDED_AT_ZERO
```

- **Authorized by:** the Owner, who started the task from its card on 2026-12-24 and asked for the merge with `main` in chat on 2026-12-25 ("Merge 2eec5be"). The push is not part of it.
- **Branch:** `claude/keen-agnesi-71efb5`, two commits from `7ed79a1`, merged with `main` `2803f37`.
- **What it is:** two corrections under [ADR-0046](../09_ADR/ADR-0046-dwarf-evidence-after-lto.md) for images whose code starts at address 0: inlining and stack frames no longer take in a function the linker discarded. Evidence: [D11-DISCARDED-AT-ZERO](../evidence/D11-DISCARDED-AT-ZERO/README.md).
- **Next:** the Owner decides on the push; then CI.
- **Last task:** `D12_LTO_NAMES`, `2803f37`. CI run `51751186304`: 11 of 11 jobs passed.

The history of earlier pointers is in [archive/2026-10-14/ACTIVE_TASK.md](archive/2026-10-14/ACTIVE_TASK.md).
