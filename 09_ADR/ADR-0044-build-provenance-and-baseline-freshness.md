---
title: "ADR-0044: Build provenance and baseline freshness"
doc_id: "FS-ADR-0044"
product: "FirmwareSight"
version: "0.9.0"
status: "BASELINE"
owner: "Engineering"
last_updated: "2026-12-01"
---

# ADR-0044: Build provenance and baseline freshness

## Status

**BASELINE** (2026-12-01). Batch D10b (`.ai/DECISIONS.md` G2, G6 step 2). The design is plan r3, reviewed twice by the reporting project; D2 and D4 record two corrections made while implementing it.

**Amended by ADR-0045 D5 (2026-12-01, D10c-1).** D3 gains a third, weakest configuration-name source, the `[[images]]` entry name. It is used only in `--images` runs. An embedded `config=` that names another entry makes that side STALE. See ADR-0045 D5.

## Context

- A comparison is only as good as its baseline.
  - The reporting project (FalconFOC) once compared against an old build directory that nothing tied to the commit it was meant to represent.
  - While checking D10a, its review session rebuilt `build/res-default` from a dirty worktree: 280 B more code and 8 B more `.bss`. A person caught it and restored the bytes by hand.
- FirmwareSight records no build provenance. A stored build and a file on disk say nothing about the commit they came from.
- Their ELFs have no build-id and no `.debug_info`. They do carry `.comment` (`GCC: (Arm GNU Toolchain 14.3.Rel1 …) 14.3.1`).
- One commit yields six images there. Four of them share a file name and `.comment`; only the configuration tells them apart. Rebuilding one configuration on one machine gives identical bytes.

## Decision

### D1. Three provenance sources, each labelled

| Source | Evidence class | Meaning |
|---|---|---|
| `embedded` | Observed | The commit is written in the ELF itself and read back by FirmwareSight |
| `declared-at-build` | Declared | The build script states the commit at build time: `analyze --record --commit SHA` |
| `observed-at-record` | Derived | Git HEAD of a named workspace when the build was recorded: `analyze --record --workspace DIR`. It says where the workspace was then, not which commit the build came from |

### D2. The `.fwsight.provenance` section (recommended, optional)

- A non-allocated ELF section named `.fwsight.provenance`. It occupies no device memory, and `objcopy -O binary` output does not change. Its content is UTF-8 `key=value` lines:
  - `commit=<id>`, required;
  - `dirty=0|1`, optional;
  - `config=<name>`, optional. The configuration name then becomes Observed evidence too.
- It is added after the link with one `objcopy --add-section`, or at link time. `docs/ci/provenance.md` gives GNU, CMake and objcopy recipes.
- **A commit id** is a full 40-character (SHA-1) or 64-character (SHA-256) lowercase hex object id. A prefix is refused, because whether a prefix is unique depends on a repository the tool cannot see. Core owns the one check (`provenance::is_full_commit_id`); `release.expected_commit` and the Git adapter use it too.
- **A configuration name** is 1–64 characters of `A–Z a–z 0–9 . _ -`.
- **Reading is bounded.**
  - A section over 4 KiB is not read.
  - The section is malformed, and its provenance Unknown with that reason, when:
    - it is not UTF-8;
    - a line has no `=`;
    - a key is unknown or repeated;
    - `commit` is missing or not a full id;
    - `dirty` is not `0` or `1`;
    - `config` breaks the name rule.
- **Correction 1:** the section is not added to the list of names the memory model treats as host metadata. That list forces a section out of the device budget whatever its flags say. A non-allocated section already stays out of the budget, and an allocated one, which someone could link into Flash, must keep being counted.

### D3. The configuration key

- A build's configuration key is (configuration name, image file name, toolchain fingerprint).
  - **Configuration name**, strongest source first: the embedded `config=` (Observed), then `--config NAME` given with `--commit` (Declared). Without either it is Unknown.
  - **Toolchain fingerprint:** the SHA-256 of the `.comment` section's bytes. Without `.comment` it is Unknown.
- The other stored images of the same commit are its **peers**. Only an embedded or declared record makes an image a peer of a commit. A workspace observed at that commit says nothing about which commit the image was built from, so it does not.
- **No configuration name.** When the peers hold more than one set of bytes for the same (commit, file name, toolchain), the answer is "configuration indistinguishable" (Unknown). It names the fix: write `config=` into the image, or record with `--config`. It is not reported as INCONSISTENT: a warning that fires on every multi-image project at every run soon goes unread.

### D4. Storage: migration 0010

- Table `build_provenance`:
  - `build_id`;
  - `source`: one of the three D1 values;
  - `commit_id`;
  - `dirty`;
  - `config_name`;
  - `toolchain_sha256`;
  - `artifact_predates_head`: observed rows only, 1 when the image's modification time was earlier than the HEAD commit's time at record.
- Rows are immutable; deleting a build cascades. There is no backfill (DR1): a build stored earlier has no provenance and reads as Unknown.
- **Correction 2: the key is (build, source, commit), not (build, source).**
  - A build is keyed by its bytes, and a docs-only commit rebuilds byte-identical images.
  - With one row per source, commit B could not be declared for bytes already declared at commit A. A later `--base-commit B` would then read as STALE although the bytes are exactly B's.
  - So a build may carry several declared or observed commits, and a verdict asks whether the expected commit is among them.
  - An embedded commit is part of the bytes, so a build has at most one.
- Recording the same row again changes nothing. A row with the same key but a different `dirty` or `config_name` keeps the first and says so: rows are records, not slots.

### D5. The verdict

`fwsight diff --base-commit E` (and `--target-commit`) assesses that side against E.

| Case | Verdict |
|---|---|
| The image's embedded commit ≠ E | **STALE** (Observed contradicts what the caller expects) |
| No embedded commit, and no declared commit for this build equals E | **STALE** |
| Embedded commit X and a declared commit Y ≠ X for the same bytes | **STALE**, as a source conflict; recording such a build already warned |
| Only observed commits, none equal to E | **REVIEW**: the workspace was elsewhere when the build was recorded, which is weaker evidence than the build's own |
| The matching source says `dirty=1` | **REVIEW**: the image holds uncommitted changes and is not that commit's content |
| Only observed commits, and the matching one was dirty or the image predates HEAD | **REVIEW**: the commit seen at record may not be the one built |
| A configuration name is known, and a peer with the same configuration key (name, file name, toolchain) has other bytes | **INCONSISTENT** (warning, not STALE) |
| No configuration name, and a peer of the same (commit, file name, toolchain) has other bytes | **Configuration indistinguishable** (Unknown) |
| No provenance at all, in the image or in the store | **Unknown**: "cannot be proven", never a pass |
| Otherwise | **FRESH**, naming the source it rests on |

- The rows are checked top to bottom, and the first that applies decides.
- When the image's own section is malformed, that reason comes first whatever the verdict. A FRESH that rests on a declaration still says the image's section was broken.
- Without a store (see D6) peers are not checked, and FRESH says so.
- **What the modification-time check cannot do.** A CI artifact download resets file times to the moment of download, so the check is silent there. It can only raise REVIEW; it never decides STALE or FRESH. The image's own embedded provenance is the evidence to rely on.

### D6. The CLI

- **`analyze --record`** gains:
  - `--commit SHA`: recorded as declared-at-build. `--dirty` declares the tree dirty, and `--config NAME` declares the configuration name. Both need `--commit`.
  - `--workspace DIR`: recorded as observed-at-record. It is read only through the existing bounded, read-only Git adapter (`rev-parse HEAD`, `status --porcelain`, and `show -s --format=%ct HEAD` for the commit time).
  - All of these need `--record`.
  - An embedded section is always recorded.
  - A conflict between embedded and declared commits, a dirty source, an image older than HEAD, and the D3 or D5 peer findings are each one `diagnostics:` line on stderr. stdout does not change.
- **`diff --record [--store FILE]`** records both sides as `analyze --record` does (ADR-0042), with their embedded provenance. `--base-commit` and `--target-commit` state what the caller expects; they are not recorded as declarations.
- **`diff --base-commit E1 --target-commit E2`** prints one freshness line per named side.
  - The store is read only when `--store` or `--record` is given; without either the CLI still touches no store.
  - With `--json`, the diff document gains an optional `freshness` object, `{ base?, target? }`, each `{ expected, verdict, basis, reasons }`. This is additive within diff major 2 (`04_TECH/26`), checked by a contract test.
  - `--summary-md` gains one line per side.
- **`--require-fresh-baseline`** needs `--base-commit`. When the base is STALE, the run exits **7**, after every requested output has been written. Every other verdict passes, with its reasons printed.
- Exit code 7 is new and means only that.

### D7. Privacy

Only commit ids, configuration names and hashes are stored or printed. The `--workspace` path is used to aim Git and is then dropped, as in the Gate (`04_TECH/22`).

## Consequences

- A team that embeds provenance gets a hard STALE check in CI from the image alone. One that declares at record time gets it from the store. One that does neither sees Unknown, never a pass.
- Store schema version 10. The desktop migrates on open, with its usual backup. It shows no provenance in this batch.
- The section is an ordinary non-allocated section everywhere else. A comparison of two images whose sections differ lists it as a changed section that costs the device nothing. `objcopy --add-section` also adds one SECTION symbol, which the symbol comparison already leaves out as bookkeeping (ADR-0043 D1). No measured figure changes. On the reporting project's images, Flash and RAM are identical with and without the section, and the `.bin` is byte-identical.
- The multi-image workflow (D10c, ADR-0045) will supply configuration names without `--config`.

## Alternatives rejected

- **Accept commit prefixes:** a prefix's uniqueness is a property of a repository the tool cannot see.
- **Report INCONSISTENT without a configuration name:** it would fire on every multi-image project and train people to ignore it.
- **Trust the workspace HEAD as the build commit:** it is where the workspace is now, not where the build came from.
- **Store provenance in the snapshot:** it would change snapshot ids and every golden for a fact that is not part of the image's layout.
