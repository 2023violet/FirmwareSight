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
D11_2_STRUCT_UNION_LAYOUT
```

- **Authorized by:** the Owner in chat on 2026-12-03 ("开始 D11-2"; `.ai/DECISIONS.md` G14).
- **Branch:** `feature/d11-2-layout` from `main` `084627c`.
- **What it does:**
  - `firmwaresight-artifact` loads the DWARF once (`dwarf::evidence`) and reads, beside the inline records, every struct and union definition with each member's bit offset and bit size; bitfields from DWARF 4 and 5 alike;
  - Core's `domain::layout` names each type (tag, or the typedef of an anonymous one), merges the copies units repeat, reports a name defined two ways as ambiguous, finds padding, and compares two builds: added, removed and changed types, and added, removed, moved and resized members; unknown is never 0;
  - `diff:2` gains an optional `layout` object; `analyze` and `diff` print a "Layout (DWARF)" section, `--markdown` carries it, and `analyze --layout NAME` prints one type's members;
  - fixtures `fixtures/elf/layout/{v1,v2,v1-dwarf4}` (`scripts/gen_layout_fixtures.py`).
- **Not proven on real builds:** only one real `-g` build exists, so a two-sided layout comparison is shown on the fixtures ([evidence/D11-2-LAYOUT](../evidence/D11-2-LAYOUT/README.md)).
- **Next:** the Owner decides on the push. D11-3 (frame sizes) needs its own approval.
- **Last task:** `D10A4_DEBUG_SECTION_SYMBOLS`, on `main` at `084627c` (CI run `46906596214`, 10/11: `Package macOS` never got a hosted runner).

The history of earlier pointers is in [archive/2026-10-14/ACTIVE_TASK.md](archive/2026-10-14/ACTIVE_TASK.md).
