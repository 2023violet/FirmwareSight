---
title: "CLI Specification"
doc_id: "FS-TECH-008"
product: "FirmwareSight"
version: "0.5.3"
status: "BASELINE"
owner: "Project"
last_updated: "2026-12-23"
---

# CLI Specification

Binary: `fwsight`

## Commands

```bash
fwsight analyze firmware.elf
fwsight analyze firmware.elf --map firmware.map --json
fwsight diff old.elf new.elf
fwsight gate --project .
fwsight release prepare --project . --out dist/release
fwsight project doctor .
```

## Project doctor

`fwsight project doctor <DIR>` reads `<DIR>/firmwaresight.toml` and reports bounded configuration, Git workspace, and configured Release Notes observations. It is read-only and does not run a Gate, inspect or attach build artifacts, write a database record, or create a Release Bundle. A declared BIN/HEX requirement is policy only; artifact satisfaction remains unchecked until an actual build is selected and evaluated.

The command returns `0` when the config loads, including when workspace facts are Unknown or the config has warnings; those facts are observations, not Gate dispositions. Missing, malformed, unreadable, or unsupported-major config returns the existing usage/config code `2` with a safe diagnostic. A missing `<DIR>` follows clap's usage error and does not guess a directory. Example: `fwsight project doctor .` from a project root.

This preflight is not a release verdict. Use `fwsight gate --project <DIR> --artifact <FILE>` to evaluate policy for a selected build; Gate semantics remain defined by `04_TECH/27_GATE_STATE_SEMANTICS.md`.

## Output rules

默认 human-readable。
`--json` 输出稳定 schema。

stdout：
- 正常结果。

stderr：
- diagnostics/progress/errors。

## Visual report exports (NEXT-44)

`analyze` and `diff` can write an independent visual summary in SVG, PNG, or a self-contained print-ready
HTML report. These files are rendered from the same report projection used for the chart; they do not alter
the JSON contract or the human-readable stdout result.

```bash
fwsight analyze firmware.elf --svg out/analyze.svg --png out/analyze.png --report-html out/analyze.html
fwsight diff old.elf new.elf --svg out/compare.svg --png out/compare.png --report-html out/compare.html
```

- `--svg <FILE>` and `--png <FILE>` create standalone image files; these are real SVG and PNG documents,
  not renamed HTML.
- `--report-html <FILE>` creates the visual report intended for offline viewing and browser print-to-PDF.
  It is not native PDF export.
- `diff --html <FILE>` remains the existing detailed Diff HTML export with its prior output and overwrite
  behavior. It is distinct from `diff --report-html <FILE>`.
- New visual export paths are created without replacing existing files. A rendering or write failure exits
  `6`; when `--json` is also present, stdout remains one JSON document on success or one error envelope on
  export failure. Successful formats are named on stderr without echoing the selected host paths. Without
  `--json`, stdout stays the original Analyze or Diff result.

## Object and library attribution (M2, `ADR-0033`)

```bash
fwsight analyze firmware.elf --map firmware.map --objects
fwsight diff old.elf new.elf --old-map old.map --new-map new.map
```

- `analyze --objects` appends a text table: each object file and each static library with its Flash and RAM
  charge, the number of MAP rows behind it, and the bytes no object accounts for (padding, linker stubs,
  sections without rows). An Unknown charge prints as `unknown`, never `0`. Without a GNU ld MAP that lists
  input sections, the section says `unavailable` and names the missing input.
- Input sections count whether or not their name starts with a dot (`.bss.log`, `noinit`). Builds stored by v0.10.0 or
  earlier have no rows for names without one, so a comparison from the store can show such an object as Added or
  Changed when only the reading changed. Compare the files instead; recording the build again does not add rows.
- An object with bytes in an output section whose own name has no leading dot, and that stores initial values
  (`ccmram : { ... } >CCM AT>ROM`), has Flash `unknown`: the section's load address is not read. With unknown Flash on
  both sides `diff` cannot tell that nothing changed, so it counts the object as Changed and leaves it out of the Flash
  ranking. This holds for files as well as stored builds.
- `--objects` is text only and conflicts with `--json` (usage error, exit `2`); the `analysis:1` document does
  not change shape.
- `diff` text gains an "Object / library attribution" block (counts, top Flash growth, largest additions,
  top library growth) when both sides carry rows, and one `unavailable:` line naming the side that does not.
- Object names come from a user-supplied MAP and are terminal-escaped before printing.

## CI exports (D9, `ADR-0040`)

```bash
fwsight gate --project . --artifact build/app.elf --map build/app.map --junit out/gate.xml --summary-md out/gate.md
fwsight diff base.elf app.elf --old-map base.map --new-map app.map --summary-md out/size.md
```

- `gate --junit <FILE>` writes one JUnit `<testsuite>` with one `<testcase>` per Gate rule:
  - a finding whose effective severity is BLOCK is a `<failure>`;
  - one whose effective severity is REVIEW is `<skipped>` with "needs review", or with who accepted it (ADR-0047);
  - `N/A` is `<skipped>` with "not applicable";
  - PASS passes.

  The suite has no timestamp, no host name and no path, so the same run writes the same bytes.
- `--summary-md <FILE>` (on `gate` and `diff`) writes a short Markdown block for a PR comment or `$GITHUB_STEP_SUMMARY`:
  - the Gate verdict and its non-PASS findings, or the Flash/RAM change and the five largest object movers;
  - it opens with `<!-- firmwaresight-summary -->`, so a script can update its own earlier comment.
- Both follow the export rules above:
  - an existing file is never replaced (exit `6`);
  - two exports of one run that name the same file are refused before any work;
  - stdout and `--json` are unchanged.
- **The exit code is still the verdict.** A CI job must read the exit code, never parse the JUnit or Markdown text.
- The composite GitHub Action at the repository root (`action.yml`) and the recipes in `docs/ci/` wrap these flags. The binary itself still opens no network connection.

## Recording to the local store (D8, `ADR-0042`)

```bash
fwsight analyze build/app.elf --map build/app.map --record
fwsight analyze build/app.elf --map build/app.map --record --store ./history.sqlite
```

- `analyze --record` stores the analysis in the desktop's local store, so the build appears in the desktop's History and Trends. Without `--record` the CLI writes nothing, as before. Since D10b, `diff --record` stores both builds too (see "Baseline freshness").
- The default store is the desktop's own: `<data dir>/com.firmwaresight.desktop/firmwaresight-p0.sqlite`, where `<data dir>` is `%APPDATA%` on Windows, `~/Library/Application Support` on macOS, and `$XDG_DATA_HOME` or `~/.local/share` elsewhere. `--store FILE` names another file; it needs `--record`.
- The build is filed under the desktop's local project. The same files give the same snapshot, so a build recorded twice, or by the CLI and the desktop at the same moment, is stored once.
- stdout and `--json` do not change. stderr says `diagnostics: recorded build <id> in the local store`, or that it was already recorded.
- A store that cannot be opened or written is exit `6` with the store's own `ERR-STORAGE-*` code. It is checked before stdout, so `--json` still prints one document.
- An older store is migrated, with the same pre-migration backup the desktop takes; a store written by a newer version is refused.

## LTO-aware comparison (D10a, `ADR-0043`)

- `fwsight diff --json` writes `urn:firmwaresight:schema:diff:2` (`schemaVersion: 2`). This is an incompatible change from major 1: symbol counts and rows cover comparable symbols only (no ARM mapping, FILE or SECTION entries), paired in three rounds. `symbolComparison.rawTotal` and `.excluded` reconcile the counts with major 1. ADR-0043 D6 has the field-by-field table.
- New in major 2: `symbolComparison`, `lto` (per-side evidence and the bytes that moved between functions), `symbolChanges[].pairing` / `bindingChange` / `baseName` / `targetName` / `cloneOf` / `baseFragments` / `targetFragments`, and `base.memory.regions` / `target.memory.regions` (section sum, span and gaps; `null` with a reason for a stored build).
- The text report adds a "Regions: section sum and span" block where a region has gaps, a "Link-time optimization" block when either build carries LTO evidence, and a line on bookkeeping symbols and pairing. `--summary-md` adds one note when LTO is involved.
- `fwsight analyze` prints each region's span and gaps, and a "Link-time optimization" block. `analyze --json` gains an `lto` object, omitted when there is no evidence.
- The early-debug objects GCC adds to a `-flto -g` link (`ccXXXXXX.debug.temp.o`) are not object rows, not compared, and not in `objectsOutside`. One with Flash or RAM bytes would be folded into `LTO partitions` (ADR-0043 D4).
- Bundle verification reads `diff.json` under major 1 or 2.

## Baseline freshness (D10b, `ADR-0044`)

```bash
fwsight analyze build/app.elf --record --commit <sha> [--dirty] [--config NAME] [--workspace DIR]
fwsight diff base.elf app.elf --base-commit <sha> --target-commit <sha> [--require-fresh-baseline]
fwsight diff base.elf app.elf --record [--store FILE]
```

- **The image's own provenance.** An ELF may carry a non-allocated `.fwsight.provenance` section of `key=value` lines: `commit` (required), `dirty`, `config`. `docs/ci/provenance.md` has the recipes. `analyze` prints it as one `diagnostics: provenance …` line, and every `--record` stores it.
- **`analyze --record`** may add two more sources:
  - `--commit SHA` records the build's declared commit (Declared). `--dirty` and `--config NAME` need `--commit`.
  - `--workspace DIR` records the workspace's Git HEAD (Derived).
  - All three need `--record`.
  - A commit id is a full 40- or 64-character lowercase hex id, and a prefix is a usage error (exit `2`). A configuration name is 1–64 of `A–Z a–z 0–9 . _ -`.
- **`diff --record`** stores both builds with their embedded provenance, as `analyze --record` does. `--store FILE` names the store.
- **`diff --base-commit` / `--target-commit`** print a "Baseline freshness" block, one verdict per named side: `FRESH`, `STALE`, `REVIEW`, `INCONSISTENT`, `CONFIG INDISTINGUISHABLE` or `UNKNOWN`, each with the source it rests on and its reasons. ADR-0044 D5 has the table.
  - The store is read only when `--store` or `--record` is given; otherwise the CLI touches no store. Opening an older store migrates it, with the desktop's pre-migration backup, as `--record` does.
  - `--json` adds an optional `freshness { base?, target? }` object, additive within diff major 2.
  - `--summary-md` adds one line per side.
- **`--require-fresh-baseline`** needs `--base-commit`. It exits `7` when the base is STALE, after every requested output is written. Every other verdict exits `0` with its reasons.

## Multi-image workflow (D10c-1, `ADR-0045`)

```bash
fwsight analyze --images [--project DIR] [--root DIR] [--image NAME]... [--json | --markdown FILE]
fwsight analyze --images --record [--store FILE] --commit <sha> [--dirty]
fwsight diff --images --base-root OLD [--root NEW] [--project DIR] [--image NAME]... \
    [--json] [--markdown FILE] [--summary-md FILE] \
    [--record [--store FILE]] [--base-commit <sha>] [--target-commit <sha>] [--require-fresh-baseline]
fwsight diff --images --base-from-store --base-commit <sha> [--store FILE] [--root NEW] [--project DIR] \
    [--image NAME]... [the same outputs and --record, --target-commit, --require-fresh-baseline]
```

- **The set.** `--images` runs every `[[images]]` entry of `firmwaresight.toml` (`04_TECH/08` D10c-1), in config order.
  - `--project` names the directory holding the config. The default is the current directory.
  - `--root` names the build tree the entry paths are read under. The default is the project directory.
  - `diff` reads the older side under `--base-root`, or from the store with `--base-from-store` (D10c-3, below). It requires exactly one of the two.
  - `--image NAME` (repeatable) runs only those entries.
- **One row per image, with a status:**

  | Status | Meaning |
  |---|---|
  | `ok` | Analyzed, or compared. |
  | `missing` | The ELF is not under the root. |
  | `unreadable` | The ELF is there but cannot be analyzed. A base-side failure says `base side:`. |
  | `noBaseline` (diff) | The image exists only in the new tree. |
  | `unchanged` (diff) | Both trees hold the same bytes. |
  | `configMismatch` | The image's embedded `config=` names another entry. On a `noBaseline` or `unchanged` row, the mismatch shows in `reason` and in that row's STALE freshness instead. |

  A declared MAP that is absent is reported on stderr, and that image is analyzed without it.
- **Outputs:**
  - text prints one table, then each image's own report;
  - `--json` prints one `urn:firmwaresight:schema:images:1` document (`04_TECH/26` D10c-1);
  - `--markdown` writes the same report as Markdown;
  - `diff --summary-md` writes one block under the usual `<!-- firmwaresight-summary -->` marker, with one table row and a `#### name` section per image. `analyze` has no `--summary-md`.
  - No output carries a host path: rows name images by their entry name and file name.
- **Recording:**
  - `analyze --images --record --commit SHA` records each image with a declared provenance row: the commit, `--dirty`, and the entry name as its configuration. That gives ADR-0044 its configuration key without a `--config` per image. Without `--commit`, each image is still recorded, with its embedded provenance only, and stderr says the name was not stored.
  - `diff --images --record` records both sides of every image.
  - Each image is a transaction of its own, and stderr says `diagnostics: image <name>: recorded` after each one. A store failure stops the run with exit `6`, and the images recorded before it stay recorded.
- **Freshness.** `--base-commit` and `--target-commit` assess each image with the entry name as its weakest configuration source, below the image's embedded `config=` and below the store's records.
  - Rows without a diff document (`noBaseline`, `unchanged`) carry their freshness in the row.
  - An embedded configuration that names another entry is `configMismatch`, and that side is STALE.
- **Usage errors (exit `2`), checked before any work:**
  - a config that declares no `[[images]]`, or an unknown `--image`, is `ERR-CONFIG-7004`;
  - `--images` with a positional ELF, `--map`/`--old-map`/`--new-map`, `--config`, `--workspace`, `--objects` or the visual exports is refused by clap;
  - so are `--project`, `--root`, `--base-root`, `--base-from-store` and `--image` without `--images`;
  - `--base-from-store` without `--base-commit`, or together with `--base-root`.
- **Exit code**, worst first:
  - `3` when any image is `missing`, or `unreadable` on either side;
  - else `7` under `--require-fresh-baseline` when any image's base is STALE, a `configMismatch` included;
  - else `0`.

  `noBaseline` and `unchanged` pass. D10c-2 adds `gate --images` with `5`/`4` between `3` and `7`.

### `diff --images --base-from-store` (D10c-3)

- **The base is a stored build, not a file.** For each image, the base is the build in the store (`--store`, or the desktop's own) that came from `--base-commit` by its embedded or declared record, whose configuration name is the entry's name and whose file name is the entry's. It is read from the store alone. No base tree is needed.
- **FirmwareSight never picks.** The image is not compared, and its row is `noBaseline` with the reason and the base's verdict in `freshness.base`, when:
  - the store holds several builds under that name with different bytes (`inconsistent`);
  - or it holds none under that name, but builds of the commit with that file name and no configuration name (`configIndistinguishable`). An unnamed build may be another image, so it is never taken as the base.
  - With no build of the commit at all, the row is a plain `noBaseline`.
- **A found base is assessed like any other side**: its stored records, its peers in the store, and the entry as its slot. A STALE base (a declared commit its own section contradicts, say) still exits `7` under `--require-fresh-baseline`. `inconsistent` and `configIndistinguishable` pass, as in a single `diff`.
- stderr names each stored base by its SHA-256: `diagnostics: image <name>: base from the store, SHA-256 …`.
- `--record` stores the target side only; the base is already stored.
- The builds are useful only once recorded with names: `analyze --images --record --commit SHA`.

### `gate --images` (D10c-2)

```bash
fwsight gate --images [--project DIR] [--root DIR] [--baseline-root OLD] [--image NAME]... \
    [--json] [--markdown FILE] [--junit FILE] [--summary-md FILE]
```

- **One complete Gate per image**, from the same engine and rules as `gate --artifact`.
  - Each image's policy is the project policy with the entry's own `flash_budget` / `ram_budget`, so each image has its own policy fingerprint and run id.
  - For an `ok`, `noBaseline` or `configMismatch` row, the image's document equals what `gate --artifact … [--baseline …]` prints for the same files.
- **Shared facts.** Git and the Release Notes are observed once, before the first image, and every image is given the same observation.
- **Growth:**
  - `--baseline-root` reads each image's baseline at the same relative path.
  - Without `--baseline-root`, growth is unknown for every image and follows `on_unknown`, as `gate` without `--baseline`.
  - A new image (`noBaseline`) is judged the same way.
  - An untouched image (`unchanged`, the same bytes) is judged with Core's zero growth.
  - An unreadable baseline makes the row `unreadable` with `baseline side:`.
- **Outputs:**
  - The text table adds a Verdict column, followed by each image's Gate report.
  - `--json` writes `images:1` with `verb: gate`. Every image that was read carries its `gate-results:1` document.
  - `--junit` writes one `<testsuite>` per image, named `FirmwareSight release Gate · <name>`. An image that was not judged is one test case in `<error>`.
  - `--summary-md` writes the image table, then the project-wide findings (Git, Release Notes) once, then each image's own findings that are neither PASS nor N/A.
  - `--markdown` writes one section per image.
- **Exit:** `3` when any image is `missing` or `unreadable`; else `5` when any image is BLOCK; else `4` when any is REVIEW; else `0`. `gate --images` stores nothing.
- **Usage errors (exit `2`):**
  - `--images` with `--artifact`, `--map`, `--baseline`, `--baseline-map` or `--attach`. An attachment belongs to one image's release.
  - `--root`, `--baseline-root` or `--image` without `--images`.

## Accepted growth (D12, `ADR-0047`)

`fwsight gate`, with one artifact or with `--images`, reads `firmwaresight-accepted.toml` beside `firmwaresight.toml` when it is there. The format is in `04_TECH/08_CONFIG_SPEC.md`. There is no flag.

- **What it closes.** The run's `diff.growth` REVIEW, when an entry names exactly the sides over their threshold with exactly the run's base, target and threshold. Another number is another review. UNKNOWN and BLOCK are never accepted, nor is any other rule.
- **`--images`** applies an entry only to the image it names. `gate --artifact` applies only entries without `image`.
- **Exit code.** `0` when the accepted growth was the only thing open; `4` when another review is; `5` when anything blocks. With `--images` the worst image decides, and an image not judged still exits `3`.
- **Outputs.** The finding stays REVIEW everywhere, with "accepted by … on … (declared): reason". The verdict reads `PASS after 1 accepted review`.
  - `--json` adds `extensions.acceptance`: `disposition`, `basis` and `accepted[]`. `overall_effective_severity` stays the aggregate without acceptances, so read `acceptance.disposition` when it is there, or the exit code.
  - `--junit` keeps the case `<skipped>`, names the acceptance in its message and adds the property `firmwaresight.disposition`.
  - `--summary-md` cuts `by` and `reason` to 120 characters each, as it does a finding's summary. The other outputs give them in full.
  - Every form but JSON shows control, bidirectional and zero-width characters as escapes.
  - The run id does not depend on the file's content.
- **stderr:**
  - with a file, how many entries accepted something and how many match nothing in this run;
  - with an acceptance in a workspace that is not known to be clean, a line saying that it may not be in Git;
  - for each growth review still open, the entry to complete. `by`, `date` and `reason` are empty, and an empty field is an error, so pasting it unread accepts nothing.
- **A file that cannot be read in full** exits `2` before any image is read (`ERR-CONFIG-7009`, `ERR-CONFIG-7010`).
- **`release prepare` and the desktop do not read the file.** The same build can exit `0` here and still wait for an acceptance in the Release page before a bundle.

## RAM reserved by the linker script (D12, `ADR-0048`)

- **What it needs.** A GNU ld MAP. With another linker's MAP, or none, `analyze` prints nothing about it.
- **What counts.** A section that costs runtime RAM and nothing else, that no object of the MAP and no object's symbol has bytes in, and that the MAP's `*fill*` rows cover completely. Its name is not read. The class is Derived.
- **What it is not.** Not heap or stack use, and not every reservation: space a script adds inside a section that also holds variables is not told apart, and a `(COPY)` section, which is not allocated, is in neither figure. The size includes alignment. It is a part of Runtime RAM, and no total, budget or Gate result depends on it.
- **`fwsight analyze`** prints one line under Runtime RAM: `reserved by the linker script: N bytes [derived], <sections>`. `--markdown` has it as a row of the facts. `--json` is unchanged.
- **`fwsight diff`** prints one line under Runtime RAM when either side has such a section, with both sides and the change.
  - A side with a GNU ld MAP and no such section is `none found`. A side without one is `unknown`, and the line ends with the reason. Neither gives a change.
  - `--json` adds an optional `memory.scriptReserve`, additive within diff major 2: `classification` (`derived`), `base` and `target` as `{state, bytes, sections[], reason}` with `state` one of `reserved`, `none_found`, `unknown`, and `delta`. With neither side having one, the key is absent and the document is unchanged.
  - `--markdown` adds the same row. `--summary-md`, `--html` and the visual exports are unchanged.
- **`--images`** carries it per image. A base read with `--base-from-store` has it as well; a stored build is `unknown` when it was recorded before 0.9.0, which began to keep memory regions, or when its ELF has no mapping symbols (stripped, or linked with `-Wl,-x`).

## Source files in LTO partitions (D12, `ADR-0049`)

- **What it needs.** A GNU ld MAP that lists LTO partitions (`*.ltransN.ltrans.o`), and an ELF built with `-g`. `-g` changes no byte that ships.
- **What it says.** The bytes of the `LTO partitions` row, split by compile unit. A byte belongs to the file it was written in, also where it was inlined into another file's function. An inline function from a header counts for the file that includes it. The class is Derived.
- **What it is not.** Not a second view of the whole image: objects outside the partitions keep their MAP rows. Not what removing the file would save. When GCC merges identical functions, the bytes count once, for the file DWARF names.
- **"not attributed"** is what DWARF names no file for: padding, string literals, `switch` tables, data the compiler makes itself (C++ vtables), code without DWARF. The files and this line add up to the row.
- **Names** are the units' paths below the directory all listed files share, with `/`. The directories above it never appear. When the files share too little, or a name would show a user's directory below `Users` or `home`, only file names are left.
- **`fwsight analyze`** prints a "Source files in LTO partitions (DWARF)" block with the ten largest files and the sum of the rest; `--objects` lists all. With partitions and no DWARF for them, the block gives the reason. A build with `-flto-partition=none` has no partitions, and nothing is printed. stderr adds `diagnostics: sources …` when the build shows LTO. `--json` and `--markdown` are unchanged.
- **`fwsight diff`** prints the block when either side has partitions. Files are compared only when both sides are split; otherwise the side says why and no file is listed. At most 30 changes are listed, largest first, and the rest are summed. stderr adds `diagnostics: sources old … · new …`.
  - `--json` adds an optional `sources` object, additive within diff major 2: `classification`, `source`, `base` and `target` as `{state, reason, files, unattributed, total}` with `state` one of `available`, `unavailable`, `no_partitions`; `files[]` with every changed file (`name`, `base` / `target` as `{nonvolatile, runtimeRam}` or `null` where that side names no byte for the file, `delta`); and `unchangedFiles`. With neither side having partitions, the key is absent and the document is unchanged.
  - `--markdown` and `--html` add the same table. `--summary-md` and the visual exports are unchanged.
- **`--images`** carries it per image. A base read with `--base-from-store` is `unavailable`: the store keeps no DWARF facts.

## Inline attribution (D11-1, `ADR-0046`)

- **What it needs.** An ELF built with `-g`. `-g` adds only non-allocated sections, so the `.bin` that ships is unchanged. Without DWARF, a side is "not available" with its reason, never 0.
- **`fwsight analyze`** prints an "Inlining (DWARF)" section after the report: how many function bytes are code inlined into other functions, the functions with no DWARF (not split), and the ten functions holding the most inlined code with their three largest inlined functions. stderr adds `diagnostics: inlining …`. `analyze --json` is unchanged.
- **`fwsight diff`** prints an "Inlining (DWARF)" section when either side has DWARF: for each changed function that holds inlined code on either side, its size change split into its own code and inlined code, then the bytes of each inlined function on each side. A side that is not split shows `unknown`. stderr adds `diagnostics: inlining old … · new …`.
  - `--json` adds an optional `inlining` object, additive within diff major 2: `source`, each side's `state` and `reason`, `functions[]` (`name`, `sizeDelta`, `base` / `target` as `{size, own, inlined}` or `null`, `origins[]` with `base` / `target` bytes or `null`, `omittedOrigins`) and `omittedFunctions`. With neither side carrying DWARF, the key is absent and the document is unchanged.
  - `--markdown` adds the same table. `--summary-md`, `--html` and the visual exports are unchanged.
- **`--images`.** Each image's text, Markdown and `diff:2` document carry the same section. A base read with `--base-from-store` is not split: the store keeps no DWARF facts.
- At most 20 functions and 8 inlined functions per function are listed; the rest are counted.

## Struct and union layout (D11-2, `ADR-0046`)

- **What it needs.** An ELF built with `-g`, as for inline attribution. Without DWARF, a side is "not available" with its reason.
- **`fwsight analyze`** prints a "Layout (DWARF)" section: how many struct and union types the image describes, the names defined in more than one way (not merged), the total padding, and the ten types with the most padding. stderr adds `diagnostics: layout …`. `analyze --json` is unchanged.
- **`fwsight analyze <ELF> --layout NAME`** also prints that type's members: offset, size and name, with each piece of padding where it lies. `NAME` is `struct foo`, `foo` or a typedef name. Every definition of an ambiguous name is shown. Offsets are bytes; `4:3` is bit 3 of byte 4. Text only: not with `--json` or `--images`.
- **`fwsight diff`** prints a "Layout (DWARF)" section when either side has DWARF. Types are compared only when both sides have DWARF: each changed type with its size and padding change, and its added, removed, moved and resized members; then the added and removed types. stderr adds `diagnostics: layout old … · new …`.
  - `--json` adds an optional `layout` object, additive within diff major 2: `source`, each side's `state` and `reason`, `types[]` (`name`, `change`, `sizeDelta`, `paddingDeltaBits`, `base` / `target` as `{kind, size, paddingBits, members}` or `null`, `members[]` with `change` and each side's `{offsetBits, sizeBits, bitfield}` or `null`, `omittedMembers`), `omittedTypes`, `unchangedTypes`, `ambiguous` and `omittedAmbiguous`. With neither side carrying DWARF, the key is absent and the document is unchanged.
  - `--markdown` adds the same table. `--summary-md`, `--html` and the visual exports are unchanged.
- **`--images`.** Each image's text, Markdown and `diff:2` document carry the same section. A base read with `--base-from-store` has no layout: the store keeps no DWARF facts.
- At most 30 types, 16 members per type and 20 ambiguous names are listed; the rest are counted.

## Frame sizes (D11-3, `ADR-0046`)

- **What it needs.** An ELF with `.debug_frame`, which GCC writes with `-g`. It is read whether or not the image has `.debug_info`. Without it, a side is "not available" with its reason, never 0.
- **What a frame is.** Each function's own static frame, saved registers included, as GCC's `.su` counts it. Frames are never added up: a stack depth needs the call graph, which FirmwareSight does not build.
- **`fwsight analyze`** prints a "Frames (.debug_frame)" section. It gives how many functions have a frame size and how many have none (no call frame information: unknown), then the ten largest frames. stderr adds `diagnostics: frames …`. `analyze --json` is unchanged.
- **`fwsight analyze <ELF> --frames`** also lists every function: frame, `.su` row, and notes (`frame pointer`, aliases). Largest first, unknown last. Text only: not with `--json` or `--images`.
- **`fwsight analyze <ELF> --su PATH`** checks the frames against GCC's `-fstack-usage` output.
  - `PATH` is a `.su` file or a directory searched for them. It is repeatable.
  - The section adds how many rows were compared and agree, and lists each difference. A difference is reported, not resolved.
  - It also counts rows that give the only size of a function without call frame information, rows naming no function of the image, rows not joined because two rows or two functions share the name, and rows marked `dynamic`.
  - The source path of each row is not printed. stderr adds the files, rows and malformed lines read.
  - A path that cannot be read, or a directory without a `.su` file, exits `3` (`su_unreadable`) before anything is printed. Text only: not with `--json` or `--images`.
- **`fwsight diff`** prints a "Frames (.debug_frame)" section when either side has call frame information.
  - Frames are compared only when both sides have it. The section lists each function whose frame changed with both frames and the change, then the added and removed functions with their frame. It counts the unchanged functions and those not compared, whose frame is unknown on a side or whose name two functions share.
  - Functions are matched by name, by their aliases, and by the comparison's pairing for an LTO rename. A fragment is a function of its own.
  - stderr adds `diagnostics: frames old … · new …`.
  - `--json` adds an optional `frames` object, additive within diff major 2: `source` (`debugFrame`), each side's `state` and `reason`, `functions[]` (`name`, `baseName` for a paired rename, `change`, `base`, `target`, `delta`; `null` where absent), `omittedFunctions`, `unchangedFunctions` and `notCompared`. With neither side carrying call frame information, the key is absent and the document is unchanged.
  - `--markdown` adds the same table. `--summary-md`, `--html` and the visual exports are unchanged. `diff` does not read `.su`.
- **`--images`.** Each image's text, Markdown and `diff:2` document carry the same section. A base read with `--base-from-store` has no frames: the store keeps no DWARF facts.
- At most 30 functions are listed in a comparison, and 30 `.su` differences in `analyze`; the rest are counted.

## Exit codes

- `0` success / gate pass, also when the only open review is an accepted growth (ADR-0047)
- `2` usage/config error
- `3` parse/import error
- `4` gate review (with `gate --images`: the worst image)
- `5` gate block (with `gate --images`: the worst image)
- `6` export error
- `7` stale baseline (`diff --require-fresh-baseline`, ADR-0044; per image under `--images`, ADR-0045)
- `10+` reserved

CI 不允许通过解析自然语言判断结果。

## Determinism

`--json` 不包含无必要的 wall-clock fields。
路径尽量 project-relative。

## Destructive behavior

CLI 默认不覆盖 existing bundle。
需要 `--force`，并在文档中明确。

## P3 落地（2026-09-30）：`fwsight gate`

命令面（P3 prompt §38）：

```bash
fwsight gate --project . --artifact firmware.elf
fwsight gate --project . --artifact firmware.elf --map firmware.map
fwsight gate --project . --artifact firmware.elf --baseline old.elf --baseline-map old.map
fwsight gate --project . --artifact firmware.elf --json
fwsight gate --project . --artifact firmware.elf --attach image.bin --attach boot.hex
```

- `--attach <FILE>`（C1-U4，`ADR-0030`）可重复，每个文件一次。附件的 kind 由**文件名**声明：`.bin`→`bin`，
  `.hex`→`hex`（大小写不敏感），其余一律 `unknown`；命令行没有、也不新增 `--attach-kind`，因为 §9 冻结的
  载体只有这一个 flag。FirmwareSight 不读文件内容来判定格式，`unknown` 不满足任何 `required` kind。
  读不到的文件按引擎自己的码拒绝（`ERR-BUNDLE-6115`、`6116`、`6117`），退出码 3：这是取输入失败，不是
  判定结果（4/5），也不是写出失败（6）。不带 `--attach` 的调用，stdout 文档与之前逐字节相同。
  `--attach` 的相对路径以**进程当前工作目录**为基准；基准的口径见文末 2026-10-12 澄清。
- `--artifact` 必填。没有 artifact 就没有可评的构建，而一张“全部 N/A”的表会被读成放行。
- `--project` 默认当前目录，解析到 `<project>/firmwaresight.toml`。读不到或读不懂一律 exit 2：
  FirmwareSight 不用默认值补全一份它读不全的政策。诊断码 `ERR-CONFIG-7001..7006`。
- artifact 与 baseline 在同一进程内 analyze；baseline 的增量复用 P2 的 Core diff，
  所以 Gate 扣的字节数和 Compare 显示的字节数是同一次计算。
- CLI Gate 不建库、不写记录。可复核的 GateRun 由 Desktop Release 页持久化（prompt §38）。
- exit 4 / 5 自 P3 起可达，`1` 仍不在表内。UNKNOWN 不单独定码：它的有效严重度已经进聚合
  （on_unknown 映射 review → 4，映射 block → 5）。
- `--json` 时 stdout 只有一个 gate-results 文档；map/baseline/git 诊断、config warning 与
  operation id 全部走 stderr。
- 文档里没有宿主机路径，也没有墙上时间：run id 是 `gate-<sha256>`，同一输入两次运行字节相同。

## P4 落地（2026-10-01）：`fwsight release prepare`

命令面（P4 prompt §33）：

```bash
fwsight release prepare --project . --artifact firmware.elf --out dist/release
fwsight release prepare --project . --artifact firmware.elf --map firmware.map --out dist/release
fwsight release prepare --project . --artifact firmware.elf --baseline old.elf --baseline-map old.map --out dist/release
fwsight release prepare --project . --artifact firmware.elf --out dist/release --force --json
fwsight release prepare --project . --artifact firmware.elf --out dist/release --attach image.bin --attach boot.hex
```

- `--attach <FILE>`（C1-U4）与 `gate` 同一个 flag、同一条声明规则、同一处观测函数
  （`observe_attachment`）：preview 与 publish 各自重新观测一次，所以一个人授权的字节和写出的字节是同一份，
  文件在两次之间变了就拒绝写。这里的拒绝走 §34 既有的 exit 6，并保留引擎自己的码（`6115`…`6118`）；
  两个名字折叠成同一个 bundle 内叶名时是 `ERR-BUNDLE-6109`，说的是选择本身，不是一份没人写过的清单。
  **2026-10-12（`B2-U1R1`）澄清**：上面那句「同一处观测函数」讲的是读数代码只有一份，**不是**说两个动词共用一个
  相对路径基准。`release prepare --attach` 的相对路径以 `--project` 指向的项目根为基准，`gate --attach` 的相对
  路径以进程当前工作目录为基准；同一个相对写法因此可能指向两个不同文件，这是 `N01-F01` 实测到的现状，本轮按
  Owner 的决定保持不变（统一任何一边都是可观察的 CLI 行为变化，需要新的 Owner 决策）。要避开这处歧义就写绝对
  路径——绝对路径两个动词都原样使用，只有基准会不同这一点不适用于它。

- 原 spec 示例 `release prepare --project . --out dist/release` 不指定 artifact：`firmwaresight.toml`
  描述的是政策，不是"哪一次构建在发布"。P4 用显式 `--artifact` 补全这处欠定，属于实现澄清，
  不是新增产品动词（prompt §33）。`release` 命令族仍只有 `prepare` 一个动词。
- `--artifact`、`--out` 必填；`--project` 默认当前目录。缺任一项都是 exit 2，不写任何目录。
- Gate 由 bundle 引擎用 P3 的同一套逻辑重算（`build_context` + `evaluate`），CLI 不实现第二套判定；
  §8 的"只有 PASS 才能打包"在 Core 里只有一处表述，引擎与 release model 调用同一函数。
- CLI 没有 Review 历史，也不交互式接受 Review：聚合为 REVIEW → exit 4，BLOCK → exit 5，
  两者都不写 bundle（prompt §33）。接受 Review 仍是 Desktop Release 页的审计动作。
- exit 码（§34）：`0` bundle 写成；`2` usage/config/版本解析失败；`3` artifact/MAP 解析导入失败；
  `4` Gate REVIEW；`5` Gate BLOCK；`6` bundle/source/destination/自校验失败。仍不定义 `1`。
- `--json` 成功时 stdout 只有一个文档，且与 bundle 内 `release-manifest.json` 字节相同；
  失败时 stdout 只有一个 error envelope（`ERR-BUNDLE-61xx` 码 + remediation），诊断全部走 stderr。
  机读输出里没有宿主机路径，`SHA256SUMS`/manifest 的排除规则由 bundle 自身表达。
- `--force` 只是替换授权，且只替换可识别的 FirmwareSight bundle（§30/§31/§32）；
  陌生目录即使带 `--force` 也拒绝（`ERR-BUNDLE-6107`），不删除任何用户数据。
- 发布走 sibling 暂存目录：写 payload → 逐项校验 → `SHA256SUMS` → 最后写 manifest → rename 到位，
  替换成功才丢弃旧 bundle；失败不留半份 bundle，也不覆盖别人的目录。
- CLI release 不建库、不写 release record（没有可绑定的 stored run）；可复核的发布记录由 Desktop 持久化。

## 澄清（2026-10-12，`B2-U1R1`）：`--attach` 的相对基准是两个，不是一个

这一节只说明两个动词**现在**各自的基准，以及一处拒绝的措辞换了机制但没换码。它不改变退出码、内层错误码、
Gate identity 或 bundle 字节，也不统一任何一边的解析规则。

| 动词 | 相对路径的基准 | 绝对路径 | 拒绝时的退出码 | 内层码 |
| --- | --- | --- | --- | --- |
| `fwsight gate --attach <FILE>` | 进程当前工作目录 | 原样使用 | 3 | `6115` / `6116` / `6117` |
| `fwsight release prepare --attach <FILE>` | `--project` 指向的项目根 | 原样使用 | 6 | `6115`…`6118` / `6109` |

- 「同一处观测函数」是读数代码只有一份 `observe_attachment`，不是解析入口只有一个：`gate` 直接把调用方给的
  路径交给它，`release prepare` 先经 `resolve_selection` 把相对路径放到项目根上。两条路最终都走同一次
  `stat` + 同一次流式 SHA-256，这就是 §3 里 F01 记录的两个基准并存的原因。
- 两个基准都被测试钉住（`gate_cli.rs` 的 `a_relative_attach_reaches_the_current_directory_and_not_the_project_root`
  与 `release_cli.rs` 的 `a_relative_attach_is_read_against_the_project_directory_and_not_the_current_one`），
  诊断行各自说明自己从哪个目录读起，且都不打印宿主绝对路径。旧行为继续存在；要用一个无歧义的写法就传绝对路径。
- 非法相对分量（`..`、相对路径里的根或盘符前缀）现在在**第一次 `stat` 之前**拒绝，理由是「这个选择放不进项目
  目录」，而不是「碰巧有个文件不存在」。码仍是 `ERR-BUNDLE-6115`，仍走 exit 6，仍不写目的目录，Gate identity
  与 Release ID 不变。旧实现把这类分量映射到项目根下一个「假定不存在」的文件名上，于是当项目里真的存在同名文件时，
  一次 `--attach ../escape.bin` 会以 exit 0 发布那份没人选过的字节（`D-N09-2`，本轮实测复现）。改动之后的输入
  划分是这样的：合法写法一个都没有变得不能用——项目内相对路径、绝对路径，以及一个真叫那个名字、由主人自己选中的
  真实文件，都照旧可用；非法写法照旧被拒，只是多拒掉一种以前**错误放行**的情形，即非法分量恰好撞上同名文件存在。
  没有新增被拒的合法输入，也没有放宽任何拒绝。
- 一处同类问题**没有**在本轮修：配置的 `release.release_notes_path` 里一个「爬出去再回来」的写法
  （如 `docs/../RELEASE_NOTES.md`）会被 `require_project_relative` 放行，却在同一个「假定不存在」的名字上落地，
  于是 Gate 把存在的笔记报成不存在（BLOCK），而那份名字被占用的文件真存在时又把它当笔记读成 PASS。它落在
  `evidence.rs` 的解析函数上，且修它会改动 Gate canonical input 里的笔记事实，属于会移动 run identity 的变更，
  按 `NEXT-10` §40 停止并上报；复现、影响与最小改法记在 `04_TECH/28` §14.4。

## 澄清（2026-10-12，`B2-U1R2`）：配置路径只有一个解析入口，拒绝不再是可读位置

上一节里「一处同类问题**没有**在本轮修」的那条已经由本轮关闭；那段文字保留原样，以下是现在的事实。

- `release.release_notes_path` 的**合法集合一个字都没动**：`require_project_relative` 自 `f1516b8` 起就接受不越过
  项目根的 `..`，也照旧拒绝对外上溢、绝对路径、盘符/冒号前缀、反斜杠、空串与归一到项目根本身的写法。改的是
  「验证」与「落地」不再是两套算法：两者都走 `config::place_project_relative` 这一次词法走步，组件栈消费 `.` 与
  `..`，所以 `docs/../RELEASE_NOTES.md` 归一化到根内的 `RELEASE_NOTES.md`，而 `docs/../../escape.md` 放不进根内。
- 放不进去时返回的是**带类型的拒绝**（`config::UnplaceableProjectPath`，只含一句固定理由，不含任何路径），
  `evidence::observe_release_notes`、Bundle 侧的 notes 复制与 `resolve_source` 都必须在 `Ok` 之后才 `stat`/读/哈希。
  旧实现在项目根下拼出一个「假定不存在」的文件名 `firmwaresight-unresolvable-path` 作为落点，于是拒绝本身成了一个
  可被占用的位置；那个名字现在在产品里没有任何特殊含义，同名文件只是普通文件。
- CLI 可见结果：非法写法的码与句子照旧是 `ERR-CONFIG-7005` 加原来那句理由，仍不写目的目录、不打印宿主目录；
  `gate` 与 `release prepare` 对合法写法的退出码、错误码、bundle 结构与 canonical input 文法都没变。被纠正的那种
  写法（`docs/../…`）观测到的字节变了，因此它的 run id 会变——这是观测事实变了，不是协议变了；合法普通路径的
  run id 前后逐字节相同，实测行与两个二进制见 `04_TECH/28` §14.5。
- **没有**做的事：本轮不引入物理包含规则。项目内的 junction / symlink / hard link 指向根外时，配置路径照旧跟随，
  `D-N11-1` 仍是 `OPEN / NOT PHYSICALLY CONTAINED`；显式选中的 Release 附件照 `04_TECH/28` §14 裁决 C 继续可用，
  绝对路径附件仍可位于项目根外，bundle 内仍不输出符号链接。
