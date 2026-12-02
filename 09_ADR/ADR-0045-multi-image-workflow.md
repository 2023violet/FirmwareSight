---
title: "ADR-0045: The multi-image workflow"
doc_id: "FS-ADR-0045"
product: "FirmwareSight"
version: "0.9.0"
status: "BASELINE"
owner: "Engineering"
last_updated: "2026-12-01"
---

# ADR-0045: The multi-image workflow

## Status

**BASELINE** (2026-12-01). Approved by the Owner together with slice D10c-1 (`.ai/DECISIONS.md` G6 step 3, G7). D10c-1, D10c-2 (G8) and D10c-3 (G10) are implemented.

**Implementation clarifications (D10c-1).** Five points the design left open or got wrong were settled while implementing. Each is marked *(D10c-1)* where it applies:
1. the `unchanged` status;
2. which document `analyze` rows carry;
3. freshness on rows without a diff document;
4. `unreadable` on either side;
5. what a store failure leaves behind.

**Implementation clarifications (D10c-2).** Four more points were settled for `gate --images`, each marked *(D10c-2)* where it applies:
1. an untouched image's growth;
2. which rows a Gate judges;
3. `configMismatch` in a Gate;
4. the run id of an image's Gate.

**Implementation clarifications (D10c-3).** Four points of D8 were settled for `diff --images --base-from-store`, each marked *(D10c-3)* in D8:
1. the whole key the store can match;
2. unnamed builds;
3. the row of an image that is not compared;
4. several builds with the same bytes.

## Context

- **One commit, several images.** The reporting project (FalconFOC) builds six images per commit, and has only ever compared two of them.
  - Four of the six share a file name and a `.comment` string; only the build configuration tells them apart (ADR-0044 Context).
  - Today every verb takes one artifact: `analyze PATH`, `diff OLD NEW`, `gate --artifact FILE`. Six images mean six hand-written invocations per verb, and a script that keeps the six paths, six MAPs and six baselines in step.
- **What one image per run costs:**
  - a seventh image added to the build is silently never checked;
  - a CI script that pairs `build/res-g/…` with an old `build/res-nog/…` compares two configurations and reports the difference as growth;
  - there is no single answer to "did this commit fit, for every image?".
- **The configuration name has no home.** ADR-0044 keys a build by (configuration name, file name, toolchain). The name comes from an embedded `config=` or from `--config` at record time. A project that declares its images once would give every image its name without either.
- **What the code says today:**
  - `firmwaresight.toml` deliberately names no artifact path. It describes a policy, not which bytes ship, and only the release owner knows which bytes ship (`apps/cli/src/main.rs`, `ReleasePrepareArgs`).
  - `[memory]` holds one Flash and one RAM budget for the whole project.
  - The store can already serve as a comparison input without the files (`Database::load_diff_input`).

## Decision

### D1. `[[images]]` in `firmwaresight.toml`

An optional array of tables, additive within `schema_version = 1`:

```toml
[[images]]
name = "res-default"                       # required
elf = "build/res-default/firmware.elf"     # required, relative to the root (D2)
map = "build/res-default/firmware.map"     # optional
flash_budget = 229376                      # optional, replaces [memory] flash_budget for this image
ram_budget = 32768                         # optional, replaces [memory] ram_budget for this image

[[images]]
name = "bootloader"
elf = "build/boot/boot.elf"
```

- **`name`** follows ADR-0044's configuration-name rule: 1–64 characters of `A–Z a–z 0–9 . _ -`. Names are unique.
- **`elf` and `map`** are relative paths with forward slashes. An absolute path, a drive letter or a `..` component is a hard error, as for `release_notes_path`. Two entries naming the same `elf` are a hard error.
- **Budgets.** A per-image budget replaces the `[memory]` value for that image only. An image that sets none inherits `[memory]`. A budget of 0 is a hard error, as in `[memory]`.
- **At most 32 entries.** More is a hard error. The bound keeps a run's time and output size predictable.
- **An older build** reads `images` as an unknown key: a warning, and its Release page refuses to save rather than drop the key (`ERR-CONFIG-7007`). That is the existing major-1 rule.
- **This build's save keeps `[[images]]` unchanged.** `config_from_policy` carries the entries the way it carries `[sbom]`, and a contract test proves a desktop policy save leaves them unchanged. The desktop edits no image in this batch.
- **Why this does not break "the config names no bytes".** An entry names a *layout*: where in a build tree an image lives. Which build tree is judged is still given on every run (D2), and every image is identified in the output by its SHA-256. `release prepare` keeps taking explicit paths; a multi-image Release Bundle is out of scope (see Consequences).
- `schemas/project-config.schema.json` gains the `images` array, with a contract test.

### D2. Roots: which build tree is judged

- Every entry path is resolved against a **root**.
  - The judged side's root is `--root DIR`, and defaults to the project directory (where `firmwaresight.toml` lives).
  - The comparison side's root is `--base-root DIR` on `diff` and `--baseline-root DIR` on `gate`. These follow each verb's existing word for that side.
- A root is used to aim the reads and is then dropped. No output names a root or a host path. An image is named by its entry name and its file name (AGENTS.md §7).
- **A file that is not there** is a fact about that image, not the end of the run:

| Where | Status | Meaning |
|---|---|---|
| Judged side, ELF absent | `missing` | the declared image was not built; counts against the exit code (D7) |
| Either side, ELF present but unreadable | `unreadable` | the analysis error's stable code and message, no path; a base-side failure says `base side:` first, and counts against the exit code like a judged-side one, because the comparison could not run *(D10c-1)* |
| Comparison side, ELF absent | `noBaseline` | the image is new in this build tree; its deltas are *not present*, never 0 |
| A declared `map` absent | the image runs without a MAP | the MAP state is printed, as for a single run |

### D3. The verbs

- **`fwsight analyze --images [--project DIR] [--root DIR]`** analyzes every entry.
- **`fwsight diff --images [--project DIR] [--root DIR] --base-root DIR`** compares each entry with the same relative path under the base root.
- **`fwsight gate --images [--project DIR] [--root DIR] [--baseline-root DIR]`** evaluates the Gate for each entry (D4).
- **`--image NAME`** (repeatable) runs only the named entries, in config order. A name the config does not declare is a usage error (exit 2).
- **Usage errors (exit 2), checked before any work.** A config that declares no `[[images]]`, or a `--image` it does not declare, is reported under `ERR-CONFIG-7004`. The flag rules below are reported the way clap reports a usage error. `--project`, `--root`, `--base-root` and `--image` without `--images` are usage errors too *(D10c-1)*. The full list:
  - `--images` with an artifact argument (`analyze PATH`, `diff OLD NEW`, `gate --artifact`) or with `--map`, `--old-map`, `--new-map`, `--baseline`, `--baseline-map`;
  - `--images` with a config that declares no `[[images]]`;
  - `--images` with `--html`, `--svg`, `--png` or `--report-html`. A per-image visual export needs a file-naming rule this batch does not set; it can come later as an output directory;
  - `gate --images --attach`. An attachment belongs to one image's release, and the release path stays single-image.
- Images run one after another, in config order. Core stays synchronous. At most two analyses are held at once (one image's two sides).

### D4. The Gate, once per image

- Each image gets its own complete Gate, from the same engine and rules as `gate --artifact`. Its policy is the project policy with that image's effective budgets. Each image therefore carries its own policy fingerprint and run id, and each run id is what the same single-image Gate would produce for those inputs.
- **Git and the Release Notes are observed once per run and shared by every image.** The project-wide rules (`git_clean`, `commit_matches_release`, `version_match`, `release_notes`) therefore see identical facts for every image, by construction, not by coincidence.
- Without `--baseline-root`, growth is unknown for every image and follows `on_unknown`, exactly as `gate` without `--baseline`. An image whose baseline is `noBaseline` is treated the same way.
- **An untouched image** (`unchanged`, the same bytes under both roots) is judged with zero growth. Core's `compare` refuses one snapshot on both sides, so `compare_memory` (the memory half of `compare`) computes the delta: Core's zero, with each side's comparability, never a 0 written by the CLI. A single `gate --baseline` with the same file still refuses, so an `unchanged` image's run id is one no single-image Gate produces *(D10c-2)*.
- **Every image that was read gets a Gate.** `ok`, `noBaseline`, `unchanged` and `configMismatch` rows all carry their `gate-results:1` document. Only `missing` and `unreadable` rows, on either side, have none *(D10c-2)*.
- **`configMismatch` in a Gate** compares both the image's and its baseline's embedded `config=` with the entry name. `gate` takes no expected commit, so the mismatch is reported in the row and changes no exit code. It is the same rule as a `diff` without `--base-commit` *(D10c-2)*.
- **Run ids.** For `ok`, `noBaseline` and `configMismatch` rows, each image's document equals what `gate --artifact … [--baseline …]` prints for the same files and the same per-image policy. This is checked byte for byte on an `ok` row of the real six-image set (`evidence/D10C-MULTI-IMAGE/`) and in `apps/cli/tests/images_cli.rs` *(D10c-2)*.
- The summary (D6) prints those project-wide findings once. Per image it prints only the findings that depend on the image: required artifacts, the budgets, and growth.
- **Rejected alternative:** one Gate over all images with the project-wide rules split out. That is a Core semantic change. It would make run ids differ from the single-image Gate's, and gives no fact the shared-observation design does not.

### D5. Configuration names, recording and freshness

- **The entry name becomes the weakest configuration-name source.** This amends ADR-0044 D3. The order is now: the embedded `config=` (Observed), then `--config` given with `--commit` (Declared), then the image entry's name (Declared by the project config). It is used only in `--images` runs.
- **Recording.** `analyze --images --record --commit SHA [--dirty]` records each image with a declared row whose configuration is the entry name. That gives ADR-0044 its key without `--config`.
  - Without `--commit`, nothing can be declared: a declared row needs a commit (ADR-0044 D4). The image is then recorded with its embedded provenance only, and the output says that its name was not stored.
  - `diff --images --record` records both sides of each image with their embedded provenance, as `diff --record` does. `--base-commit` and `--target-commit` remain expectations, not declarations.
  - `gate --images` stores nothing, like `gate`.
- **Wrong image in the slot.** When an image's embedded `config=` differs from its entry name, the image's row says `configMismatch` with both names. The bytes say they are another configuration than the slot they were found in. A `noBaseline` or `unchanged` row has no diff document, which `configMismatch` carries, so it keeps its status. The mismatch is in its `reason`, and the side it concerns is STALE in its `freshness` when a commit was expected *(D10c-1)*.
  - When freshness is assessed (`--base-commit` or `--target-commit`), that side is **STALE**, with the mismatch as its first reason. Under `--require-fresh-baseline` a mismatched base therefore exits 7. That keeps ADR-0044's meaning of exit 7: the base is not the build the caller expects.
  - Without an expected commit the mismatch is reported but changes no exit code.
- **Freshness per image.** `--base-commit` and `--target-commit` apply to every selected image, each assessed on its own (ADR-0044 D5), with that image's name as its configuration under the order above.

### D6. Outputs

- **Text:** one table on stdout, one row per image:
  - the name, the status, Flash and RAM;
  - for `diff`: base → target and Δ, with comparability;
  - for `gate`: the verdict;
  - with an expected commit: the freshness verdict.
  - Below the table come the per-image details a single run prints, in config order. Diagnostics stay on stderr.
- **`--json`:** one new portable document, `urn:firmwaresight:schema:images:1` (`schemas/images.schema.json`):

```json
{
  "schemaVersion": 1,
  "verb": "diff",
  "images": [
    { "name": "res-default", "status": "ok", "document": { "...": "the unchanged diff major 2 document" } },
    { "name": "res-g", "status": "noBaseline", "reason": "no base image at the same path" }
  ]
}
```

  - `verb` is `analyze`, `diff` or `gate` (added with D10c-2). A `gate` row's `document` is `gate-results:1`, the value `gate --json` prints for that image.
  - Which rows carry what depends on the verb. A `noBaseline` or `unchanged` row of `analyze` or `diff` carries `analysis`. The same row of `gate` carries its `document`, because it was judged. The schema states both rules at the envelope level, as `if verb … then` *(D10c-2)*.
  - `document` is the verb's single-image *portable* document: `diff:2` for `diff` (the same bytes `diff --json` prints for that image), and `analysis:1` for `analyze`. For `analyze` this is not the `analyze --json` document, which is `p0-internal` and has no schema; it is the portable projection the Release Bundle carries *(D10c-1)*.
  - The dependency-free schema checker cannot load one schema file from another. So `images.schema.json` declares `document` and `analysis` as objects, and `schemas::validate_images` checks each one against its own contract, reporting a failure under its row's pointer *(D10c-1)*.
  - `status` is one of `ok`, `missing`, `unreadable`, `noBaseline`, `unchanged` or `configMismatch`.
    - `ok` carries `document`.
    - `configMismatch` carries `document` and `reason`: the image was still judged.
    - `noBaseline` (diff) carries `reason` and `analysis`, the judged image's analysis 1 document, so its sizes are not lost.
    - `unchanged` (diff) carries `analysis`. Base and target are the same bytes. A single `diff` refuses that as a usage error, but in a set an untouched image (a bootloader, say) is ordinary *(D10c-1)*.
    - `missing` and `unreadable` carry `reason` only.
    - `noBaseline` and `unchanged` rows carry `freshness` (the `diff:2` shape) when a commit was expected, because they have no diff document to carry it *(D10c-1)*.
  - The object is closed (`additionalProperties: false`), with a contract test, as `04_TECH/26` requires.
- **`--junit` (gate):** one `<testsuite>` per image inside the one `<testsuites>`, named `FirmwareSight release Gate · <name>`.
  - A `missing` or `unreadable` image is a suite with one test case in `<error>`. This is the first use of JUnit errors, which until now were always `errors="0"`.
  - Otherwise ADR-0040's rules are unchanged: REVIEW is skipped, BLOCK is a failure, and no timestamps, host names or paths.
- **`--summary-md` (diff; gate with D10c-2):** one block with the same marker, `<!-- firmwaresight-summary -->`. `analyze` has no `--summary-md`, as today.
  - The block holds: the image table; then the project-wide findings once (gate); then, per image, only its non-PASS findings or its top movers (diff).
  - ADR-0040's caps still apply. With 32 images the block stays far below the comment limit, because names are cut and rows are bounded.
- **`--markdown`:** one file with one section per image, each the single-image report.

### D7. Exit codes

- Exit 2 (usage) and exit 6 (export) behave as today. Usage is checked before any work, and an export failure stops at the write. A store failure under `--record` stops the run at once with its existing code (exit 6, ADR-0042). Each image is recorded in its own transaction, so images recorded before the failure stay recorded. Each one has its own `diagnostics: image <name>: recorded` line on stderr *(D10c-1)*.
- Otherwise every selected image is processed and every output written first. Then the run exits with the first code that applies:

| Order | Condition | Exit |
|---|---|---|
| 1 | Any selected image is `missing`, or `unreadable` on either side | **3** |
| 2 | `gate`: any image BLOCK | **5** |
| 3 | `gate`: any image REVIEW | **4** |
| 4 | `diff --require-fresh-baseline`: any image's base STALE (including `configMismatch`) | **7** |

`gate` has no `--require-fresh-baseline`, so row 4 never applies to it *(D10c-2)*.
| 5 | Otherwise | **0** |

- An incomplete run outranks a verdict, because exit 5 would hide that a declared image was never judged. The per-image outcome is always in the outputs.
- `noBaseline` and `unchanged` pass. A new image has nothing to be fresh against, and an untouched one has nothing to compare. Both are printed on every output. An `unchanged` base is still assessed, so a STALE one exits 7.

### D8. Where the base comes from

- **This batch: `--base-root` only.** The base is a build tree the caller names, file for file.
- **Rejected: the store's "latest FRESH build".** "Latest" is an implicit choice, and an implicit baseline is how the reporting project came to compare against a stale build.
- **D10c-3, implemented:** `diff --images --base-from-store --base-commit E`.
  - For each image, the base is the stored build whose embedded or declared commit is E and whose configuration name equals the entry name. It is read with `load_diff_input`, so no file is needed.
  - None found gives `noBaseline`. More than one set of bytes gives the image the ADR-0044 verdict (INCONSISTENT or configuration indistinguishable) and no comparison. FirmwareSight never picks among them.
  - It needs `--store` or the default store, opened with backup as in ADR-0044 D6. It is useful only once builds are recorded with names (D5).
  - **The key** *(D10c-3)*. A stored build matches when its configuration name (embedded `config=`, else declared) is the entry's name **and** its file name is the entry's file name. That is ADR-0044 D3's key less the toolchain. A changed toolchain between two commits is an ordinary comparison, not another image.
  - **Unnamed builds** *(D10c-3)*. A build of E with the entry's file name and no configuration name is never taken as the base: it may be another image of the same commit. When no named build matches but unnamed ones exist, the verdict is configuration indistinguishable. When nothing of E matches at all, the row is a plain `noBaseline`.
  - **The row of an image that is not compared** *(D10c-3)*. It is `noBaseline`, with the reason in `reason` and the base's verdict in `freshness.base`. No new status is needed, and the `images:1` schema is unchanged. INCONSISTENT and configuration indistinguishable pass, as ADR-0044 makes only STALE exit 7. A base that *is* found is assessed by Core from its stored records and peers, with the entry as its slot, so a STALE one still exits 7 under `--require-fresh-baseline`.
  - **Same bytes, several builds** *(D10c-3)*. The same bytes recorded twice (with and without a MAP, say) are one set of bytes. The first build by build id is read, so the choice is deterministic. Different bytes are never chosen among.
  - `--record` stores the target side only; the stored base is not written again.

### D9. Privacy and bounds

- Outputs carry entry names, file names, hashes and the project-relative facts a single run already prints, and nothing more. Roots and host paths are never written.
- Each image keeps the single run's size ceiling (`--max-bytes`). Images are bounded at 32, and analyses held at once at two.

## Implementation slices (each needs its own approval)

| Slice | Contents |
|---|---|
| **D10c-1** | D1 config and schema; the save keeps `[[images]]`; D2 roots; `analyze --images` (with `--record --commit`, D5); `diff --images --base-root`; the `images` JSON schema for `analyze` and `diff`; text, `--summary-md` and `--markdown`; `configMismatch`; the ADR-0044 D3 amendment in Core; `project doctor` lists the declared images and whether each is found under the project root; docs and a `docs/ci/` recipe |
| **D10c-2** | `gate --images [--baseline-root]` (D4); per-image JUnit suites; the `images` schema's `gate` verb; an `images` input for the GitHub Action (ADR-0040). **Implemented** (G8) |
| **D10c-3** | `diff --images --base-from-store --base-commit` (D8). **Implemented** (G10) |

- Each slice runs the full gate (`scripts/check.py`) and re-runs the reporting project's real six-image set, with evidence summaries and hashes only.
- Each slice gets an independent review, and the Owner store is hashed before and after.

## Consequences

- One CI step checks every image of a commit. An image added to the build but not to the config is not checked: the config is the one list of what ships, and FirmwareSight never globs for ELFs (see Alternatives).
- ADR-0044's configuration key gets its name from the project config, so "configuration indistinguishable" disappears for a project that declares its images and records with `--commit`.
- `firmwaresight.toml` stays at schema major 1. Older builds warn about `images` and refuse to save over it, which is the major-1 rule working as designed.
- **Out of scope:**
  - a multi-image Release Bundle (the bundle format holds one shipped artifact);
  - per-image visual exports;
  - an image list in the desktop;
  - parallel analysis.

## Alternatives rejected

- **A separate manifest file:** two files to keep in step, while per-image budgets are project policy and belong with the rest of it.
- **Glob patterns or discovery under `build/`:** the set of images judged would change whenever a stray ELF appears or one goes missing, without anyone deciding it.
- **One Gate over all images:** one verdict hides which image blocks, and per-image budgets need per-image evaluation.
- **Base from the store's latest FRESH build:** see D8.
- **A new exit code for `configMismatch`:** a base holding another configuration is a base that is not the expected build. That is what STALE and exit 7 already mean.
