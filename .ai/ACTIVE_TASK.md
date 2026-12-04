---
title: "Active Task"
doc_id: "FS-AI-005"
product: "FirmwareSight"
version: "0.6.0"
status: "ACTIVE_TASK"
owner: "Engineering"
last_updated: "2026-12-03"
---

# Active Task

```text
NONE (v0.10.0 released)
```

- **Last task:** `RELEASE_V0_10_0`. The Owner asked in chat on 2026-12-03 ("先准备 v0.10.0"), approved the push ("推送到 main") and the publication ("发布 v0.10.0").
  - The version commit `d0c8552` is on `main`. CI run `47238989813` passed 11/11, the macOS jobs included.
  - The tag `v0.10.0` points at `d0c8552`. The [GitHub release](https://github.com/2023violet/FirmwareSight/releases/tag/v0.10.0) is Latest and holds the six packages the CI built, `SHA256SUMS.txt`, `LICENSE`, `NOTICE` and `THIRD_PARTY_LICENSES.md`. Every package's build-provenance attestation was verified against `d0c8552` before upload.
- **Next:** not decided. G6 names a second real user on another toolchain (IAR, Keil or ESP-IDF) before the D-series widens beyond GCC. The DWARF facts are not yet in the desktop or the store.

The history of earlier pointers is in [archive/2026-10-14/ACTIVE_TASK.md](archive/2026-10-14/ACTIVE_TASK.md).
