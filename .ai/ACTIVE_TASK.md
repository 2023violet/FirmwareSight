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
D11_1_INLINE_ATTRIBUTION
```

- **Authorized by:** the Owner in chat on 2026-12-02 ("开始 D11-1"; `.ai/DECISIONS.md` G11).
- **Branch:** `feature/d11-1-inline-attribution` from `main` `3b37a17`.
- **What it does:**
  - `firmwaresight-artifact` reads DWARF inline records with `gimli` 0.34.0 behind the `dwarf` feature (`dwarf::inline_evidence`), under explicit bounds; the CLI enables the feature;
  - Core's `domain::inlining` splits each function into its own code and code inlined from each function, and a diff's changed functions the same way; no DWARF is unavailable with its reason, never 0;
  - `diff:2` gains an optional `inlining` object; `analyze` and `diff` print an "Inlining (DWARF)" section, and `--markdown` carries it;
  - fixtures `fixtures/elf/dwarf/{nolto,partial}` (`scripts/gen_dwarf_fixtures.py`).
- **Found on the way, not in this slice:** a `-g` build carries symbols in non-allocated debug sections (unnamed locals, LTO's `<file>.c.<hash>` weak anchors). They enter the symbol comparison as `Added`/`Unknown` and ambiguous rows: 1,556 ambiguous rows between the reporting project's builds with and without `-g`, and 48 between the two `-g` fixtures ([evidence/D11-1-INLINE](../evidence/D11-1-INLINE/README.md)). Excluding them would be an ADR-0043 amendment.
- **Next:** the Owner decides on the push. D11-2 (struct and union layout) and D11-3 (frame sizes) each need their own approval.
- **Last task:** `D10C3_STORE_BASE`, on `main` at `3b37a17` (CI run `46841151615`, 11/11).

The history of earlier pointers is in [archive/2026-10-14/ACTIVE_TASK.md](archive/2026-10-14/ACTIVE_TASK.md).
