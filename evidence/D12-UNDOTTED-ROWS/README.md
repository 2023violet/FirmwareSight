# D12: object rows for input sections without a leading dot

The GNU ld adapter read an input-section row only when the section's name starts with a dot. A C array in `__attribute__((section("noinit")))` or assembly in `.section asmstack` therefore had no object row, and `--objects`, the desktop's Objects and Libraries tables and the object comparison missed those bytes. The gap was found during ADR-0048 and left alone there. ADR-0033 D1 already counts every input-section row, so this is a defect fix and needs no new ADR.

## Before and after

`fwsight analyze --objects` on `fixtures/elf/reserve/v1` (Arm GNU Toolchain 14.3.Rel1, GNU ld 2.44):

| | Before | After |
|---|---:|---:|
| `main.o`, RAM (64 bytes in `noinit`) | 133 B | 197 B |
| `stack.o`, RAM (256 bytes in `asmstack`) | 0 B | 256 B |
| Not attributed, RAM | 1,859 B | 1,539 B |

What is left is exactly the 1,539 bytes ADR-0048 reports as reserved by the script.

## How the row is told apart

GNU ld prints an input section after exactly one space, and starts everything numeric at column 16. A larger image, linked for this task with `CREATE_OBJECT_SYMBOLS`, `CONSTRUCTORS`, `FILL`, `LONG`, `EXCLUDE_FILE` and orphan sections, gave the exact lines the unit tests use.

| Line | Result |
|---|---|
| ` noinit  0x… 0x… main.o`, and a name of 14 or more characters with its numbers on the next line | read |
| `*fill*`, symbol and `PROVIDE` lines, `LONG 0x1` | as before |
| `*(.text*)`, `startup.o(.text)`, `CREATE_OBJECT_SYMBOLS`, each followed by a data statement that looks like a row's numbers | not a row |
| Missing or broken numbers, no object, other indentation (24 malformed shapes) | not a row |
| A name that contains a blank; a wrapped name that ends with `)` | not read: they cannot be told from other text |

Two things follow from reading more rows:

- **The output section may have no leading dot either** (`ccmram`, or an orphan `asmstack`). The new rows are charged to it, not to the section above it.
- **Names of other objects stay.** An object seen only in the new rows does not take part in choosing the shared directory or who gets `#2`. Otherwise one new `boot/stack.o` could rename every object, and a comparison with a stored build would show them all removed and added.

## Old and new binaries

`ad793e0` against this change, 1,547 runs: exit code, stdout, stderr and the Markdown, summary, HTML and SVG files.

| Runs | Identical | Different |
|---|---:|---:|
| `analyze` on the fixtures, with and without MAP | 156 | 3 |
| `diff` on the fixtures | 184 | 0 |
| `gate` on the fixtures | 88 | 0 |
| `analyze --objects` on 810 real builds | 810 | 0 |
| `analyze --json` on 102 of them | 102 | 0 |
| `diff` on 102 real pairs, text and JSON | 204 | 0 |

- The three differences are `analyze --objects` on the three `reserve` fixtures, and only the lines in the table above change.
- 1,030 of these outputs carry a script reserve (ADR-0048). It is the same in both binaries every time.
- The 810 real builds are the distinct GNU ld MAPs with an ELF found on this machine, from seven project folders, read only; 800 of them come from two checkouts of one project. **None of them has an input section without a leading dot**, as an independent script over all 814 MAPs confirms. They show that nothing else changes; the fix itself is shown only on images linked for this project.

## Builds stored before the fix

**A comparison can show a change that did not happen.** `reserve/v1` was recorded by the old binary into a scratch store and compared with `reserve/v2` by the new one:

| Base recorded by | Objects changed | Unchanged |
|---|---:|---:|
| the old binary | 2 (`main.o`, `stack.o`) | 0 |
| the new binary | 1 (`main.o`) | 1 |

- `stack.o` did not change. `main.o` grew, but its growth is 64 bytes too large. An object with no other row would read as Added.
- History's per-object trend steps the same way. Totals, sections, symbols, regions, the Gate and the script reserve are not affected.
- Recording the same build again changes nothing: a stored build is never rewritten (DR1).
- **The product itself does not say so.** The store keeps no mark that would tell such a build, and unreleased builds carry the same version number as v0.10.0. It is disclosed in the changelog, the CLI spec, the storage document and ADR-0033. Comparing the files instead of the stored base gives the right figures.

## Known gaps, not changed here

- **A dotted row below an output section without a leading dot** (`.bss.inccm` in `ccmram`) is still charged like the dotted output section above it, as before. Correcting it would change rows that were already there, which this task excludes. No real build here has one.
- **The load address of an output section without a leading dot** is not read, so its Flash charge is unknown. An object with a row in such a section now has an unknown Flash figure where the table used to leave the row out.


## Gate

`scripts/check.py`, its four groups run separately on Windows: rust 3/3 (1,673 tests passed, 2 ignored), frontend 6/6, deny 1/1, drift 9/9. After the drift group, only this line was written and the manifests regenerated. The comparison above was run with a release build of the final code. No independent review was made, the desktop window was not opened, and CI has not run.
