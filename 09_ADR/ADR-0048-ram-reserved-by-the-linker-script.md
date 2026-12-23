---
title: "ADR-0048: RAM reserved by the linker script"
doc_id: "FS-ADR-0048"
product: "FirmwareSight"
version: "0.10.0"
status: "BASELINE"
owner: "Engineering"
last_updated: "2026-12-23"
---

# ADR-0048: RAM reserved by the linker script

## Status

**BASELINE** (2026-12-23). The Owner started step 3 of the plan in chat ("Start step 3"): show the memory a linker script reserves as its own line under RAM, without changing the total. The draft came first because the line is a new Derived fact and a new field in a portable document (AGENTS.md §2). The Owner then approved it and its implementation ("Implement as drafted"), which takes the recommended answer to both questions below. Implementing it showed that D1 as drafted was too weak and that one sentence of D4 was wrong; "Implementation clarifications" says what changed.

## Context

- **The RAM total mixes two things.** A GNU ld script for a small device usually ends with a section that holds nothing and only moves the address, so that the link fails when heap and stack no longer fit:

  ```text
  ._user_heap_stack
                  0x20004e7c      0x404 load address 0x0801e364
                  0x20004e80                        . = ALIGN (0x8)
   *fill*         0x20004e7c        0x4
                  0x20004e80                        . = (. + _Min_Heap_Size)
                  0x20005280                        . = (. + _Min_Stack_Size)
   *fill*         0x20004e80      0x400
  ```

  FirmwareSight counts it as runtime RAM. That is right: the script claims those bytes. But the summary gives one number, and a reader cannot see that part of it is a setting in the script and not the program's variables.

- **Real builds.** Every one that was available here and linked with GNU ld has such a section:

| Project | Runtime RAM | Reserved by the script | Share |
|---|---:|---:|---:|
| FalconFOC (AT32F415), `f084b1994542` | 21,116 B | 1,028 B | 5% |
| FalconFOC, older layout | 21,204 B | 1,024 B | 5% |
| Endo-Max handle, tiny, MinSizeRel | 5,444 B | 1,028 B | 19% |

- **The section table already lists it** as `._user_heap_stack: 0 / 1028 bytes`, but only a reader who knows what that name means can use it.
- **The MAP proves it; the name does not.** A section may have any name. What the MAP shows is that no object file put a byte in it.

## Decision

### D1. What counts

An output section is **reserved by the linker script** when all of this holds:

- the MAP was read by the GNU ld adapter;
- the footprint charges the section to runtime RAM with a known size above 0, and charges nothing for it to the nonvolatile image;
- no object row of the MAP with a size above 0 lies in that section;
- the linker's own `*fill*` rows cover the whole section (added while implementing, clarification 1).

The section's name is never read. The class is **Derived**: the sizes are observed, the conclusion is a rule applied to the MAP.

Tried as a script over 39 GNU ld MAPs (15 from this repository and 24 real builds from three projects): it finds `._user_heap_stack` in all 24 real builds and nothing else anywhere.

### D2. What it does not claim

- **Not heap or stack use.** The size is what the script sets aside. The real stack may need more or less, and the space above the section is often stack too.
- **Not the only reservation.** Space a script adds inside a section that also holds variables is not separated: the MAP shows it as fill, the same as alignment. An array in C that serves as a heap is an object's bytes.
- **Finding none is not a zero.** No line is printed then. The line never says "0 bytes reserved".
- **The size is the section's,** alignment included. That is why the same script gives 1,024 bytes in one FalconFOC build and 1,028 in another.

### D3. No total moves

Runtime RAM, the regions, the budgets, the Gate, the growth review, the run id and the object attribution all stay as they are. The line is a part of the total, never subtracted from it.

### D4. Where it appears

| Output | With a reserved section |
|---|---|
| `fwsight analyze`, text and `--markdown` | one line under Runtime RAM |
| `fwsight diff`, text and `--markdown` | one line under Runtime RAM, both sides and the change |
| `fwsight diff --json` | `memory.scriptReserve`, optional, additive within `diff:2` |
| `--images` | the same, per image |

```text
  Runtime RAM:              21116 bytes [observed]
    reserved by the linker script: 1028 bytes [derived], ._user_heap_stack
```

```text
  Runtime RAM:              14956 bytes → 21116 bytes   delta +6160 [exact]
    reserved by the linker script: 1028 bytes → 1028 bytes   delta 0 [derived]
```

- In a comparison, a side whose MAP is missing or came from another linker is `unknown`. A side with a GNU ld MAP and no such section is `none found`. Neither gives a change figure.
- When neither side has one, nothing is printed and the JSON key is absent, so every such output keeps its bytes.
- `diff --base-from-store` has it too, from what the store already keeps (clarification 2). **No migration.**

### D5. What stays out

- `analysis:1`, which a release bundle carries, so that no bundle's bytes change.
- `gate`, `--summary-md`, JUnit, the SVG/PNG/HTML exports.
- The desktop (question 1).

## Where it lives

Core has one function from the footprint, the object rows, the symbols, the fill rows and the adapter to the reserved sections. The report crate prints them. The CLI and the reports apply no rule of their own. No new dependency.

## Implementation clarifications (2026-12-23)

1. **A missing object row is not enough.** The GNU ld adapter reads an input section only when its name starts with a dot. Linking a test image showed what follows: a C array in `noinit`, and space an assembly file sets aside in `asmstack`, have no row either, and D1 as drafted would have called both reserved by the script.
   - The MAP states the opposite case itself: what a script adds with `. = . + size` is a `*fill*` row. In all 24 real builds these rows cover `._user_heap_stack` to the byte. They are now required.
   - The ELF's symbols must agree: no symbol with a size, and no mapping symbol, may belong to the section. An assembler writes a mapping symbol (`$d`) at the start of every input section with contents; a script writes none. This also catches a MAP from another build.
   - Both additions only make the rule stricter. Both sections are in the committed fixtures.
   - *(Later on 2026-12-23: the adapter reads such rows now, see ADR-0033 D1. The rule stays as strict: builds stored before lack them.)*
2. **The store keeps neither a section's charge nor the fill rows.** The draft said it kept the charges. A stored side is worked out like this:
   - Core computes the charges again from the stored sections and regions, with the same function an import uses.
   - The object rows and the symbols decide without the fill rows. Without any mapping symbol (`-Wl,-x`, a stripped image, an assembler that writes none) a stored side is `unknown`, while the files can still give a figure.
   - A build stored before the regions (migration 0009) or the object rows (0007) were kept is `unknown`, never `none found`.
3. **`unknown` also covers** a GNU ld MAP without any object row and, when nothing else is found, a section whose RAM charge is unknown or that shares its address with another. The MAP's rows are told apart by address, so in an overlay neither section can be judged. A `.tbss` right before the reservation has the same effect.
4. **Which names.** `analyze` names the sections. `diff` text gives the totals only, as D4 shows; its JSON names the sections of each side. An unknown side ends the line with its reason.
5. **Markdown.** `analyze` has it as a row of the facts table, `diff` as a row under Runtime RAM.
6. **Not found, by design.** A `(COPY)` section is not allocated, so it is neither in the RAM total nor here. A script that reuses the name of a weak C array for its reservation leaves the array's size in the ELF, and the section counts as the array's.
7. **A release bundle's `diff.json` never has the key** (D5), whether or not there is a reservation. The schema says so.

## Implementation (one slice)

Done when:

1. The real builds above print the figures in the table, and their totals are unchanged.
2. The FalconFOC pair that grew by 6,160 bytes of RAM shows a reserve that did not change.
3. A section with the same name and one object row is not reported. A section with another name and none is.
4. An armlink or IAR MAP, or no MAP, prints no line in `analyze`. In a comparison with a GNU ld side that has one, it prints `unknown`.
5. Over the comparison set, every output without a reserved section keeps its bytes. With one, only the new line and key differ.
6. The same pair gives the same line from files and from the store, or `unknown` from a store that kept too little (clarification 2).
7. The `diff:2` contract test covers the key present and absent.
8. The CLI spec, the memory model (`04_TECH/23`), the schema policy and the changelog describe it.

## Questions for the Owner (both answered as recommended)

1. **CLI only, or the desktop as well?** The project this plan comes from (FalconFOC) uses the CLI only. The desktop would need a new line on Overview and Compare in both languages, and a native check. **Recommended: CLI first**, the desktop when a user of it asks.
2. **Should Keil's `STACK` and `HEAP` count too?** With armlink they are sections of the startup object, so the rule in D1 does not find them. Recognizing them would mean trusting a name. In a real Keil bootloader project here, `--objects` already shows 1,536 of 1,648 RAM bytes under `startup_at32f415.o`. **Recommended: no.**

## Alternatives rejected

- **Matching names such as `._user_heap_stack` or `.stack`:** a guess, and wrong for a section that holds variables under that name.
- **Taking the reserve out of the RAM total:** the bytes are claimed, the region check needs them, and every stored build and budget would change meaning.
- **Reading `_Min_Heap_Size` and `_Min_Stack_Size` from the MAP to split heap from stack:** the names are one vendor's habit, and the figure would look like a measurement of use.
- **Counting every `*fill*` byte:** most of it is alignment.
