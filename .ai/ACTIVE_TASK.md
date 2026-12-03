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
D11_3_FRAME_SIZES
```

- **Authorized by:** the Owner in chat on 2026-12-03 ("D11-3开始"; `.ai/DECISIONS.md` G15).
- **Branch:** `feature/d11-3-frames` from `main` `1caafcb`.
- **What it does:**
  - `firmwaresight-artifact` reads `.debug_frame` (`dwarf::evidence`) into one record per FDE: the largest CFA offset from the stack pointer, or unknown. It reads them whether or not the image has `.debug_info`. `stack_usage::read` reads GCC's `.su` files, keeping names and bytes only;
  - Core's `domain::frames` joins FDEs to function symbols, grouping aliases, and checks them against `.su` rows, reporting a difference without resolving it. It compares two builds by name, alias and LTO rename. Unknown is never 0, and frames are never summed;
  - `diff:2` gains an optional `frames` object. `analyze` and `diff` print a "Frames (.debug_frame)" section, which `--markdown` carries. `analyze --frames` lists every function, and `analyze --su PATH` checks the frames;
  - fixtures `fixtures/elf/frames/{v1,v1-O0,v2}` with their `.su` files (`scripts/gen_frames_fixtures.py`).
- **Not proven on real builds:** only one real `-g` build exists. The two-sided comparison of user code is shown on the fixtures ([evidence/D11-3-FRAMES](../evidence/D11-3-FRAMES/README.md)).
- **Next:** the Owner decides on the push. ADR-0046's three facts are then all delivered. The next step named in G6 is a second real user on another toolchain.
- **Last task:** `D11_2_STRUCT_UNION_LAYOUT`, on `main` at `41db47a`, then the yanked-crate fix at `1caafcb` (CI run `47108700872`, 11/11).

The history of earlier pointers is in [archive/2026-10-14/ACTIVE_TASK.md](archive/2026-10-14/ACTIVE_TASK.md).
