---
title: "ADR-0046: DWARF evidence after link-time optimization"
doc_id: "FS-ADR-0046"
product: "FirmwareSight"
version: "0.9.0"
status: "BASELINE"
owner: "Engineering"
last_updated: "2026-12-01"
---

# ADR-0046: DWARF evidence after link-time optimization

## Status

**BASELINE** (2026-12-02). Written from the D11 spike ([evidence/D11-SPIKE](../evidence/D11-SPIKE/README.md); `.ai/DECISIONS.md` G6 step 4, G9) and approved by the Owner (G10). The approval covers the decision: the dependency case, the bounds and the order. No slice is authorized. Each of D11-1, D11-2 and D11-3 needs its own approval, and the dependency enters `Cargo.toml` only with the first of them.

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

- DWARF is read from the same size-guarded artifact as today. Section sizes, DIE counts, nesting depth and range-list lengths get explicit limits. Exceeding one makes the facts unavailable with a warning; it never fails the import.
- The parse runs in the CLI and off the desktop's UI thread, like the rest of the analysis.
- Reports keep names and numbers only: no source paths from `DW_AT_comp_dir` or `DW_AT_decl_file` leave the machine unless a later decision says otherwise.

## Open questions for the first slice

1. Whether attribution belongs in `analysis:1` and `diff:2` as optional fields, or in a new document with its own schema.
2. Whether struct identity across builds is the name alone, or the name plus the declaring file.
3. Whether the desktop shows the three facts in the first slice that delivers them, or only after the CLI and the reports carry them.
4. Whether a second real user on another toolchain (IAR, Keil, ESP-IDF; G6) must confirm the facts before D11-2 and D11-3 widen beyond GCC.

## Consequences

- Users who build with `-g` get explanations ADR-0043 cannot give, at no cost to what ships.
- The product gains a second parser of untrusted input. It stays outside Core, behind a feature, under explicit bounds.
- Every later DWARF fact (source files, variables, line tables) would need its own decision. This ADR covers only the three facts in P3.

## Alternatives rejected

- **A hand-written DWARF reader.** Less code to audit than `gimli` at first, much more to get right. DWARF 5 forms, range lists and CFA programs are exactly where a hand-written parser of untrusted input goes wrong.
- **`addr2line` or a debugger as a subprocess.** It needs a toolchain on the user's machine, gives text to parse back, and cannot give layout.
- **`.su` alone for frame sizes.** GCC writes none for LTO code, which is the case that needs it.
- **Asking users to disable LTO.** It measures a different firmware from the one that ships.
