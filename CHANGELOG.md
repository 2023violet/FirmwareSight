---
title: "Baseline Changelog"
doc_id: "FS-ROOT-CHANGELOG"
product: "FirmwareSight"
version: "0.6.0"
status: "BASELINE"
owner: "Project Lead"
last_updated: "2026-09-28"
---

# Changelog

## Unreleased

- **Source files inside LTO partitions (ADR-0049).** With LTO the linker MAP names partitions, not files, so most of an image was one row, `LTO partitions`. For an ELF built with `-g` and a GNU ld MAP, `fwsight analyze` and `fwsight diff` now split that row by source file:

  ```text
  Source files in LTO partitions (DWARF) [derived]
               Flash             RAM  File
         16372 bytes         0 bytes  runtime/src/foc_runtime.c
         15296 bytes         0 bytes  firmware/at32f415/src/foc_board_calibrate.c
  ```

  - **A byte counts for the file it was written in,** also where it was inlined into another file's function. Code from a header counts for the file that includes it.
  - The files and a "not attributed" line add up to the partition row. The figures are not what removing a file would save.
  - `analyze` lists the ten largest files, and all of them with `--objects`. `diff` lists the 30 largest changes in text, `--markdown` and `--html`.
  - `diff --json` has them all as `sources`, optional within `diff:2`. `--images` has it too. A base from the store keeps no DWARF facts and says so. The desktop, `analyze --json` and `--summary-md` do not have it.
  - No total, budget, object row or Gate result changes. Without LTO partitions, every output keeps its bytes.
- **Temporary debug objects of a `-g` LTO build are no longer listed as objects (ADR-0043 D4).** With `-flto` and `-g`, GCC adds one object per LTO source file, named at random on every link (`cctZjkaR.debug.temp.o`) and holding only debug information. Two builds of nearly the same source therefore read as `47 added, 47 removed` objects, `--objects` and the desktop's Objects table listed the files at 0 bytes, and the LTO evidence counted them as objects outside LTO.
  - They are now left out of the object rows, the comparison and that count, in every output. If one ever has Flash or RAM bytes, they are counted in `LTO partitions`.
  - Builds stored earlier are read the same way. Nothing needs to be recorded again.
  - No total changes. A build without such files keeps every output byte for byte.
- **History's Trends show LTO partitions as one object (ADR-0043 D4).** The list of objects that moved most named each partition by its random file name (`ccL9iARx.ltrans0.ltrans.o`), so every LTO build added an object that was gone in the next one and pushed real movers off the list. The partitions are now one `LTO partitions` line, for builds stored earlier too. Histories without LTO do not change.
- **Code the linker discarded no longer counts as inlined where code starts at address 0 (ADR-0046).** `--gc-sections` leaves the DWARF of a discarded function in the image, moved to address 0. On a part whose code starts there, the "Inlining (DWARF)" figures of `fwsight analyze` and `fwsight diff` credited the code inlined into that function to live functions. A test image read 70 of 294 function bytes for a true 52.
  - A function that begins at address 0 now counts as discarded. A live one there cannot be told apart, so it is listed as not split.
  - **Frame sizes had the same fault.** A function at address 0 could show the larger stack frame of a discarded one. Entries at address 0 are now counted apart and not used, so the frame of a function there is unknown.
  - An image without code at address 0 keeps every byte of its output.
- **Objects in sections without a leading dot are attributed (ADR-0033).** With a GNU ld MAP, a C array in `__attribute__((section("noinit")))` or assembly in `.section asmstack` had no object row, so `--objects`, the desktop's Objects and Libraries tables and the object comparison missed its bytes. Totals were right and do not change.
  - **Builds stored earlier keep the gap.** Comparing one with a newly analyzed build can show such an object as Added or grown although it did not change, and its History trend steps once. Recording the build again does not repair it. Compare the files instead.
  - **An output section without a leading dot that stores initial values** (`ccmram : { ... } >CCM AT>ROM`) has an unknown Flash charge, because its load address is not read. Every object with bytes in it now shows Flash `unknown`, where the figure used to leave those bytes out. In a comparison, of files too, such an object reads as Changed even when it did not change, and is not ranked by Flash growth. Its RAM is not affected.
  - Under an output section whose name contains a blank, the charge of such rows is unknown in both budgets.
  - Only images with such section names are affected. Names of other objects stay as they were.
- **RAM the linker script reserves is a line of its own (ADR-0048).** Many GNU ld scripts end with a section that holds nothing and only checks that heap and stack still fit. It counts as runtime RAM, and the summary gave only the total. With a GNU ld MAP, `fwsight analyze` and `fwsight diff` now print how much of Runtime RAM that is:

  ```text
  Runtime RAM:              21116 bytes [observed]
    reserved by the linker script: 1028 bytes [derived], ._user_heap_stack
  ```

  - The section's name is not read: the MAP has to show that the linker only filled the section and no object put anything in it.
  - No total, budget or Gate result changes. The figure says what the script sets aside, not how much heap or stack the program uses.
  - `diff --json` has it as `memory.scriptReserve`, optional within `diff:2`. `--markdown`, `--images` and `--base-from-store` have it too. The desktop, `analyze --json` and `--summary-md` do not.
  - Without such a section, every output keeps its bytes.
- **A growth review can be accepted from the command line (ADR-0047).** When a build grows past the `[diff]` threshold, `fwsight gate` used to exit 4 whoever had looked; only the desktop could accept it. A project can now commit `firmwaresight-accepted.toml` beside `firmwaresight.toml`, naming the exact base, target and threshold, and who accepted the growth, when and why.
  - The Gate then exits 0 if nothing else is open. The finding stays REVIEW in every output, and the verdict reads `PASS after 1 accepted review`.
  - One more byte, another baseline or another threshold is a new review. UNKNOWN and BLOCK cannot be accepted.
  - On an open growth review, `gate` prints the entry to complete on stderr.
  - The desktop and `release prepare` do not read the file. Without it, `gate` judges as before; one sentence of the text report and one of the Markdown report now name it.
  - Whoever can change the file can turn a REVIEW into a pass. The [CI guide](docs/ci/README.md#accept-a-growth-review) says how to protect it.
- **The CMake provenance recipe named the wrong commit; replace it if you copied it.** The recipe in `docs/ci/provenance.md`, published with v0.10.0, read Git when CMake configured. A rebuild after a new commit or an uncommitted edit kept the old commit with `dirty=0`, so `--base-commit` could judge a stale baseline FRESH. The recipe now reads Git after every link. Rebuild images made with the earlier one.
  - All three recipes (shell, GNU make, CMake) now list untracked files and changed submodules even where a repository's settings hide them. Before, such a change could be stamped `dirty=0`.
  - The GNU make and CMake recipes leave `config` out when no name is set. An empty one made the section malformed.
  - `fwsight` itself is unchanged: it judged each section as written. The repository's tests now run the recipes as the document gives them.
- **Large links no longer slow down quadratically (PERF-01).** Two steps did work proportional to the square of the input. Neither changes any output: the old and new binaries print identical bytes on every real build and fixture tried.
  - Reading a linker MAP, in all three adapters (GNU ld, armlink, IAR): each row naming an object by an absolute path looked through one entry per such row. A synthetic GNU ld link of 8,000 functions now takes 0.1 s instead of 10 s; one of 50,000 takes 0.8 s instead of an estimated 5 minutes.
  - Comparing stack frames (`fwsight diff`, D11-3): 50,000 functions took 5 s in this step and now take 0.09 s.
- **Links with many objects no longer slow down quadratically (PERF-02).** Three steps looked up each object by scanning the objects seen so far, and the desktop's table sort rebuilt each row's key on every comparison. None of the fixes changes any output: the old and new code print identical bytes, attribution, composition trees and object comparisons on every real build and fixture tried. On a synthetic GNU ld link of 20,000 objects (half of them in 50 static libraries):
  - per-object and per-library attribution takes 0.07 s instead of 1.5 s;
  - the composition tree (Analyze's treemap and the Markdown export) takes 0.19 s instead of 0.76 s; one object holding thousands of symbols, as an LTO partition does, no longer scans the symbols already placed;
  - comparing objects and libraries between two builds takes half the time; `fwsight analyze --map` takes 0.5 s instead of 2.0 s, and `fwsight diff` with both MAPs 2.0 s instead of 5.7 s;
  - a desktop Compare or Objects table page builds each row's sort key once instead of twice per comparison.
- **A busy machine no longer turns the workspace's Git state into Unknown.** After a Git command exited, its output reader got a fixed 250 ms to hand the output back; on a loaded machine a reader scheduled later had its 41 bytes reported as "more output than the Gate reads". Every Git fact then became Unknown, the Gate asked for review, and the Release page refused to export a stored run because its context had changed (`ERR-BUNDLE-6102`). The reader now gets what is left of the command's 5 s budget, and a reader that never answers is reported as a timeout. Under a 16-process CPU load the desktop's release tests went from 13 of 28 passing to 28 of 28.
- **CI no longer compiles its two tools on every run (PERF-03).** tauri-cli and cargo-deny, pinned as before, are restored from the Actions cache, and a restored binary is used only if its own `--version` matches the pin. Compiling tauri-cli took 654 s of the Windows package job, the run's slowest, and 6 minutes on macOS and Ubuntu. The first run after this change still compiles them.
- **Damaged inputs are tested in the repository (PERF-03).** About 17,000 damaged copies of the committed ELFs, MAPs (GNU ld, armlink, IAR) and `.su` files, derived from fixed seeds, run through every reader and the whole pipeline on each `cargo test`. Each must end in a result or an error. None panics.
- **`fwsight diff` of large images uses a third less memory (PERF-04).** Two 48 MB images of 164,000 symbols each now peak at 314 MiB instead of 472 MiB, or 397 MiB instead of 571 MiB with both MAPs, and finish in 3.0 s instead of 3.4 s. The old and new binaries print identical bytes on all 251 cases tried, including every fixture and 16 real builds.
  - An analysis no longer keeps the file's bytes once it has read them.
  - `diff --json` writes its document as it goes instead of building the whole 41 MB string first.
  - Symbol pairing no longer copies three strings per symbol per round: the comparison itself takes about 0.7 s instead of 1.2 s.
- **Peak memory is measured (PERF-03).** `scripts/measure_workloads.py` reads each run's peak memory from the operating system, which P0 had left unmeasured. It also takes a real build or a pair to diff. An image is held once: a 512 MiB input peaks at 517 MiB, and one over the limit is refused at 4 MiB. A real-shaped 48 MB image with 164,000 symbols peaks at 120 MiB to analyze and 472 MiB to diff against another. The rewrite also fixes a crash of the script on a Chinese Windows, where it decoded the CLI's UTF-8 output with the console code page.
- **`serde` 1.0.230.** The lock file moves off 1.0.229 (with `serde_core` and `serde_derive`), which was yanked after v0.10.0.
- **`serde_json` 1.0.157.** The lock file moves off 1.0.151, which three advisories name that reached the advisory database after v0.10.0's CI run (RUSTSEC-2026-0649, -0650, -0659). FirmwareSight's own code uses neither of the features they name (`RawValue`, maps keyed by `bool`); Tauri depends on `serde_json` too, and the gate refuses any locked version with an advisory.
- **`tao` 0.37.2.** The lock file moves off 0.37.1, the desktop's window library, for RUSTSEC-2026-0717: on Linux without a reachable X display it used a null pointer.

## 0.10.0 — 2026-12-03 (public release)

[GitHub release v0.10.0](https://github.com/2023violet/FirmwareSight/releases/tag/v0.10.0). 0.10.0 is built from the first real user's report: comparisons of GCC builds with link-time optimization, the freshness of a baseline, several images per commit, and three facts read from DWARF (inlining, struct layout, stack frames). The desktop store moves to schema 10.

- **How large each function's stack frame is, and what changed between two builds (ADR-0046, D11-3).** For an ELF with `.debug_frame` (GCC writes it with `-g`), FirmwareSight now reads each function's static frame from the call frame information. That frame is what its prologue reserves, saved registers included. This works for LTO code too, where GCC writes no `.su`.
  - `fwsight analyze` lists the ten largest frames; `--frames` lists every function. On the first user's image, 378 of 400 functions have a frame size, and `foc_runtime_init` is the largest at 1,216 B.
  - `fwsight analyze --su PATH` checks the frames against GCC's `.su` files. A difference is reported, never resolved. On the first user's image, all 44 rows that name a function with a frame agree.
  - `fwsight diff` lists the functions whose frame grew or shrank, and the added and removed functions with their frame. A frame that grows while the code keeps its size is still found.
  - A function without call frame information (assembly, or a library built without it) has an unknown frame, never 0. Frames are never added up into a stack depth: that needs the call graph. A base read from the store has no frames.
  - The diff JSON gains an optional `frames` object within major 2, present only when a side has call frame information. `--markdown` carries the same table. The analysis JSON and the desktop are unchanged.

- **Struct and union layout, and what changed between two builds (ADR-0046, D11-2).** For an ELF built with `-g`, FirmwareSight now reads every struct and union from DWARF: its size, each member's offset and size, and the padding between and after them. Bitfields are placed to the bit, from DWARF 4 and DWARF 5 alike.
  - `fwsight analyze` lists the types with the most padding; `--layout NAME` prints one type's members with the padding where it lies. On the first user's image, `struct foc_board_calibration` is 6,784 B with 108 members and 43 B of padding.
  - `fwsight diff` compares two `-g` builds: types added and removed, and in a changed type its size and padding change and its added, removed, moved and resized members.
  - A side without DWARF says so with its reason, and nothing is compared against it. A padding that cannot be worked out is unknown, never 0. A name two files define differently is reported as ambiguous, not merged. A base read from the store has no layout.
  - The diff JSON gains an optional `layout` object within major 2, present only when a side has DWARF. `--markdown` carries the same table. The analysis JSON and the desktop are unchanged.

- **A `-g` build no longer floods the symbol comparison (ADR-0043 A2, D10a-4).** With `-g` and LTO, GCC defines symbols in `.debug_info`: unnamed labels and one weak `<file>.c.<hash>` anchor per unit. They were compared as added `Unknown` symbols, most of them ambiguous. Between the first user's builds with and without `-g` (identical `.bin`), the diff listed 1,597 added `Unknown` rows. On the repository's `-g` fixtures, all 48 such rows leave.
  - They now leave the symbol comparison, like ARM mapping, FILE and SECTION symbols, and are counted per side as `symbolComparison.excluded.{base,target}.debug`. The key is optional within diff major 2 and always written from now on.
  - The rule reads only the section's debug role. A section GNU ld wrote without `SHF_ALLOC` because it is empty (`.spim`, `.export_exit`) keeps its symbols: `_spim_start` and its like are real addresses.
  - The snapshot and the store keep every symbol, so builds stored earlier compare under the same rule.
  - The "not compared" line in text, Markdown, HTML and the desktop names the debug-section group when a side has one.

- **What inlining did to a function (ADR-0046, D11-1).** For an ELF built with `-g`, FirmwareSight now splits a function's bytes into its own code and the code inlined into it, from the DWARF inline records. `-g` leaves the shipped `.bin` unchanged.
  - `fwsight diff` splits each changed function's size change the same way. On the first user's real builds, `foc_board_calibration_poll` grew by 5,416 B with LTO, and 11,652 of its 12,772 B are inlined callees (`cal_electrical` 6,460 B, …).
  - `fwsight analyze` lists the functions holding the most inlined code.
  - A side without DWARF says so with its reason, and its numbers are unknown, never 0. A function no DWARF covers is "not split", not "all its own code". A base read from the store is not split: the store keeps no DWARF facts.
  - The diff JSON gains an optional `inlining` object within major 2, present only when a side has DWARF. `--markdown` carries the same table. The analysis JSON and the desktop are unchanged in this release.
  - DWARF is read with `gimli` (MIT OR Apache-2.0) in the artifact crate, behind the `dwarf` feature, under explicit bounds. It never fails an analysis.

- **Several images per commit (ADR-0045, D10c-1).** Declare each image once in `firmwaresight.toml` as an `[[images]]` entry (name, ELF, optional MAP), with paths relative to a build tree.
  - `fwsight analyze --images` analyzes the whole set and prints one table. `--image NAME` selects entries, and `--root DIR` reads another tree.
  - `fwsight diff --images --base-root OLD` compares every image with the same path in the older tree. Each image gets a status: ok, missing, unreadable, new (`noBaseline`), `unchanged`, or `configMismatch` when an image says it is another configuration. A missing image exits **3** and is never dropped.
  - `--json` writes one `urn:firmwaresight:schema:images:1` document that embeds each image's own `diff:2` or `analysis:1` document. `--summary-md` and `--markdown` cover the whole set.
  - `analyze --images --record --commit SHA` stores each image under its entry name, so images that share a file name stay distinguishable for the freshness check. `--require-fresh-baseline` exits **7** when any image's base is STALE.
  - `fwsight project doctor` lists the declared images. `docs/ci/multi-image.md` has the CI recipe.
  - The project config contract gains an optional `images` array within `project-config:1`. Declaring images does not change the policy fingerprint.
- **The release Gate for every image (ADR-0045, D10c-2).** `fwsight gate --images [--baseline-root OLD]` runs one complete Gate per image, each under its entry's own `flash_budget` / `ram_budget`. Git and the Release Notes are checked once and shared.
  - A new image is judged with growth unknown, an untouched one with zero growth, and an image that was not built exits **3**. Otherwise the exit code is the worst verdict, **5** or **4**.
  - `--junit` writes one test suite per image. An image that was not judged is a JUnit `<error>`.
  - `--summary-md` prints the project-wide findings once, then each image's own.
  - `--json` writes `images:1` with `verb: gate`, each row holding that image's `gate-results:1` document.
  - The GitHub Action gains `images: true`, with `root` and `baseline-root`.
- **The base from the store (ADR-0045, D10c-3).** `fwsight diff --images --base-from-store --base-commit SHA` compares each image with its stored build of that commit, found by the image's name and file name. No previous build tree is needed.
  - When the store holds two different builds under one name, or only unnamed builds, that image is not compared. Its row says why, with the INCONSISTENT or CONFIG INDISTINGUISHABLE verdict. FirmwareSight never picks a base.
  - A found base gets the usual freshness verdict, and a STALE one exits **7** under `--require-fresh-baseline`.

- **Baseline freshness (ADR-0044).** A comparison can now check that each build comes from the commit you expect.
  - An image may name its own commit, dirty state and configuration in a non-allocated `.fwsight.provenance` section. It occupies no device memory and leaves the `.bin` unchanged; `docs/ci/provenance.md` has make, CMake and objcopy recipes.
  - `analyze --record` can also record a commit declared by the build (`--commit`, `--dirty`, `--config`) and the workspace's Git HEAD (`--workspace`).
  - `diff --base-commit / --target-commit` prints FRESH, STALE, REVIEW, INCONSISTENT, CONFIG INDISTINGUISHABLE or UNKNOWN per side, with the evidence it rests on. No provenance is UNKNOWN, never fresh.
  - `--require-fresh-baseline` exits **7** for a STALE base.
  - `diff --record` stores both builds. The diff JSON gains an optional `freshness` object within major 2.
  - Store schema version 10 (migration 0010, `build_provenance`): older stores migrate with the usual backup, and builds stored earlier read as UNKNOWN.

- **A function whose parent was inlined away still pairs (ADR-0043 A1).** When one build holds `f` and the other only its split-off fragment `f.part.0`, the comparison now shows one "with fragments" row that names the side holding no parent, instead of a removed and an added function. Found on the reporting project's real builds (`foc_board_encoder_lut_fit`, 1,068 → 932 B).

- **Comparisons of GCC builds with link-time optimization (ADR-0043).** Built from the first real user report (Arm GNU Toolchain 14.3, partial LTO):
  - ARM mapping symbols (`$t`, `$d`), FILE and SECTION entries no longer enter the symbol comparison. They were most of the "ambiguous" rows: 1,616 in the reported build. The snapshot still keeps them, and the report counts them.
  - Symbols pair in three rounds: by name, kind and binding; then by name and kind when only the binding changed (reported as localized or globalized); then by the name before an LTO rename (`foo` and `foo.lto_priv.0`). A clone (`.isra`, `.constprop`) is never paired with the function it was cloned from, and fragments (`.part`, `.cold`) count with their parent.
  - GNU ld's LTO partitions (`ccXXXXXX.ltrans0.ltrans.o`) fold into one "LTO partitions" row. A build without LTO compared with one that uses it shows one group delta, not every source object removed and every partition added.
  - A build with LTO evidence says so, with the fact that a per-function delta then includes inlining.
  - Each memory region shows its span beside its section sum, so the RAM figure the linker prints (`--print-memory-usage`) and the one FirmwareSight counts can be reconciled: the difference is the alignment gaps, listed with their addresses.
- **The desktop shows the same facts (D10a-2).** Compare gains a "Link-time optimization" block (each build's evidence, what a per-function delta then means, the bytes that moved between functions), a line on bookkeeping symbols and pairing under "What moved", a Pairing column in the symbol table with renames, clones and fragments noted, and the LTO partition group with the libraries absorbed into it in the object table. Analyze's region table gains a Span column with the gaps. The HTML and Markdown comparison reports carry the same lines, and the analysis Markdown carries each region's span.
- **diff JSON is schema major 2** (`urn:firmwaresight:schema:diff:2`): symbol counts and rows follow the rules above, with new `symbolComparison`, `lto`, per-row pairing fields and per-side region spans. Release bundles written by earlier versions (`diff:1`) still verify.

## 0.9.0 — 2026-11-10 (public release)

[GitHub release v0.9.0](https://github.com/2023violet/FirmwareSight/releases/tag/v0.9.0).


- **Composition (Analyze, ADR-0039).** A treemap of where the build's bytes are: region → section → object → symbol, per budget (Flash/RAM). Click to drill in, breadcrumbs to come back, and a table listing every part with its share and evidence. The gaps are explicit (linker bytes, bytes no symbol covers), and an Unknown part is listed with its reason, never drawn as zero.
- **Where the change came from (Compare, ADR-0039).** A growth waterfall from the base total through each object's or library's change, the folded rest and the linker's own bytes, to the target total.
- **CI integration (ADR-0040).** Three pieces:
  - `fwsight gate --junit FILE` writes the Gate as a JUnit suite, one test case per rule: BLOCK fails, while REVIEW and N/A are skipped with the reason.
  - `--summary-md FILE` on `gate` and `diff` writes a short PR comment: the verdict, the Flash/RAM change and the largest object movers.
  - A composite GitHub Action at the repository root downloads the CLI and verifies its provenance attestation before running it. It writes the job summary and can keep one PR comment up to date. Recipes for GitHub Actions and GitLab, and a pre-push hook, are in `docs/ci/`.
- **Trends (History, ADR-0041).** History opens on a new Trends tab with three views:
  - Flash and RAM across the stored builds, with the pinned baseline and release records marked;
  - the headroom left in each linker region;
  - the five objects that moved most.

  A build whose total is Unknown is a gap, a partial total is labelled "at least", and a build stored before this version reads as Unknown for region usage, never as zero. Select two builds to compare them.
- **Region usage is stored (migration 0009).** Each build now keeps its per-region capacity and usage. The migration is additive with no backfill.
- **Overview after a restart.** When nothing has been analyzed yet in this session, Overview names the most recently stored build and its last stored Gate verdict, labelled as history.
- **`fwsight analyze --record` (ADR-0042).** Stores the analysis in the desktop's local store so it appears in History. It is opt-in, with `--store FILE` for another store. The desktop and the CLI store the same build only once, even when both write it at the same moment.
- **Markdown exports.** The analysis Markdown from the desktop gains a Composition section. The comparison Markdown, from the desktop and `fwsight diff --markdown`, gains the waterfall.

## 0.8.0 — 2026-10-18 (public release)

[GitHub release v0.8.0](https://github.com/2023violet/FirmwareSight/releases/tag/v0.8.0).


- **IAR Embedded Workbench for Arm (ILINK) MAP** (ADR-0038). It adds memory regions from the `place in` ranges, MAP-backed accounting, object and library attribution, and Compare. Checked on nine real open-source builds (ILINK 7.50–9.20): Flash matches IAR's totals on all of them ([evidence/D4-IAR](evidence/D4-IAR/README.md)).

## 0.7.0 — 2026-10-18 (public release)

[GitHub release v0.7.0](https://github.com/2023violet/FirmwareSight/releases/tag/v0.7.0), built from `03a6211`.

- **armlink on real Keil MDK projects** (ADR-0036 A1, [evidence/D4-REAL](evidence/D4-REAL/README.md)): compressed RW data is charged to Flash at its stored size and to RAM at its MAP size. ELF-only analysis of a compressed image reports RAM as a lower bound. Zero-size library rows no longer break storing a real Keil build in the desktop app.
- **Compare** pairs a repeated section name by role (ADR-0036 A2), so armlink's two `RW_IRAM1` sections become one Changed row.
- **Signed build provenance** for every installer and CLI archive (ADR-0037). The files are still not platform code-signed.
- IAR EWARM remains unsupported until real samples are available.

## 0.6.0 public release — 2026-10-18

[GitHub release v0.6.0](https://github.com/2023violet/FirmwareSight/releases/tag/v0.6.0), built from `3f8fa7d`: the first open-source release (Apache-2.0, ADR-0035), with the armlink MAP adapter (ADR-0036). The `0.6.0` section below is the earlier internal P0 baseline of the same version number.

## 0.6.0 — 2026-09-28

`FirmwareSight_Project_Baseline_v0.6.0` — the **P0 Technical Foundation Baseline**. Promoted by the
architect-signed *P0 Final Promotion / v0.6.0 Baseline Closure v1.0* prompt. Product scope is
inherited unchanged from v0.5.0; what is new is verified source.

### P0 Technical Foundation

- Rust workspace, toolchain pinned 1.98.1, four Phase-0 library crates: `firmwaresight-core` (zero
  dependencies), `-artifact`, `-report`, `-storage`; plus the `fwsight` CLI and a thin Tauri 2 desktop
  shell with a React 19.3 / TypeScript 6.0.3 summary screen.
- Untrusted-input intake in the order `stat -> size guard -> streaming SHA-256 -> magic detect ->
  single read -> parse`, with a 512 MiB guard measured from both sides of the boundary.
- ELF parsing with a memory-accounting model whose evidence ladder limits what a verdict may claim;
  GNU ld MAP adapter that yields a real verified region fact and refuses foreign-toolchain maps.
- Typed IPC: ts-rs bindings generated from Rust, checked for drift by regeneration plus
  `git diff --exit-code`.
- SQLite via `rusqlite + bundled`, migrations, transactional import, content-addressed dedupe.
  **Schema version 2** at promotion.
- Deterministic CLI JSON; Core/CLI/Desktop parity proven on the same fixture bytes.
- One verification gate, `python scripts/check.py`, that CI calls unchanged.

### Verification

- 104 Rust tests, 19 UI tests; local gate 14/14 default steps with 0 skipped mandatory steps, plus 3/3
  under `--only core-smoke`.
- Real ARM ELF/MAP fixtures with recorded provenance and hash-first tests, so no test needs
  `arm-none-eabi-gcc`; four malformed inputs; goldens; generated 100/256/512 MiB workloads gitignored.
- `cargo deny check licenses bans sources advisories` on cargo-deny 0.20.2 exits 0 with all four
  categories ok.
- The desktop window opened and was driven on the shipping configuration (one Windows 10 host, 100%
  scaling) — `P0_DESKTOP_SMOKE_REPORT.md`.
- **Remote CI Run #3** `36399805005` on `1cd6309a09313a0a900a83cb12e054e1a3d7c5e3`: `success`,
  **7 of 7 jobs green**.
- **Remote CI Run #4** `36402637251` on `5e58f778aad35f33188b96d0b8873401a31ccc3c`: `success`,
  **7 of 7 jobs green**. That HEAD differs from `1cd6309` by governance, audit and evidence
  documentation only.
- **Remote CI Run #5** `36416146281` on `738ae78e00e682a5f82f679ea167304a558af864`: `success`,
  **7 of 7 jobs green** — the promotion commit pushed by the owner and re-measured, so the v0.6.0
  baseline record is green on its own commit. `BASELINE.yaml` carries it as `last_remote_ci`; Run #3
  keeps its engineering role and Run #4 its review role.

### Remediation history

Promotion did not erase how the workflow got green; the failed runs stay published in
`P0_TECHNICAL_VALIDATION/P0_CI_REPORT.md`.

- **Run #1** `36360310447` on `f9b8ccb`: `failure`, two of six jobs green. Causes: Git smudged a linker
  script's line endings so a committed fixture no longer matched its recorded hash; the Ubuntu runner had
  none of the Tauri Linux prerequisites; the icon drift check compared Pillow's encoder bytes;
  `deny.toml` was unparseable by cargo-deny 0.20.2; and the macOS core smoke the CI baseline requires did
  not exist as a job.
- **Run #2** `36378384225` on `ebda52d`: `failure`, six of seven green. The remaining red job, `Generated
  output drift`, regenerates ts-rs bindings by compiling the desktop crate and had not been given the
  apt step its sibling job had — a CI provisioning duplication defect, fixed by 21 lines in the workflow.
- Each cause was reproduced with a command before being changed. No assertion was weakened, no fixture
  hash moved, no check made optional, no job relocated to dodge a missing system library.
- The authorized desktop launch found a defect no test had reached: `evidence` was keyed on `id` alone
  while `04_TECH/15` §4 declares `Build 1─N Evidence`. Migration `0002` rebuilds the table on
  `(build_id, id)`; the failing tests were written first and the upgrade was replayed against the real
  database the launch left behind.

### Governance

- `P0 = PASS`; `current_gate: G0_PASS_V0_DEFERRED_P0_PASS_G1_NOT_CLAIMED`; `active_task: NONE`.
- **V0 unchanged**: `DEFERRED / NOT YET EVIDENCE-VALIDATED`, `0 / 8` eligible external sessions
  (`0 / 4–5` Batch A). CI cannot recruit participants and no `V0_VALIDATION/**` artifact was touched.
- **G1 not claimed** — ADR-0020 requires V0 PASS + P0 PASS.
- **P1 not authorized** — it needs its own prompt, which has not been issued.
- Two RustSec advisories (`RUSTSEC-2024-0429` `glib 0.18.5` unsound, `RUSTSEC-2024-0370`
  `proc-macro-error 1.0.4` unmaintained) are **accepted as explicit P0 transitive risk with five revisit
  triggers**, not resolved and not silently suppressed; both enter through the gtk-rs `0.18` line Tauri
  `2.12.0` requires. No architecture ADR, because no architecture choice changed.
- Known gaps that survive promotion: peak RSS `NOT MEASURED`, fuzzing `NOT RUN`, one Windows host and one
  WebView in the smoke, two linker layouts, two open design-checklist findings.
- `DIRECTORY_TREE.txt` and `SHA256SUMS` are regenerated as the v0.6.0 baseline record — the integrity act
  earlier rounds declined to take on their own authority.
- This is a **project baseline promotion, not a stable release**: no GitHub Release, tag, installer,
  signing, notarization or updater metadata, and no tag convention was invented (the repository has none).
- Post-promotion consistency closure, same day: `BASELINE.yaml` carried a duplicated
  `remote_state` mapping key, a comment still awaiting the promotion sign-off, a
  `remote_rerun: RUN_3_REQUIRED_AFTER_USER_PUSH` transition field, a `last_remote_ci` on Run #4 whose
  own `read_with` named Run #3, and push/origin fields still describing `1cd6309` as the remote state.
  Those were corrected against Run #5, validated with a duplicate-key-rejecting YAML loader, and the
  manifest regenerated. No engineering conclusion moved, and no run history was rewritten.

The four entries below are the pre-promotion working-tree records. They are kept as written, including
their then-current `0.5.1` framing, and are superseded by this one.

## Pre-promotion record — P0 remote CI Run #3 green; awaiting promotion sign-off (2026-09-28)

> Superseded by the `0.6.0` entry above. Kept as written, including its then-current `0.5.1` framing.

The round-2 HEAD `1cd6309` was pushed to `origin/main` (`git push origin main`, no force) and GitHub
Actions run `36399805005` concluded **`success` — 7 of 7 jobs green**. This entry records the measured
fact and deliberately does not promote anything.

| Run #3 job | Conclusion | Evidence |
| --- | --- | --- |
| Rust (windows-latest) | success | gate green; the Linux apt step is `skipped` there by its `if: matrix.os == 'ubuntu-latest'` guard |
| Rust (ubuntu-latest) | success | 11/11 steps, prerequisites installed |
| Desktop UI (windows-latest) | success | 10/10 steps |
| Desktop UI (ubuntu-latest) | success | 10/10 steps |
| Generated output drift | success | `Install Linux prerequisites for the Tauri shell` ran (`Setting up libwebkit2gtk-4.1-dev`), then `5/5 steps passed`, with `desktop icons are current (pixel-identical to this build).` |
| Dependency policy | success | `advisories ok, bans ok, licenses ok, sources ok` |
| macOS Core Smoke | success | 7/7 steps |

- P0 moves to `CONDITIONAL_PASS`. The condition is named explicitly: the architect's promotion
  sign-off. No document in this repository writes `P0 = PASS` from the coding side.
- `baseline_version` stays `0.5.1`; `FirmwareSight_Project_Baseline_v0.6.0` is **not** generated.
  `SHA256SUMS` still differs on the same nine governance/execution documents and is not regenerated —
  regenerating it would overwrite the frozen v0.5.1 integrity record, which is not this round's to do.
- Runs #1 and #2 stay in `P0_CI_REPORT.md` as failed history. A third green run does not edit the two
  red ones into something they were not; `last_remote_ci` now points at Run #3 and the two earlier
  runs move to `previous_remote_ci` / `first_remote_ci`.
- What a green CI does not buy: G1 still requires V0 (`0 / 8` eligible external sessions — CI cannot
  recruit participants), P1 still requires its own authorization prompt, peak RSS is still
  `NOT MEASURED`, and the fuzz campaign is still `NOT RUN`.
- The next prompt is the architect's *P0 Final Promotion / v0.6.0 Baseline Closure*, and it is not
  anticipated here.

## Pre-promotion record — P0 remote CI Run #2 and its final drift closure (2026-09-28)

> Superseded by the `0.6.0` entry above. Kept as written, including its then-current `0.5.1` framing.

Authorization: *FirmwareSight P0 — Remote CI Run #2 Final Drift Closure v1.0*. Target
`LOCAL FIX COMPLETE / READY FOR REMOTE CI RUN #3`. Baseline stays `0.5.1`.

The first remediation round's HEAD `ebda52d` was pushed and ran as `36378384225`. It concluded
`failure` with **six of seven jobs green**, which closes Run #1's four causes remotely:

- `Rust (windows-latest)` and `Rust (ubuntu-latest)` both passed 5/5 steps at **104 tests**, the
  Ubuntu one compiling `firmwaresight-desktop` — the fixture text policy and the Linux prerequisites
  are therefore proven on GitHub's runners, not only on this machine.
- `Desktop UI (ubuntu-latest)` passed with `Tests 19 passed (19)`.
- `macOS Core Smoke` passed 3/3 at **87 tests**, its first execution ever.
- `Dependency policy` passed: `advisories ok, bans ok, licenses ok, sources ok`.
- `drift/desktop icons` passed on Linux printing
  `desktop icons are current (pixel-identical to this build).` — the evidence an encoder-byte
  assertion could never produce.

One job stayed red, and the cause is this repository's own omission rather than the product's: the
`drift` gate regenerates ts-rs bindings with `cargo test -p firmwaresight-desktop`, which links the
GTK stack, and only the `rust` job had been given the prerequisites. Its log reads
`Package gobject-2.0 was not found in the pkg-config search path`. Classified as a **CI job
provisioning duplication defect**.

- Fix: the already-remotely-proven apt block, copied into the `drift` job. 21 added lines in
  `.github/workflows/p0-check.yml`, and nothing else. No product source, fixture, golden, schema,
  `deny.toml`, lockfile or `scripts/check.py` change; no `continue-on-error`, skip, trigger or
  permission change; the drift job still runs all five of its steps.
- Abstracting the ten apt lines into a script was considered and rejected: two jobs need it, and a
  shell portability plus testing surface is not a smaller change.
- The desktop smoke was not repeated. Round 2 changes no runtime source, so
  `P0_DESKTOP_SMOKE_REPORT.md` is carried forward.
- `Linux provisioning itself = NOT LOCALLY EXECUTED`: this host has no Ubuntu. The evidence chain is
  the same runner family, the same package list already proven remotely and the same compile
  requirement; Run #3 gives the verdict.
- **Architect disposition recorded:** `RUSTSEC-2024-0429` and `RUSTSEC-2024-0370` are accepted as
  explicit P0 transitive risk, not silent suppression, and do not block P0 promotion, with five
  revisit triggers. No architecture ADR is required because no architecture choice changed.
- Fixed while writing this round's record: four `BASELINE.yaml` values containing `Run #1` / `Run #2`
  were being silently truncated at the `#` by YAML's inline-comment rule. They are quoted now and the
  parsed values were re-read to confirm.
- New document: `P0_TECHNICAL_VALIDATION/P0_CI_RUN_2_CLOSURE_REPORT.md`; the pack is now 22 files.
- Status as this round closed: `FAIL — REMOTE CI RUN #2`, remediation round 2 `LOCAL FIX COMPLETE`,
  `RUN #3 REQUIRED`. The entry above records what Run #3 then measured. At that point G1 was not
  claimed, V0 remained `0 / 8`, P1 was not authorized, and `v0.6.0` was not generated — the first three
  are still true, and the fourth stopped being true when this file's `0.6.0` entry was written.

## Pre-promotion record — P0 CI closure remediation (2026-09-28)

> Superseded by the `0.6.0` entry above. Kept as written, including its then-current `0.5.1` framing.

Authorization: the architect prompt *FirmwareSight P0 — CI Closure / Cross-Platform Reproducibility
Remediation v1.0*. Target `LOCAL REMEDIATION COMPLETE / READY FOR REMOTE CI RERUN`. No version is
claimed here either: the baseline stays `0.5.1`.

The P0 tree was pushed as `f9b8ccb` and GitHub Actions run `36360310447` measured it: **failure**, two
of six jobs green. That replaced the pack's own `CONDITIONAL_PASS (LOCAL)`, and it is kept as history
rather than rewritten.

- **Fixture byte identity no longer depends on the checkout.** `*.ld` had no `.gitattributes` rule, so
  `core.autocrlf=true` smudged a linker script from the recorded LF bytes to CRLF on Windows and the
  hash test compared different bytes. Fixed in the Git text policy (`*.ld text eol=lf`, and `*.map`
  given an explicit `-text`); no expected hash was moved to accommodate CRLF and no newline was
  normalized before hashing - the manifest's job is to verify the byte identity of committed evidence.
  Verified with a fresh clone.
- **Desktop icon drift is now judged by pixels.** Pillow's PNG and ICO encoders emit different bytes
  for identical RGBA data depending on encoder state, so the byte check tested the library. The check
  decodes instead: PNG dimensions and pixels, and for the `.ico` the required size set with per-frame
  pixels, where a missing frame fails. No icon design or token changed, and no Linux-regenerated set
  was committed in place of the recorded one.
- **`deny.toml` is executable under the version CI installs.** `severity-threshold` and
  `highlight-warnings` are not keys of cargo-deny 0.20.2 and five `licenses.allow` entries were slash
  strings; the file did not parse. Rewritten against the keys the tool accepts, with the allow list
  rebuilt from `cargo deny list`, `[graph] targets` limited to the four shipping platforms, and
  `anyhow` banned with its three Tauri wrappers named so first-party use still fails. `cargo deny
  check licenses bans sources advisories` now exits 0 here instead of being `SKIPPED`.
- **The Ubuntu job installs the Tauri Linux prerequisites** rather than excluding the desktop crate,
  so `clippy --all-features` keeps its cross-platform compile coverage.
- **A macOS core smoke job exists**, because `05_ENGINEERING/06_CI_CD_BASELINE.md` requires one on
  `main` push and the workflow had none. It runs `python scripts/check.py --only core-smoke` - the
  same script, not a fourth copy of the tests - and is locally green (3/3).
- **The desktop window was launched for real**, and found a defect no test had reached: `evidence`
  had a whole-table primary key on `id`, so a second artifact raised `UNIQUE constraint failed` while
  `04_TECH/15` §4 declares `Build 1─N Evidence`. Migration `0002` rebuilds the table on
  `(build_id, id)`; schema version is 2 and the Rust total moved 102 -> 104. The failing tests were
  written first, and the upgrade was replayed against the real database the launch left behind.
- **Reported as an architecture conflict, not fixed:** `RUSTSEC-2024-0429` (`glib 0.18.5`) and
  `RUSTSEC-2024-0370` (`proc-macro-error 1.0.4`) enter through the gtk-rs `0.18` line Tauri `2.12.0`
  requires, and `cargo update -p glib --precise 0.20.0` fails against `gtk = "^0.18"`. Closing them
  would change the frozen desktop dependency architecture, which needs an ADR.
- New documents: `P0_TECHNICAL_VALIDATION/P0_CI_REMEDIATION_REPORT.md` and
  `P0_TECHNICAL_VALIDATION/P0_DESKTOP_SMOKE_REPORT.md`; the pack is now 21 files.
- Status as that round closed: the remediation HEAD was still unpushed, so nothing was green in CI
  yet, and `REMOTE CI PASS` was not written. The entry above this one records what the push measured. G1 is still not claimed, V0 still `0 / 8`, P1 still not authorized.

## Pre-promotion record — P0 Technical Vertical Slice executed (2026-09-28)

> Superseded by the `0.6.0` entry above. Kept as written, including its then-current `0.5.1` framing.

No version is claimed here on purpose: `0.5.1` stays the only baseline, and `v0.6.0` is reserved for
an unconditional P0 `PASS`. This entry records work on the working tree.

### P0 source (first production code in this repository)

- Rust workspace, pinned toolchain 1.98.1, exactly four Phase-0 library crates:
  `firmwaresight-core` (declares zero dependencies), `-artifact`, `-report`, `-storage`;
- `fwsight` CLI: synchronous, deterministic JSON, exit codes 0 / 2 / 3 exercised, 4 / 5 / 6 not
  registered because no code path returns them;
- untrusted-input intake order `stat -> size guard -> streaming SHA-256 -> magic detect -> single
  read -> parse`, with the 512 MiB guard measured from both sides of the boundary;
- ELF parsing plus a memory-accounting model whose evidence ladder limits what a verdict may claim;
- GNU ld MAP adapter producing a real verified region fact, and refusing foreign-toolchain maps
  instead of approximating them;
- minimal SQLite persistence via `rusqlite + bundled`, one migration, transactional import,
  content-addressed dedupe;
- thin Tauri 2 desktop shell with a use-case-oriented command surface (`FixtureKey`, never a path),
  ts-rs-generated TypeScript bindings, and analysis off the calling thread;
- React 19.3 + TypeScript 6.0.3 summary screen, token-driven, five-state badges;
- real ARM ELF fixtures with recorded provenance and a regeneration script, four malformed inputs,
  goldens, and generated 100 / 256 / 512 MiB workloads (gitignored);
- one verification gate, `scripts/check.py`, that CI calls unchanged (14 steps, four job groups);
- `deny.toml` encoding the AGENTS.md dependency red lines as a ban list.

### P0 status

Status as recorded at delivery, superseded by the remediation entry above and retained as history:

- `EXECUTED — CONDITIONAL_PASS (LOCAL)`; 102 Rust tests and 19 UI tests passed locally.
- Conditions, all outside this environment: CI had never run, `cargo deny` had never run, peak RSS is
  `NOT MEASURED`, and the desktop window had never been opened. Two of the first two then failed when
  they were finally run, and the third was answered by a real launch.
- `P0_TECHNICAL_VALIDATION/` holds the evidence pack: at delivery the 17 documents the prompt names,
  plus `P0_EXECUTION_PROVENANCE.md` from the takeover and `P0_DESIGN_CHECKLIST.md` required by
  `AGENTS.md` 11 - 19 files, each citing executed commands.
- G1 is not claimed; V0 remains deferred with `0 / 8` external sessions; P1 is not authorized.

### Corrections made to this pack's own claims during P0

- `fixture.toml` recorded the linker invocation as `-p0-dual-region.ld`; the toolchain was called with
  `-T p0-dual-region.ld`. Regenerating proved both ELF files byte-identical, so the record was wrong
  and the artifacts were not.
- The release desktop binary was described as embedding the built UI. It did not: without Tauri's
  `custom-protocol` feature the dev-mode codegen embeds nothing. The feature was added and the
  production link re-measured (10,398,208 bytes against 10,330,112).
- The Rust test total was recorded as 101 before a ninth storage test landed; it is 102.
- `AGENTS.md` 11 requires every UI change to pass `templates/DESIGN_CHECKLIST_TEMPLATE.md`, and no
  filled copy existed. Running it found four things instead of confirming the work: `DESIGN.md` 3
  never tokenised border width while `DESIGN.md` 4 requires hairline borders, so the eight `1px`
  borders are a gap in the design contract that needs a frozen-asset version bump to close; the
  summary screen had **no live region**, so a screen reader was never told that an analysis started or
  finished; the fixture `select` styled only hover and focus and stayed usable mid-request; and
  capability badges display Core's enum words ("supported", "not-provided") rather than product copy.
  The two accessibility findings were fixed in source and are covered by a new test rather than filed
  for later. The other two stay open, recorded in `P0_DESIGN_CHECKLIST.md` and
  `P0_KNOWN_LIMITATIONS.md`: one needs a frozen design asset to change, which P0 may not do, and the
  other is a boundary decision about who owns user-facing wording.
- The UI's `packageManager` pin drifted one patch below the frozen baseline: it read
  `pnpm@12.6.0` where `examples/package.baseline.json` and `04_TECH/10_TOOLCHAIN_BASELINE.md` both
  name 12.7.0. Nothing failed — which is why it is recorded as a catch of the baseline cross-check
  rather than of the gate. It is now pinned at 12.7.0, and the only lockfile change was that
  metadata plus the toolchain's own `@pnpm/exe` entries; no application dependency moved.
- `apps/desktop/ui/package.json` is the only package.json in the tree. The repo-structure baseline
  sketches a root `package.json`, `pnpm-workspace.yaml` and `.node-version`; P0 ships one frontend
  package with the node floor expressed as `engines: ">=24.0.0 <25.0.0"`, which meets that sketch's
  stated intent ("Frontend is one workspace package at MVP") without the root plumbing. Recorded as
  a named simplification in `P0_KNOWN_LIMITATIONS.md` rather than left implicit.

### Unchanged

- `BASELINE.yaml` still reports `baseline_version: 0.5.1`; `SHA256SUMS` still describes the frozen
  v0.5.1 package and was deliberately not regenerated; `DIRECTORY_TREE.txt` still lists that package,
  not this working tree. Six manifest entries now differ — all governance or execution records P0 was
  authorized to change, listed in `.ai/DECISIONS.md`.

## 0.5.1 — 2026-09-27

### V0 execution
- executed the authorized V0 Prompt v1.1 against the unique v0.5.0 baseline;
- created the `V0_VALIDATION/` execution workspace;
- implemented the seven-screen clickable static prototype;
- encoded MAP STATE A→B and parse-failure recovery states;
- implemented demo review acceptance and conditional Bundle flow;
- added moderator, screening, task, interview and privacy protocols;
- added session template and analysis registers;
- ran internal Node/state-machine/scope/design dry-run checks.

### Evidence limitation
- external participant sessions completed: 0;
- minimum required: 8;
- V0 status: `INCOMPLETE — insufficient external sample`;
- no V0 PASS/G1 claim.

### Scope
- no Cargo/Rust/Tauri/SQLite production implementation;
- P0 remains unauthorized in this V0 execution;
- no E1/E2/E3/GX feature implementation.

## 0.5.0 — 2026-09-27
Expert-review verification + whole-product consolidation baseline; complete seven-screen UI source set; Post-MVP candidate governance.

## 0.4.0 — 2026-09-27
Audit resolution + UI baseline freeze.

## 0.3.0 — 2026-09-26
Lifecycle baseline.

## 0.2.0 — 2026-09-26
Technical baseline.

## 0.1.0 — 2026-09-26
Initial product baseline.
