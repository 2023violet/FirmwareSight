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
PERF_02_OBJECT_SCALE
```

- **Authorized by:** the Owner in chat on 2026-12-10 ("开下一轮"), after PERF-01 reached `main` at `708a43a` (CI run `48675344042`, 11/11) and its closing note listed the audit findings it had left out.
- **Branch:** `perf/object-scale` from `main` `708a43a`.
- **What it does, commit 1 (no output changes, no ADR):** work that grew with the square of the number of objects in a link.
  - Core `domain::attribution::aggregate`: each MAP row found its object's and its library's running total by scanning the totals so far. Now a key index.
  - Core `domain::diff` object and library comparison: each base object scanned the target list, and each target object the base list. Now one lookup per side; a repeated key resolves to its first entry, as the scan did.
  - Core `domain::composition::build`: grouping a section's rows by object scanned the keys so far, and placing an object's symbols scanned the symbols already placed (one LTO partition can hold thousands). Now an index and a set.
  - Desktop `sort_and_split`, behind every Compare and Objects table page: the sort key, which can own a formatted string, was built twice per comparison. Now once per row; the order is unchanged.
  - Regression tests: three at 20,000 objects (3.1 s, 3.7 s and 2.8 s on the old code in a debug build; 0.13 s, 0.11 s and 0.23 s now) and one that counts key builds (14 on the old code for 5 rows, 5 now).
- **Commit 2, a stability defect the gate run exposed (no ADR):** `firmwaresight-project` `git::run_bounded` gave a Git command's output reader a fixed 250 ms after the child exited, and called a reader that missed it "overlong". On a loaded machine `rev-parse HEAD`'s 41 bytes were reported that way, every Git fact became Unknown, and a stored Gate run stopped matching its recomputation (`ERR-BUNDLE-6102`). The reader now gets what is left of the command's budget (at least 250 ms), and a reader that never answers is `TimedOut`. Found when `check.py` failed `bundle_ipc` while release builds ran beside it; reproduced on unchanged `main` under a 16-process CPU load (13 of 28 tests pass), and 28 of 28 pass with the fix in three runs. Two unit tests pin the rule; both fail on the old rule.
- **Proof:** see [evidence/PERF-02-OBJECT-SCALE](../evidence/PERF-02-OBJECT-SCALE/README.md). Old and new code give byte-identical CLI output in 68 cases and byte-identical attribution, composition trees and object diffs on 21 builds (fixtures and four real FalconFOC builds) and a synthetic 20,000-object link. Two independent reviews, one per commit, found nothing at confidence 80 or above.
- **Not in this branch:** CI caching, peak-memory measurement, committed robustness tests.
- **Next:** the Owner decides on the push.
- **Last task:** `PERF_01_QUADRATIC_PATHS`, `478bdb3` and `708a43a` (CI run `48675344042`, 11/11).

The history of earlier pointers is in [archive/2026-10-14/ACTIVE_TASK.md](archive/2026-10-14/ACTIVE_TASK.md).
