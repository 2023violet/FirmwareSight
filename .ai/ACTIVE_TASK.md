---
title: "Active Task"
doc_id: "FS-AI-005"
product: "FirmwareSight"
version: "0.6.0"
status: "ACTIVE_TASK"
owner: "Engineering"
last_updated: "2026-12-10"
---

# Active Task

```text
PERF_01_QUADRATIC_PATHS
```

- **Authorized by:** the Owner in chat on 2026-12-10 ("开始修复"), after a performance and stability audit of `main` `cb44991` found two quadratic paths.
- **Branch:** `perf/quadratic-fixes` from `main` `cb44991`.
- **What it does (no output changes, no ADR):**
  - `firmwaresight-artifact` `map::normalize_contributions`, shared by the GNU ld, armlink and IAR adapters: the out-of-tree anchors are a set looked up by directory prefix, and the per-key owner check is a set. A list scanned per row had made a large MAP quadratic: 8,000 functions took 10 s, and 50,000 an estimated 5 minutes;
  - Core `domain::frames::compare`: the "aliases split" count is taken once per slot instead of per pair. 50,000 functions took 5 s in this step alone;
  - two regression tests at 20,000 rows and functions; on the old code they take 80 s and 14 s in a debug build.
- **A second, separate commit:** `Cargo.lock` moves `serde_json` 1.0.151 → 1.0.157 and `serde`, `serde_core`, `serde_derive` 1.0.229 → 1.0.230, nothing else; `THIRD_PARTY_LICENSES.md` follows (versions only). `cargo-deny` failed on three `serde_json` advisories (RUSTSEC-2026-0649, -0650, -0659) and then on `serde` 1.0.229 being yanked, both after `cb44991`, so `main` fails that step too until this lands.
- **Proof:** stdout of the old and new release binaries is byte-identical in 45 cases (real FalconFOC builds, every fixture MAP, synthetic links up to 50,000 functions). See [evidence/PERF-01-QUADRATIC](../evidence/PERF-01-QUADRATIC/README.md).
- **Next:** the Owner decides on the push. The audit's other findings (the attribution `accumulate` scan, the desktop `sort_and_split` per-comparison allocation, CI caching) are not in this branch.
- **Last task:** `RELEASE_V0_10_0`, `d0c8552` (CI run `47238989813`, 11/11), published as v0.10.0.

The history of earlier pointers is in [archive/2026-10-14/ACTIVE_TASK.md](archive/2026-10-14/ACTIVE_TASK.md).
