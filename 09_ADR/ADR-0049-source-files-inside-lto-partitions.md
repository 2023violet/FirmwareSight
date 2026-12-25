---
title: "ADR-0049: Source files inside LTO partitions"
doc_id: "FS-ADR-0049"
product: "FirmwareSight"
version: "0.10.0"
status: "BASELINE"
owner: "Engineering"
last_updated: "2026-12-24"
---

# ADR-0049: Source files inside LTO partitions

## Status

**BASELINE** (2026-12-24). The Owner started step 4 of the plan in chat ("Start step 4"), read the draft, and approved it and its implementation the same day: "Implement as drafted". Each question is answered as recommended. The push is not part of it. The measurements behind the draft are in [evidence/D12-SOURCE-SPIKE](../evidence/D12-SOURCE-SPIKE/README.md), those of the implementation in [evidence/D12-SOURCE-FILES](../evidence/D12-SOURCE-FILES/README.md).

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

## Questions for the Owner (all answered as recommended)

1. **By origin, or by function?** Recommended: **by origin** only. The "Inlining (DWARF)" block already shows where code ended up. Two columns that differ by 10 KB for one file would need explaining every time.
2. **Code from a header: the including file, or the header?** Recommended: **the including file**, so the figures compare with a build without LTO. Headers hold 4–7 % of the code in the measured images.
3. **LTO partitions only, or the whole image?** Recommended: **partitions only**. For everything else the MAP already gives an observed answer, and a second table over the same bytes could differ from it.

## Implementation clarifications (2026-12-24)

1. **How much of a common directory may be removed.** D4 removes the longest directory all files share. On its own that could keep a person's name: files under `C:/Users/ann` and `C:/sdk` share only `C:/`. So an absolute path keeps directories only when the shared one lies at least two levels below its root, the depth ADR-0033 D2 uses. Otherwise every absolute name is cut to its file name.
   - Homes can lie deeper: `/mnt/c/Users`, `/var/home`, a network share. If any name would still show the directory below a `Users`, `home` or `Documents and Settings` that lies at most two levels below the root, all absolute names are cut to file names.
   - ADR-0033 also asks that the shared directory hold an object itself. That does not fit sources: a project's root usually holds none.
   - What stays visible is the part of the tree in which the files differ. If a team keeps its sources under `/data/work/ann` and `/data/work/bob`, those two names are such a part, and nothing in a path says that they are people.
2. **Different files can end up with one name.** After such a cut, two files called `main.c` are one row, as D4 says for equal names.
3. **The names depend on the files.** When a build gains its first file outside the shared directory, every name gets longer, and a comparison lists the files as gone and new. The object rows behave the same way (ADR-0033 D2). The sums stay right.
4. **Nothing at address 0 is claimed.** The linker leaves the DWARF of code it discarded in place, moved to address 0. On a part whose memory starts there, that code would claim live bytes. A function that starts at 0 therefore counts as discarded, with all code inlined into it: DWARF 5 states those addresses relative to the function, so they do not start at 0 themselves. A vector table written in C and compiled with LTO is "not attributed" on such a part.
5. **Overlays.** A partition row that shares its addresses with another row is not split, because an address names two places there.
6. **What a variable occupies** is the size of its symbol: DWARF states its address. In an image without symbols, variables are "not attributed".
7. **It is a pass of its own** over the DWARF that D11 reads, under the same limits. It runs only when the MAP lists partitions, so no other build pays for it.
8. **A side without a split** says which case it is: no partitions (the MAP lists none, or there is no MAP), or partitions that cannot be split. `analyze` prints the reason in the block when the MAP lists partitions. Without a MAP it only says so on stderr, and only when the symbols show LTO.
9. **`diff --json` lists every changed file.** The limit of 30 is for the rendered reports, which add up the rest.
10. **DWARF about other code only is no split.** When no partition byte can be assigned to a file, for example because the files were compiled without `-g` and only linked with it, the side is unavailable and says so.
11. **"Not named" instead of "not present".** D5 said that a file on one side only is "not present" on the other. A file compiled without `-g` there has bytes and no DWARF, so the outputs say "not named", which holds in both cases.
12. **More in the remainder:** data the compiler makes itself, such as C++ vtables and guard variables.
13. **`-flto-partition=none` has no partitions.** The MAP then names one object, `ccXXXXXX.lto.o`, which ADR-0043 D4 does not recognize. Such a build is treated as one without partitions, also when `-g` adds early-debug objects to its MAP.
14. **The sentence that partition bytes are not attributed to source objects stays.** It is about the MAP. The new block says where its own answer comes from.

## Implementation (one slice)

Done when:

1. On the real builds, the files and the remainder add up to the `LTO partitions` row to the byte.
2. The edited pair of the spike credits `foc_flux_id.c` with 120 of 124 B.
3. A new fixture with `-g`, partial LTO and a MAP covers inlining across files, a static variable, a header function, a merged function, and a unit named by a relative path. A second build directory gives the same names.
4. An image without `-g`, a build without a MAP, and a stored base each say why there is no split.
5. Outputs of builds without LTO partitions are byte-identical to before; the time added to `analyze` is measured.
6. `scripts/check.py`, a real-sample A/B and an independent review pass.

The random `ccXXXXXX.debug.temp.o` names that `-g` LTO links leave in the object comparison are a separate defect ([evidence](../evidence/D12-SOURCE-SPIKE/README.md), "Found on the way"). It should be fixed first, because this feature asks users for exactly those builds. *(Fixed on 2026-12-24, ADR-0043 D4.)*

## Alternatives rejected

- **By function, like `nm -l`:** see D2. It answers where the code lies, and a reader takes it for where it comes from.
- **By line table:** almost the same result, from one more section to parse, and it cannot name variables.
- **`-flto-partition=1to1`:** changes the firmware (+156 B here), the partitions are numbered and not named, and inlined code still moves.
- **The linker's symbol resolution file or `--cref`:** no static functions, no inlining, and more build flags to ask for.
- **Guessing from symbol names or from another build's MAP:** not evidence for this image.
- **Doing nothing:** possible, since one project has asked and has a workaround. But the workaround names the wrong file for code inlined across files, which is 29 % of the partition code here.
