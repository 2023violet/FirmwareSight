---
title: "ADR-0049: Source files inside LTO partitions"
doc_id: "FS-ADR-0049"
product: "FirmwareSight"
version: "0.10.0"
status: "PROPOSED"
owner: "Engineering"
last_updated: "2026-12-24"
---

# ADR-0049: Source files inside LTO partitions

## Status

**PROPOSED** (2026-12-24). The Owner started step 4 of the plan in chat ("Start step 4"): research and a draft, no code. The measurements are in [evidence/D12-SOURCE-SPIKE](../evidence/D12-SOURCE-SPIKE/README.md). Approving this ADR and authorizing its implementation are two decisions; they can be given together.

## Context

- **The object table goes blind under LTO.** The linker sees partitions, not source files, so ADR-0043 D4 folds them into one row. In a current FalconFOC image that row is 108,359 B of about 126 KB: most of the firmware has one name.
- **The reporting project worked around it by hand.** Its memory report of 2026-12-17 says that FirmwareSight does not attribute bytes inside an LTO partition to source files, so it approximated the split with `nm -l`. That approximation is the first rule below, and it gives a misleading answer: a file whose code is inlined elsewhere shows as almost nothing.
- **DWARF has the answer when the image is built with `-g`,** which changes no byte that ships ([D11-SPIKE](../evidence/D11-SPIKE/README.md)). FirmwareSight already reads the functions and inline records it needs (ADR-0046 D11-1).
- **ADR-0046 asked for a separate decision** before any source path leaves the machine (P4) and before any further DWARF fact is used ("Consequences").

## Decision

### D1. What is split

The bytes of the MAP rows that make up the `LTO partitions` row, and nothing else. Every other object row stays as the MAP states it. The split and its remainder always add up to that row, for Flash and for RAM, so the two tables cannot disagree.

It needs both a GNU ld MAP and DWARF. The class is **Derived**: the ranges are observed, the assignment is a rule.

### D2. Which file a byte belongs to

**The file it was written in, not the function it ended up in.**

- Code belongs to the compile unit that defines the innermost function it was compiled from. Code inlined from `foc_flux_id.c` into `foc_board_calibrate.c` counts for `foc_flux_id.c`.
- A variable or a constant with a DWARF location belongs to the unit that defines it.
- "File" is the compile unit, the `.c` or `.cpp` file. An inline function from a header counts for the file that includes it, as in the object table of a build without LTO.

Why this rule, measured on one source tree built with and without LTO:

| | By function (`nm -l`) | By origin (this rule) |
|---|---:|---:|
| Difference from the object table without LTO, summed over all files | 48,060 B | 8,152 B |
| 124 B added to `foc_flux_id.c`, credited to that file | 0 B | 120 B |

### D3. What it does not claim

- **The remainder is its own line,** "not attributed": padding, string literals, `switch` tables, code without DWARF. It is never spread over the files. In four real builds it is 0.2–0.3 % of the row.
- **Merged copies count once.** When GCC merges identical functions of two files, the bytes go to the file DWARF names. The other file shows nothing for them.
- **It is not what removing the file would save.** Inlining and merging would change with it.
- **A missing input is a reason, not a 0.** Without `-g`, without a MAP, or past a limit of ADR-0046 P4, the split is unavailable and says why.

### D4. Names

Source paths are absolute in DWARF. A name is joined with its `DW_AT_comp_dir`, then normalized by ADR-0033 D2: `/` separators, the longest directory common to all files that hold a partition byte removed, and anything still absolute cut to its file name. This amends ADR-0046 P4: such a name may appear in output, a path of the machine still may not. Object rows already show names of this form.

Two units that end up with the same name, one file compiled twice for example, are one row.

### D5. Comparison

- Files are compared only when both sides have a split. Otherwise the side says why and no row is listed. A base from the store has no DWARF facts (ADR-0046), so it is unavailable.
- Files are matched by name. One that exists on one side only is "not present" on the other (ADR-0033 D8).
- The rows and the change of the remainder add up to the change of the `LTO partitions` row.

### D6. Where it appears

| Output | Content |
|---|---|
| `fwsight analyze`, text | a "Source files in LTO partitions (DWARF)" block with the ten largest files; all of them with `--objects` |
| `fwsight diff`, text, Markdown and HTML | the files with the largest changes, at most 30, the rest counted |
| `fwsight diff --json` | an optional `sources` object, additive within `diff:2` |

The rows below are real figures from the `accept-power` build, cut to three files:

```text
Source files in LTO partitions (DWARF) [derived]
  Code counts for the file it was written in, also where it was inlined elsewhere.
             Flash             RAM  File
       16372 bytes         0 bytes  runtime/src/foc_runtime.c
       15296 bytes         0 bytes  firmware/at32f415/src/foc_board_calibrate.c
        6644 bytes         0 bytes  calibration/src/foc_motor_id.c
  46 more file(s): 69868 bytes Flash, 1432 bytes RAM
         179 bytes         0 bytes  not attributed
```

When neither side has partitions, nothing is printed and the JSON key is absent, so those outputs keep their bytes.

**Unchanged:** all totals, budgets, regions, the Gate, the object rows, `analysis:1`, the store (no migration), release bundles, and the desktop, whose build does not read DWARF.

### D7. Bounds and compilers

- One more fact from the DWARF pass that exists, under the same limits. No new dependency.
- Core receives ranges with a unit name, and computes the split. It walks sorted ranges, never single bytes.
- Verified for GCC with GNU ld. Clang's LTO objects are not recognized as partitions today, and armlink and IAR are out of scope until a user brings a sample.

## Questions for the Owner

1. **By origin, or by function?** Recommended: **by origin** only. The "Inlining (DWARF)" block already shows where code ended up. Two columns that differ by 10 KB for one file would need explaining every time.
2. **Code from a header: the including file, or the header?** Recommended: **the including file**, so the figures compare with a build without LTO. Headers hold 4–7 % of the code in the measured images.
3. **LTO partitions only, or the whole image?** Recommended: **partitions only**. For everything else the MAP already gives an observed answer, and a second table over the same bytes could differ from it.

## Implementation (one slice, not authorized)

Done when:

1. On the real builds, the files and the remainder add up to the `LTO partitions` row to the byte.
2. The edited pair of the spike credits `foc_flux_id.c` with 120 of 124 B.
3. A new fixture with `-g`, partial LTO and a MAP covers inlining across files, a static variable, a header function, a merged function, and a unit named by a relative path. A second build directory gives the same names.
4. An image without `-g`, a build without a MAP, and a stored base each say why there is no split.
5. Outputs of builds without LTO partitions are byte-identical to before; the time added to `analyze` is measured.
6. `scripts/check.py`, a real-sample A/B and an independent review pass.

The random `ccXXXXXX.debug.temp.o` names that `-g` LTO links leave in the object comparison are a separate defect ([evidence](../evidence/D12-SOURCE-SPIKE/README.md), "Found on the way"). It should be fixed first, because this feature asks users for exactly those builds.

## Alternatives rejected

- **By function, like `nm -l`:** see D2. It answers where the code lies, and a reader takes it for where it comes from.
- **By line table:** almost the same result, from one more section to parse, and it cannot name variables.
- **`-flto-partition=1to1`:** changes the firmware (+156 B here), the partitions are numbered and not named, and inlined code still moves.
- **The linker's symbol resolution file or `--cref`:** no static functions, no inlining, and more build flags to ask for.
- **Guessing from symbol names or from another build's MAP:** not evidence for this image.
- **Doing nothing:** possible, since one project has asked and has a workaround. But the workaround names the wrong file for code inlined across files, which is 29 % of the partition code here.
