---
title: "ADR-0046: DWARF evidence after link-time optimization"
doc_id: "FS-ADR-0046"
product: "FirmwareSight"
version: "0.9.0"
status: "BASELINE"
owner: "Engineering"
last_updated: "2026-12-24"
---

# ADR-0046: DWARF evidence after link-time optimization

## Status

**BASELINE** (2026-12-02). Written from the D11 spike ([evidence/D11-SPIKE](../evidence/D11-SPIKE/README.md); `.ai/DECISIONS.md` G6 step 4, G9) and approved by the Owner (G10). The approval covers the decision: the dependency case, the bounds and the order. Each of D11-1, D11-2 and D11-3 needs its own approval, and the dependency enters `Cargo.toml` only with the first of them. **D11-1 (inline attribution)** was authorized on 2026-12-02 (G11); what its implementation settled is under "D11-1 clarifications" below. **D11-2 (struct and union layout)** was authorized on 2026-12-03 (G14); see "D11-2 clarifications". **D11-3 (per-function frame size)** was authorized on 2026-12-03 (G15); see "D11-3 clarifications".

## Context

- **What ADR-0043 could not explain.** A function's size under LTO mixes its own code with the code of the functions inlined into it. On the reporting project's (FalconFOC) pair, `foc_board_calibration_poll` grew by 5,416 B. ADR-0043 can only say that LTO moves bytes between functions and that attribution needs DWARF (ADR-0043 row 3; `.ai/DECISIONS.md` G3).
- **What the reporting project asked for**, in the order it gave:
  1. inline attribution;
  2. struct and union layout, and a layout diff between two builds (their work items RES-01 and MIT-01);
  3. per-function frame size, without call chains.
- **What the spike found** on a real `-g` LTO image (GCC 14.3.1, DWARF 5):
  - `-g` leaves the shipped `.bin` byte-identical;
  - all 755 inline records resolve their origin; 688 carry address ranges; outermost inline sites hold 50.1 % of all function bytes;
  - 1,292 struct and 245 union types carry a size; the one record checked in full matches `DW_AT_byte_size` exactly;
  - `.debug_frame` covers 376 of 392 functions, and equals `.su` on all 44 functions where both exist. For LTO code there is no `.su` at all;
  - one parse takes about 29 ms and 6.6 MiB of peak working set.
- **What the code says today.**
  - ADR-0010 names `gimli` as the optional DWARF parser. `04_TECH/16_ARTIFACT_ANALYSIS_PIPELINE.md` §5 says to use it only for extra evidence, and that missing or malformed DWARF is a capability warning, never a failed import.
  - `firmwaresight-artifact` already declares an empty `dwarf` feature, so that DWARF stays off the default path.
  - `object` 0.40.0, which `gimli` builds on, is already a dependency.
  - Core is headless, synchronous and dependency-free (AGENTS §4).

## Decision

### P1. The dependency, behind a feature and outside Core

The AGENTS §4 case for `gimli`:

| Question | Answer |
|---|---|
| Which user need | The three facts above. FalconFOC asked for them, and no other source carries them after LTO: the symbol table has only the final functions, the MAP has only sections, and there is no `.su` for LTO code |
| Why std and existing dependencies are not enough | `object` exposes the `.debug_*` sections as bytes, but does not decode DWARF. A hand-written DWARF 5 reader (abbreviations, forms, `.debug_rnglists`, `.debug_str_offsets`, the CFA program) would be a second parser of untrusted input, the risk ADR-0010 chose `gimli` to avoid |
| License | `MIT OR Apache-2.0`, both already on the `deny.toml` allow list |
| Maintenance | The `gimli-rs` organization, the same that maintains `object` and `addr2line`; Rust's own backtrace support depends on it. The spike used 0.31.1; 0.34.0 is current. An implementation takes the current release and goes through `cargo deny` like every other dependency |
| Binary and build impact | At most 232 KiB in a release binary (the spike reader with and without `gimli`; that figure includes the spike's own code), against a 9.54 MiB `fwsight.exe`. With `default-features = false` and `read` plus `std`, it pulls in two small crates, `fallible-iterator` and `stable_deref_trait`. Both are already in `Cargo.lock` through other dependencies, under MIT/Apache-2.0 |
| Trusted core | **No.** `gimli` goes into `firmwaresight-artifact` only, behind its existing `dwarf` feature. Core receives plain facts (address ranges, names, offsets, sizes) through types it defines itself, and never sees a `gimli` type |

Shipping binaries (CLI, desktop) would enable the feature. A build without it behaves exactly as today.

### P2. Missing or partial DWARF is a capability, never a 0

- No `.debug_info`: the three facts are **unavailable**, with one capability warning, and every other result is unchanged.
- A function whose start lies in no subprogram range (library code linked without DWARF) has **unattributed** bytes. They are not "its own code".
- An inline record without ranges left no code. It is not a 0-byte site, and it is not shown as one.
- A member whose offset or size cannot be resolved (a DWARF expression, a bitfield, a reference that cannot be followed) is **unknown**, and so is the padding of its struct.
- A function without an FDE has an unknown frame size, not 0.

### P3. The order of the slices

Each slice needs its own approval and its own ADR amendment or clarification.

1. **D11-1, inline attribution.**
   - For each function, split its bytes into "own" and "inlined from X", by the ranges of its outermost inline sites.
   - In a diff, a function's delta is split the same way, so the 5,416 B case reads as "inlined callees", not as growth of the function itself.
   - Origins are resolved by global `.debug_info` offset, across units. GCC places the origin in the early-debug units and the code in the LTO partitions.
2. **D11-2, struct and union layout, then a layout diff.**
   - Size, members (offset, size, name), padding and holes for every named struct and union.
   - Between two builds: added, removed and moved members, size change, padding change.
   - A name defined differently in two units is reported as ambiguous, not merged.
3. **D11-3, per-function frame size.**
   - The largest CFA offset of each FDE, joined to the function symbol; `.su` where present, with a mismatch reported, not resolved silently.
   - Per function only. No call graph and no worst-case stack depth: that needs control flow, which is outside FirmwareSight's boundary (`.ai/DECISIONS.md` G3).

### P4. Bounds

*(Amended by ADR-0049 D4 on 2026-12-24: a compile unit's path may appear in output once the machine's directories are cut from it. A path of the machine still may not.)*

- DWARF is read from the same size-guarded artifact as today. Section sizes, DIE counts, nesting depth and range-list lengths get explicit limits. Exceeding one makes the facts unavailable with a warning; it never fails the import.
- The parse runs in the CLI and off the desktop's UI thread, like the rest of the analysis.
- Reports keep names and numbers only: no source paths from `DW_AT_comp_dir` or `DW_AT_decl_file` leave the machine unless a later decision says otherwise.

## Open questions for the first slice

1. Whether attribution belongs in `analysis:1` and `diff:2` as optional fields, or in a new document with its own schema.
2. Whether struct identity across builds is the name alone, or the name plus the declaring file.
3. Whether the desktop shows the three facts in the first slice that delivers them, or only after the CLI and the reports carry them.
4. Whether a second real user on another toolchain (IAR, Keil, ESP-IDF; G6) must confirm the facts before D11-2 and D11-3 widen beyond GCC.

## D11-1 clarifications

What the implementation of inline attribution settled, against P1–P4 and the open questions. *(D11-1)*

- **Open question 1, where the facts go.** `diff:2` gains an optional `inlining` object, additive within major 2, with a contract test (`04_TECH/26`). It is present only when at least one side has DWARF, so a comparison of two builds without `-g` writes exactly the document it wrote before. `analysis:1` is unchanged in this slice. `fwsight analyze` prints an "Inlining (DWARF)" text section and one `diagnostics: inlining …` line.
- **Open question 3, the desktop.** The CLI and the reports first. The desktop does not show the split in D11-1, and its build does not enable the feature.
- **Where the evidence lives.** The pipeline's `Analysis` carries the inline records next to the snapshot, not inside it: snapshot ids do not change, and the store keeps no DWARF facts. A base read from the store (ADR-0045 D8) is therefore unavailable, with the reason "a stored build keeps no DWARF facts".
- **What is counted.**
  - Only outermost inline sites inside a concrete function (one with code). A nested site is already inside its outermost one, so no byte is counted twice. A site inside an abstract function describes no code of this image.
  - A site counts toward a function symbol by the overlap of its ranges with the symbol's extent, with the Thumb bit cleared. A site that straddles a function and its split-off `.cold` fragment counts in each by its own bytes.
  - A function symbol whose start lies in no DWARF function is **unattributed**, counted with its bytes, never "all its own code" (P2).
  - An inline record without ranges, and one whose origin cannot be named, are counted apart. Neither is shown as a 0-byte site.
  - Only ranges inside the image's code sections count. The linker leaves the DWARF of a function it discarded pointing at address 0, which on a part whose flash starts at 0 would look like real code.
  - *(Added 2026-12-24.)* **Where code starts at address 0, a function that begins at 0 counts as discarded, with every site inlined into it.** The rule above is not enough there: the discarded function lies inside a code section, and DWARF 5 states its sites relative to that 0, so they lie at small nonzero addresses inside live code. The committed image `fixtures/elf/sources/zero` read "70 of 294 function bytes" for a true 52. ADR-0049 has the same rule (its clarification 4). The cost: DWARF does not tell a live function at 0 from a discarded one, so a live one is unattributed, not split. An image without code at address 0 reads as before.
  - Every byte is counted once. A function described by two units (LTO's early debug and its partition, say) gives the same site twice; it is read once.
  - An origin is named by its `DW_AT_name`, through `abstract_origin` and `specification`. Two different functions with one name, two `static init` in two files say, are summed under that name. Qualified names wait for a user who needs them.
  - Ranges and symbols are compared with bit 0 cleared, as Thumb requires. On an instruction set with odd addresses that could shift one byte; FirmwareSight's targets have none.
- **Comparison rows.**
  - The rows are Core's own pairing (ADR-0043): a renamed function, or a parent with its folded fragments, is split as the one row the comparison shows. An ambiguous row is left out, because which symbol it is is not known.
  - A row is listed when either side holds inlined code.
  - A name held by more than one function symbol on a side, covered by DWARF or not, is not split on that side: which symbol the row means is not known.
  - On a side that is split, an inlined function the side does not hold is a known 0. On a side that is not split, every number is `null`.
  - `sizeDelta` is the symbol row's own size change, known from the symbol table even where a side is not split.
  - At most 20 functions with 8 inlined functions each are listed, ordered by the change in inlined bytes, then the change in size, then name. The rest are counted.
- **Bounds (P4).** Each `.debug_*` section is read up to 64 MiB after decompression; at most 4,000,000 DIEs, a nesting depth of 256, 4,096 ranges per DIE and 8 `abstract_origin` / `specification` links per name. Past any of them, or on any read error, the side is unavailable with the reason. The analysis itself never fails on DWARF.
- **The dependency (P1).** `gimli` 0.34.0 with `default-features = false, features = ["read"]`. That needs neither `std` nor any other crate, so `gimli` is the only crate added to `Cargo.lock`. Rewriting the lock file also re-points some existing dependency edges to versions already locked (`windows-sys`, `syn`); no other crate is added or removed.
- **Privacy (P4).** The split carries function names and byte counts only. `DW_AT_comp_dir` and `DW_AT_decl_file` are not read into any output. The committed fixtures are built with `-ffile-prefix-map` and checked for host paths.
- **Cost.** On the reporting project's `-g` image, reading DWARF adds about 20–25 ms to `analyze` in a release build ([evidence/D11-1-INLINE](../evidence/D11-1-INLINE/README.md)).

## D11-2 clarifications

What the implementation of struct and union layout settled, against P2–P4 and the open questions. *(D11-2)*

- **Where the facts go.** As in D11-1: `diff:2` gains an optional `layout` object, additive within major 2, with a contract test. It is present only when at least one side has DWARF. `analysis:1` is unchanged. `fwsight analyze` prints a "Layout (DWARF)" text section, the ten types with the most padding, and one `diagnostics: layout …` line. `analyze --layout NAME` prints one type's members with its padding where it lies. The desktop does not show layout in D11-2.
- **Open question 2, struct identity across builds: the name alone.** The declaring file is a path, and paths do not leave the machine (P4). A name is `struct foo` or `union bar` by its tag. An anonymous type is named by the first typedef that refers to it, directly or through qualifiers (`typedef struct { … } foo_t;` is `foo_t`, and so is `typedef volatile struct { … } foo_t;`). An anonymous type no typedef names is nested in another type, which already counts its bits; it is counted and not listed.
- **One build's units.** Units repeat the types of shared headers. Copies with the same kind, size and members (name, offset, size) are one type. A name with two different definitions in one build is **ambiguous**: `analyze --layout` shows every definition, and a comparison lists the name but does not compare it (P3).
- **Bitfields are exact, not unknown.** P2 listed a bitfield among the members whose place cannot be resolved; the spike had not read them. DWARF gives a bitfield's place to the bit, and on the reporting project's image 1,933 members are bitfields, most in the vendor's register types. So offsets and sizes are kept in bits:
  - `DW_AT_data_bit_offset` (DWARF 4 and later) is the offset from the start of the type;
  - `DW_AT_bit_offset` (DWARF 2–4) counts from the most significant bit of the storage unit (`DW_AT_byte_size`, or the member type's size) at `DW_AT_data_member_location`, so the byte order decides. A committed fixture built with DWARF 4 gives the same layout as the same source built with DWARF 5.
  - Padding is reported in bits in JSON (`paddingBits`) and as bytes, or bytes and bits, in text.
- **What is still unknown, never 0 (P2).** A member location that is an expression other than one `DW_OP_plus_uconst`; a struct member without a location (a union member without one is at 0, as DWARF allows); a type that cannot be followed within 32 typedef, qualifier and array links, or that lives in a type unit; an array dimension without a count, such as a flexible array member; a size DWARF gives as an expression. Any of them makes the member unknown and the type's padding unknown. A member that reaches past its type's end also makes the padding unknown.
- **The comparison.**
  - Types are compared only when both sides have DWARF. With one side unavailable, `types` is empty and the side says why: "added" next to a side that cannot be read would be a guess. A base read from the store is unavailable, as in D11-1.
  - A type is changed when its kind or size differs, or a member is added, removed, moved or resized; members declared in another order at one offset are not a change. Within it, members are matched by name; anonymous members by their place among the anonymous members. A member is added, removed, moved (offset), resized (size), or moved and resized. A member whose type changed at the same offset and size is not reported.
  - At most 30 types with 16 members each are listed, ordered by the size change (an added or removed type by its size), then the padding change, then name. The rest are counted, and so are the unchanged types. At most 20 ambiguous names are listed.
- **What is read.** `DW_TAG_structure_type` and `DW_TAG_union_type` definitions. A C++ `DW_TAG_class_type` is sized, so a member of that type has a size, but it is not listed. Declarations are skipped, and so is a static data member, which takes no space. A C++ base class (`DW_TAG_inheritance`) is laid out as a member named `(base)`, so its bytes are never taken for padding; no committed fixture is C++, so this case is covered by the rule, not by a test.
- **Bounds (P4).** The same section, DIE and depth limits as D11-1, counted for the layout pass on its own; a type link is followed at most 32 times. The two facts are read from one load of the sections, and each fails on its own: a limit the inline pass hits leaves the layout readable, and the other way round.
- **Privacy (P4).** Type and member names, offsets and sizes only. `DW_AT_decl_file` is not read. The committed fixtures include no system header, so no toolchain path enters their DWARF, and they are checked for host paths.
- **Cost.** On the reporting project's `-g` image, the parse stage with both DWARF passes takes 18–21 ms in a release build ([evidence/D11-2-LAYOUT](../evidence/D11-2-LAYOUT/README.md)).

## D11-3 clarifications

What the implementation of per-function frame sizes settled, against P2–P4 and the open questions. *(D11-3)*

- **Where the facts go.** As in D11-1 and D11-2: `diff:2` gains an optional `frames` object, additive within major 2, with a contract test. It is present only when at least one side has call frame information. `analysis:1` is unchanged. `fwsight analyze` prints a "Frames (.debug_frame)" text section with the ten largest frames and one `diagnostics: frames …` line; `analyze --frames` lists every function. The desktop does not show frames in D11-3.
- **The source is `.debug_frame`, read without `.debug_info`.** A library built without `-g` can carry `.debug_frame` for its own code: the reporting project's build without `-g` has FDEs for libgcc and libm only. So frames are read whether `.debug_info` exists or not, and an image without `.debug_frame` is unavailable with a reason of its own. `.eh_frame` is not read. GCC for bare-metal Arm writes none, and a target that does waits for a user who needs it.
- **What a frame size is.**
  - For each FDE, the largest offset of the CFA from the register that defines it at the function's entry. Under every ABI that register is the stack pointer.
  - It is the static frame: what the prologue reserves, saved registers included, as GCC's `.su` counts it. `alloca` and variable-length arrays are not in it.
  - The CFA can move to another register: a frame pointer, as GCC sets up `r7` at `-O0` or around `alloca`. The rows on that register are not read, because GCC reserves the frame before it sets the frame pointer, so the largest stack-pointer offset is still the frame. A committed `-O0` fixture, where every function with an FDE uses `r7`, agrees with `.su` on every function the rows join. `analyze --frames` marks such a function `frame pointer`.
  - A CFA given as an expression, or an FDE without a row, makes the frame unknown.
- **FDEs and functions.**
  - An FDE joins a function by start address, with bit 0 cleared (Thumb).
  - Function symbols at one address are one function: weak aliases, typically the vendor's interrupt handlers. A non-weak symbol names it first, then the first by name.
  - A function that no FDE starts at has an unknown frame, never 0 (P2): assembly without CFI, or a library built without it.
  - An FDE at no function symbol is counted. An FDE outside every code section, left by a function the linker discarded, is counted apart, as for inlining.
  - *(Added 2026-12-24.)* **Where code starts at address 0, an FDE that starts at 0 is not used, and is counted apart.** The linker leaves a discarded function's FDE there, inside the code section. A function at 0 took the larger of the two frames: one with a frame of 0 B read 128 B. An FDE does not say whether its function was discarded, so the frame of a function at 0 is unknown, even where nothing was discarded; its `.su` row, if given, is then its only size. An image without code at address 0 reads as before.
  - Two FDEs at one start give the larger frame: two units describing one function.
- **`.su`, where present (P3).**
  - `analyze --su PATH` reads GCC's `-fstack-usage` rows. It is repeatable, and takes a file or a directory walked for `*.su` without following links.
  - Only the function name, the bytes and the qualifier are kept. The source path in front of each row stays on the machine (P4).
  - A row joins the one function carrying its name. A name two rows or two functions share (a `static` function in two files) is not joined, and is counted.
  - A joined row equal to the frame agrees. A different one is listed as a difference and never resolved: the frame shown stays the one `.debug_frame` gives.
  - A row joined to a function without call frame information gives that function's only size, and is counted. Rows GCC marks `dynamic` are counted: their frame grows at run time.
  - A line of another shape is counted as malformed and skipped.
  - A path the user names that cannot be read, or a directory without a `.su` file, stops the run with exit 3 before anything is written.
  - `diff` does not read `.su`: LTO code, the case that needs frames, has none.
- **The comparison.**
  - Frames are compared only when both sides have call frame information.
  - Functions are matched by name, by any of their alias names, and by Core's pairing for a function LTO renamed (ADR-0043). Each function is counted once.
  - A fragment (`.part.N`, `.cold`) has a frame of its own and is matched by its own name. Frames are never summed: they do not add across calls.
  - Matching does not rely on the symbol comparison's changed rows. A frame can grow while the code keeps its size and address (`sub sp, #16` becomes `sub sp, #32`), and the symbol comparison lists no row for that function.
  - A function is changed, added or removed. One whose frame is unknown on a side, or whose name two functions share, is counted as not compared.
  - At most 30 functions are listed, by the size of the change (an added or removed function by its frame), then by name. The rest are counted.
- **No stack depth.** No output adds frames up: a worst-case stack depth needs the call graph (P3; `.ai/DECISIONS.md` G3).
- **Bounds (P4).**
  - `.debug_frame`: up to 64 MiB after decompression, at most 1,000,000 FDEs, 65,536 rows per FDE and 256 MiB of CIE and FDE bytes executed in all (a CIE is run again for every FDE that names it, so a small section cannot ask for unbounded work). Past any of them, or on a read error, frames are unavailable with the reason.
  - `.su`: at most 16 MiB per file, 10,000 files, 1,000,000 rows and 32 directory levels.
- **Privacy (P4).** Function names and byte counts only. The committed fixtures are built from a copy of their sources in a scratch directory mapped to `.`, and their ELF and `.su` files are checked for machine paths.
- **Cost.** On the reporting project's `-g` image, the parse stage with all three DWARF passes takes 16–23 ms in a release build ([evidence/D11-3-FRAMES](../evidence/D11-3-FRAMES/README.md)).

## Consequences

- Users who build with `-g` get explanations ADR-0043 cannot give, at no cost to what ships.
- The product gains a second parser of untrusted input. It stays outside Core, behind a feature, under explicit bounds.
- Every later DWARF fact (source files, variables, line tables) would need its own decision. This ADR covers only the three facts in P3.

## Alternatives rejected

- **A hand-written DWARF reader.** Less code to audit than `gimli` at first, much more to get right. DWARF 5 forms, range lists and CFA programs are exactly where a hand-written parser of untrusted input goes wrong.
- **`addr2line` or a debugger as a subprocess.** It needs a toolchain on the user's machine, gives text to parse back, and cannot give layout.
- **`.su` alone for frame sizes.** GCC writes none for LTO code, which is the case that needs it.
- **Asking users to disable LTO.** It measures a different firmware from the one that ships.
