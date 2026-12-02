---
title: "Active Task"
doc_id: "FS-AI-005"
product: "FirmwareSight"
version: "0.6.0"
status: "ACTIVE_TASK"
owner: "Engineering"
last_updated: "2026-12-02"
---

# Active Task

```text
D10A4_DEBUG_SECTION_SYMBOLS
```

- **Authorized by:** the Owner in chat on 2026-12-02 ("Start A2 slice"; `.ai/DECISIONS.md` G13), after approving ADR-0043 A2 (G12).
- **Branch:** `feature/d10a-4-debug-symbols` from `main` `d83350d`.
- **What it does:** symbols defined in a section whose stored role is `Debug` leave the symbol comparison (ADR-0043 A2):
  - Core reads each side's section roles (`symbol_match::diff_symbols_in`) and counts them in `BookkeepingCounts.debug`; a section that is only not allocated keeps its symbols; the snapshot and the store are unchanged;
  - `diff:2` gains `symbolComparison.excluded.{base,target}.debug`, optional in the schema and always written;
  - text, Markdown, HTML and the desktop name the group only when a side has one;
  - `fixtures/elf/dwarf` `nolto → partial` now reads as the same pair without `-g`: symbols +1 −2 ~8, 2 ambiguous, 48 left out as debug-section symbols.
- **Next:** the Owner decides on the push.
- **Last task:** `D11_1_INLINE_ATTRIBUTION`, on `main` at `d83350d` (read Actions for its CI run).

The history of earlier pointers is in [archive/2026-10-14/ACTIVE_TASK.md](archive/2026-10-14/ACTIVE_TASK.md).
