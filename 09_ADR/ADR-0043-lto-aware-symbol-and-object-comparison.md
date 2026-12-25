---
title: "ADR-0043: LTO-aware symbol and object comparison"
doc_id: "FS-ADR-0043"
product: "FirmwareSight"
version: "0.9.0"
status: "BASELINE"
owner: "Engineering"
last_updated: "2026-12-24"
---

# ADR-0043: LTO-aware symbol and object comparison

## Status

**BASELINE** (2026-11-26). Batch D10a (`.ai/DECISIONS.md` G1). D10a-1 implements it in Core and the CLI; D10a-2 presents the same facts in the desktop and HTML.

Amendment A2 (debug-section symbols) is **BASELINE** (2026-12-02), approved by the Owner (`.ai/DECISIONS.md` G12) and implemented in batch D10a-4 (G13).

## Context

The first real user report came from a GCC project: Arm GNU Toolchain 14.3.Rel1, `-Os`, and partial LTO, where one anchor file is built with `-fno-lto`. Its maintainer re-checked every claim twice against the project's own builds. One of those comparisons, a build without LTO (109,916 B) against a build with LTO (103,920 B), showed five defects in 0.9.0:

| # | What the user saw | Why |
|---|---|---|
| 1 | 1,616 symbol rows "ambiguous" | ARM mapping symbols (`$t` 540 → 444, `$d` 315 → 277) and FILE symbols (83 → 45) repeat their key by design and were compared like functions |
| 2 | `foc_parameter_table` "added"; `foc_current_step_internal.lto_priv.0` "added" | A symbol was paired only by exact (name, kind, binding). LTO localizes globals (`R` → `r`), globalizes and renames locals (`t foo` → `T foo.lto_priv.0`), and stacks suffixes (`f.part.0` → `f.part.0.lto_priv.0`) |
| 3 | `foc_board_calibration_poll` +5,416 B | Inlining moved bytes between functions. Without DWARF this cannot be attributed, and the report did not say the build used LTO |
| 4 | 41 objects "removed", 3 `cccIVI6e.ltrans{0,1,2}.ltrans.o` "added" | GNU ld's MAP charges LTO code to temporary partition files whose names change on every link |
| 5 | RAM 14,036 B against the linker's 14,040 B | FirmwareSight sums section sizes; `--print-memory-usage` measures the span from the first section to the end of the last, including a 4 B alignment gap between `.data` and `.bss` |

GCC clones exist without LTO too: the non-LTO build already has 7 `.isra` and 2 `.part` symbols.

## Decision

### D1. Bookkeeping symbols leave the comparison

- A symbol is **bookkeeping** when:
  - it is an AAELF mapping symbol, meaning its name is `$a`, `$t`, `$d` or `$x`, alone or followed by `.` and anything (`$d.realdata`). `$foo` is not one;
  - or its kind is FILE or SECTION.
- The snapshot keeps every symbol (Observed), so snapshot ids and stored rows do not change.
- The symbol comparison, its rankings and its counts exclude bookkeeping symbols. Their raw numbers are reported per side as `excluded { mapping, file, section }`.

### D2. Three pairing rounds

Each round sees only what the rounds before it left unpaired. A round pairs a key only when it is unique on both sides; otherwise the rows stay unpaired and ambiguous, as before.

1. **Exact:** (name, kind, binding), unchanged. A global `foo` and another file's `static foo` still pair separately.
2. **Binding change:** (name, kind). The row records `bindingChange`: `localized` (global or weak to local) or `globalized` (local to global or weak).
3. **Suffix class:** the name is reduced in a fixed order.
   - First the **rename** suffix `.lto_priv.N` is stripped from the outside, repeatedly. What remains is the pre-rename name. If that name is unique on each side's whole comparable symbol set, the pair is `renamed`. A binding change is recorded beside it: `t foo` → `T foo.lto_priv.0` is `pairing = renamed, bindingChange = globalized`.
   - Then the outermost remaining suffix is classified:
     - **clone** (`.isra.N`, `.constprop.N`): a specialized copy, not the same function. An unpaired clone is reported as `clone` with the name of the function it was cloned from. It is never paired with that function; the original, if still present, pairs with itself.
     - **fragment** (`.part.N`, `.cold`, `.cold.N`): split off from a parent. Fragments are never paired on their own. Each side adds its fragments' bytes to the parent's, and the parent row compares "parent with fragments" as `withFragments`, listing the fragment names and how many there are. A fragment whose parent is absent on that side stays a row of its own.
- The fields are independent: `pairing` is one of `exact`, `renamed`, `clone`, `withFragments`; `bindingChange` is one of `none`, `localized`, `globalized`. Both are Derived; the rows keep both original names.
- A row left unpaired and ambiguous is not listed among the largest added symbols, the rule sections and objects already follow; it stays in the full table.

### D3. LTO evidence and what a per-function delta means

- A build carries LTO evidence (Observed) when its MAP lists GNU ld partition objects (`*.ltransN.ltrans.o` or `*.ltransN.o`), or its symbol table holds `.lto_priv.` names. The evidence records:
  - which of the two it is;
  - the partition count;
  - how many objects stayed outside LTO.
- When either side carries it, the diff states a fact: link-time optimization moves bytes between functions (inlining), so a per-function delta is not code growth, and attributing it per function needs DWARF.
- It adds one summary line: functions that disappeared total X B; functions that grew total Y B. No claim is made about where bytes were inlined.

### D4. LTO partitions are one row

- Partition objects fold into a single object row keyed `LTO partitions`, so the random prefix never reaches a key.
  - Its bytes are Observed.
  - Which source objects they came from is Unknown, with the reason: the MAP records partitions, not sources.
- Objects outside LTO (anchor files with `-fno-lto`, libraries, startup assembly) are attributed and compared one by one, as before.
- When only one side has partitions, the other side's unpaired objects that are not ambiguous are compared as one group against the partition row.
  - Library members count too. The reported project links its own code from a CMake static library (`libfalconfoc-board1.a(foc_runtime.c.obj)`), and LTO absorbs those members like any other object. A member LTO left alone, such as a runtime library's, pairs with itself, so it is never folded.
  - The row is `Changed`, its delta is Derived, and it lists the folded object keys.
  - They are no longer reported as removed or added objects. An archive whose members were folded is not reported as a removed or added library either; it is named as a library that went into the partitions.
- Composition and the growth waterfall read the same Core rows.
- The portable diff document carries no object rows (ADR-0033 D7), so the fold is visible in the text, the desktop and the summary; the document's `lto` block says the partitions exist.

**Implementation note (2026-12-24): early-debug objects.** With `-flto` and `-g`, GCC also gives the linker one early-debug object per LTO input, a temporary file named at random: `ccXXXXXX.debug.temp.o`. It holds `.comment` and `.debug_*` content and nothing the device loads. The rule above did not name these files, so they reached the object rows, the comparison and the count of objects outside LTO.

- They are neither application objects nor partitions. A MAP row of one that costs no Flash and no RAM is left out of the object rows, and the file is counted neither as a partition nor as outside LTO.
- A row that has bytes, or whose charge is Unknown, is folded into `LTO partitions`. No byte is hidden.
- The name must be `cc`, six letters or digits, and `.debug.temp.o`. With `-save-temps` GCC names the file after the LTO input instead (`control.o.debug.temp.o`, `libapp.a@0xa2.debug.temp.o`); those are recognized too. A library member is never one.
- The rule applies when rows are summed, not when they are stored: the store keeps the rows as the MAP lists them, and builds stored earlier are read under the same rule.

**Implementation note (2026-12-24): History.** The trend of ADR-0041 summed objects by their stored key, so each partition's random name read as an object that appears in one build and is gone in the next. It now takes its object rows from the same Core rule (`object_row_key`), and the partitions are one series. In a history that crosses the switch to LTO, the source objects drop to 0 and `LTO partitions` rises from 0; the trend does not fold them into a group as a two-build comparison does.

### D5. Two RAM figures

- Each memory region gains:
  - `spanBytes`, the end of the last charged section minus the start of the first;
  - `gaps`, each hole between consecutive sections, with its address and size.
  Both are Derived from the section intervals the region already holds.
- The diff carries them per side when its input still holds the sections (the CLI). A stored build keeps no section intervals, so there they are Unknown with that reason.
- Budgets and Gate rules keep using the section sum.

### D6. diff schema major 2

`urn:firmwaresight:schema:diff:2`, `schemaVersion: 2`. Counts and rows change meaning, so the major changes (`04_TECH/26`).

| Field | Major 1 | Major 2 |
|---|---|---|
| `counts.symbolsAdded / symbolsRemoved / symbolsChanged` | Every symbol, bookkeeping included, paired by (name, kind, binding) | Comparable symbols only, after D2: added and removed are rows no round paired; changed are pairs that differ |
| `counts.symbolsAmbiguous` | Unpaired rows of a repeated key | The same, over comparable symbols only |
| `unchanged.symbols` | Identical pairs | The same, over comparable symbols only |
| `symbolComparison` (new) | — | `rawTotal { base, target }`, `excluded { base, target }` each `{ mapping, file, section }`, `pairing { exact, renamed, clone, withFragments }`, `bindingChange { localized, globalized }` |
| `symbolChanges[].pairing`, `.bindingChange`, `.baseName`, `.targetName`, `.fragments` (new) | — | D2 |
| `lto` (new) | — | Per-side LTO evidence (D3) |
| `base.memory.regions`, `target.memory.regions` (new) | — | Span and gaps per region (D5), or Unknown with a reason |

- A release bundle written by an earlier version carries `diff:1`. Bundle verification keeps the frozen `schemas/diff-v1.schema.json` and accepts major 1 or 2 for `diff.json` only, so every published bundle still verifies.
- A bundle written from now on carries major 2, and the manifest records `diff_schema_version: 2`.
- The release id records the schema majors (`schemas=…,diff:N,…`). It records the major of the `diff.json` the bundle carries; a bundle without one keeps recording `diff:1`, the value every id has recorded for it, so no published bundle stops re-deriving its own id. A verifier reads the major from the bundle's own `diff.json`.
- `fwsight analyze --json` (`p0-internal`) gains an `lto` object, omitted when the build carries no LTO evidence. The portable `analysis:1` document does not change. Region spans appear in the analyze text and in the diff document.

## Amendment A1 (2026-12-01, batch D10a-3): fragments pair across sides

The reporting project checked D10a on its real builds and found one case D2 left open. The base build holds `foc_board_encoder_lut_fit` (1,068 B). In the target, LTO inlined that parent away and kept only its split-off body `foc_board_encoder_lut_fit.part.0` (932 B). D2 folds a fragment only into a parent on its own side, so the pair read as one removed and one added function.

- **Round 4.** After rounds 1–3 and the symmetric ambiguity pass, each side's still-open rows are grouped by parent stem: a plain function's pre-rename name, a fragment's stem. Clones never group. A base group and a target group of the same (stem, kind) pair when:
  - at least one side lacks the plain parent;
  - neither side holds more than one plain function with that stem, counted over the whole side.
- **The pair.**
  - Each side is merged as "parent with fragments". Its size is the members' sum, and an Unknown member makes it Unknown.
  - The row's pairing is `withFragments`. It counts under "with fragments", not under "paired by name".
  - A parent set against a fragment is two different symbols. Their bindings are not compared, and no localized or globalized change is recorded.
  - The row is named by the stem. `baseName` and `targetName` hold the plain function each side actually has, or `null` for a side with only fragments; those are listed in `baseFragments` and `targetFragments`.
- **The absence is recorded.**
  - `parentAbsent` is `base`, `target`, `both` or `none`: the side, or sides, holding fragments but no parent. The fact is the absence; that the parent was inlined is not claimed.
  - In the portable document, `symbolChanges[].parentAbsent` is an optional key inside diff major 2 (`04_TECH/26`: additive, with a contract test). Documents written before A1 omit it and still validate.
- **Unchanged.** A stacked rename with no parent on either side (`f.part.0` ↔ `f.part.0.lto_priv.0`) is still decided by round 3 as `renamed`. Same-side folding and the clone rule do not change.
- **On the reported pair.** `foc_board_encoder_lut_fit` is one row, 1,068 → 932 B (−136), `parentAbsent: target`. Symbols move from +18 −116 ~451 to +17 −115 ~452, and the 4 ambiguous rows do not change.

## Amendment A2 (2026-12-02): symbols defined in a debug section leave the comparison

**Status: BASELINE**, approved by the Owner on 2026-12-02 (`.ai/DECISIONS.md` G12). Implemented in batch D10a-4, authorized the same day (G13).

### Context

D11-1 (ADR-0046) asks users to build with `-g`. A GCC `-g` build with LTO carries symbols whose `st_shndx` names a `.debug_*` section. D1 does not exclude them, so they enter the comparison as `Added` rows of kind `Unknown`, most of them ambiguous ([evidence/D11-1-INLINE](../evidence/D11-1-INLINE/README.md), "Found on the way"). This undoes D1 for exactly the users D11 asks to add `-g`.

Measured with `readelf -s` and `fwsight diff --json` (D11-1 build, `d83350d`) on the D11-1 fixtures:

| Image | Symbols (object) | In a `.debug_*` section, not FILE/SECTION | What they are |
|---|---|---|---|
| `fixtures/elf/dwarf/nolto` (`-g`, no LTO) | 47 | 0 | — |
| `fixtures/elf/dwarf/partial` (`-g`, partial LTO) | 103 | 48, all in `.debug_info` | 46 unnamed `NOTYPE LOCAL`; 2 `NOTYPE WEAK` anchors, `control.c.454275d6` and `telemetry.c.e99a6a9b` |
| `fixtures/elf/lto/nolto`, `lto/partial` (no `-g`) | 39, 44 | 0 | — |

- `dwarf/nolto → dwarf/partial` today: symbols +49 −2 ~8, 48 ambiguous. The 46 unnamed rows are added and ambiguous, the 2 anchors are added. Without `-g` (`lto/nolto → lto/partial`) the same pair reads +1 −2 ~8, 2 ambiguous.
- The reporting project's `res-nog → res-g` (identical `.bin`) reads 1,597 added rows, all `Unknown`, 1,556 ambiguous (evidence README). Those two ELFs are not on the workstation that drafted and implemented A2, so how many of the 1,597 sit in a debug section is not claimed here. `fwsight diff res-nog.elf res-g.elf --json` on the reporting project's machine answers it: `symbolComparison.excluded.target.debug`.
- The problem appears with `-g` and LTO together: the `-g` build without LTO has none.

**The narrower test, and why.** "The section is not allocated" was considered first and is wrong on real builds. GNU ld keeps an *empty* output section that a linker script assigns symbols in, and writes it without `SHF_ALLOC`. On the reporting project's own builds (FalconFOC, Hollow-Gimbal, Mecco):

- `.spim` (`W`, 0 B, address `0x08400000`) holds `_spim_start` and `_spim_end`;
- `.export_exit` (`W`, 0 B) holds `_export_exit_start` and `_export_exit_end`;
- `.export_init` is empty and not allocated in one build (`inspect-board-arm`) but 24 B and allocated (`A`) in another (`build/output`), with `_export_init_start` / `_export_init_end` in it either way.

These are real linker symbols at device addresses. Under an allocation test, `_export_init_start` would be excluded on one side and compared on the other, and become a new false `Added`. The test is therefore the debug *role* of the section, which no such section has. A sweep of every ELF under `fixtures/` (25 images) finds symbols in a non-allocated section only in `dwarf/partial`, all of them in `.debug_info`.

### Decision

1. **Which symbols leave.** A symbol is **debug-section bookkeeping** when:
   - it is not already bookkeeping under D1 (mapping, FILE and SECTION keep their counters; the `.debug_info` SECTION symbol stays a `section`);
   - its section reference is a section header index (`Index(n)`, not `Undefined`, `Absolute` or `Unknown`);
   - and the same side's section with header index `n` has role `Debug`. The role is what the ELF reader already stores: a name starting `.debug` or `.zdebug`, or a section the parser classifies as debug.

   Nothing else is read: not the name, the kind, the binding, the size or the address. A section index that the side's section list does not hold leaves the symbol comparable, so nothing is guessed. A section that is merely not allocated (`.spim`, `.export_exit`) leaves its symbols comparable.
2. **The snapshot keeps them.** As in D1, the snapshot keeps every symbol (Observed). Snapshot ids, stored rows and `rawTotal` do not change. Stored builds already hold each section's header index and role and each symbol's section reference, so the rule applies to builds stored before A2 with no migration.
3. **Where they are counted.** The comparison, its rankings and its counts exclude them, as for D1. Each side reports them in a new counter, `excluded.debug`, beside `mapping`, `file` and `section`.
4. **What the user reads.** The text, Markdown, HTML and desktop "not compared" line names the fourth group when either side has one: "… N ARM mapping, N FILE, N SECTION, N in debug sections". When neither side has one, the line reads exactly as before A2, so no report of a build without `-g` changes. The total keeps its current meaning: symbols left out of the comparison.
5. **Effect** (`apps/cli/tests/inlining_cli.rs`, and from the store in `apps/desktop/src-tauri/tests/lto_compare_ipc.rs`). `dwarf/nolto → dwarf/partial` drops 48 rows and reads +1 −2 ~8, 2 ambiguous, the same as `lto/nolto → lto/partial`, with `excluded.target.debug = 48`. No golden built from an image without `-g` changes its symbol rows or counts.

### Schema: additive inside diff major 2

- `$defs/bookkeeping` gains `debug` (integer ≥ 0). It is **not** added to `required`: a diff:2 document written before A2 omits it and still validates (`04_TECH/26`: additive, with a contract test). From A2 on, the writer always emits it, `0` included, so an omitted key means "written before A2", never zero.
- The major stays 2, as with A1. `symbolsAdded / Removed / Changed / Ambiguous` and `unchanged.symbols` keep D6's meaning, "comparable symbols only"; A2 refines which symbols are comparable, as D1 did, without changing what a count counts. A consumer that read the four bookkeeping counters still reads them unchanged.
- The desktop IPC (`BookkeepingCountsDto`, generated TS) and the HTML gain the same field.

### Consequences

- **Goldens.** Every diff document gains `"debug": 0` per side. Goldens that hold a diff (`p2-diff`, the `p4-release` bundle) change bytes on purpose, and the p4 release id moves because `diff.json` is part of the bundle. Their symbol rows and counts do not change. Published bundles still verify, because the schema accepts a document without `debug`.
- **D11-1 tests.** Any D11-1 test or evidence hash that diffs `dwarf/partial` or `res-g` against another image changes with A2: its symbol counts drop and `excluded` grows. The `inlining` block does not read symbol pairing for this, and does not change.
- **Order.** The rule needs no D11-1 code, but its test needs `fixtures/elf/dwarf`, which arrived with D11-1 (`main` at `d83350d`). The slice can start from that commit.
- **Implementation (D10a-4).** Core `symbol_match::bookkeeping` reads the side's sections, so `split` needs them; `BookkeepingCounts.debug`; report text, HTML and JSON; schema and contract test; IPC DTO and the desktop line with both locales; tests: the fixture pair above, a stored-build round trip, an `Index(n)` with no section `n` staying comparable, and a non-allocated non-debug section (`.export_init`-shaped) staying comparable.

### Alternatives rejected

- **Exclude every symbol in a section without `SHF_ALLOC`.** It drops real linker boundary symbols in empty output sections (`_spim_start`, `_export_exit_end`), and turns `_export_init_start` into a false `Added` when the section is empty on one side only. The stored `alloc` flag is also not the raw bit: the reader clears it for host-metadata names, including `.ARM.exidx`.
- **Exclude unnamed or `Unknown`-kind symbols.** That is a guess from the symbol's own fields. It would hide a real unnamed symbol in `.text` and keep the named weak anchors.
- **Drop them when parsing.** The snapshot records what the ELF holds (Observed); dropping them would change snapshot ids and stored rows for no comparison benefit.
- **Count them under `section`.** `section` counts STT_SECTION entries. Mixing in another kind of symbol would change what an existing counter means.
- **A diff schema major 3.** No count or row changes meaning; one optional counter is added, the A1 precedent.

## Consequences

- The goldens that hold a diff (`p2-diff`, the `p4-release` bundle) change on purpose. The p4 release id moves because `diff.json` is part of the bundle.
- A consumer of diff JSON must read the major. The Action and its summary are this repository's only consumers and move with this change.
- DWARF inline attribution and struct layout remain D11 candidates (`.ai/DECISIONS.md` G3).

## Alternatives rejected

- **Keep major 1 and add fields:** the existing counts and rows would silently change meaning for every consumer.
- **Pair clones with their originals:** it reads as "the same function grew". It is a different function.
- **Hide partition rows:** their bytes are real. Only their source objects are unknown.
