---
title: "Decisions Index"
doc_id: "FS-AI-003"
product: "FirmwareSight"
version: "0.6.0"
status: "CURRENT"
owner: "Engineering"
last_updated: "2026-12-24"
---

# Decisions Index

Durable decisions live in ADRs. This page indexes them and lists the standing Owner rules that apply to every task. The dated decision log up to 2026-10-14 is [archive/2026-10-14/DECISIONS.md](archive/2026-10-14/DECISIONS.md). Read it only when a task needs the history behind a decision.

## ADRs (all BASELINE)

| ADR | Decision |
|---|---|
| [0001](../09_ADR/ADR-0001-product-name.md) | Product name |
| [0002](../09_ADR/ADR-0002-desktop-stack.md) | Desktop stack: Tauri 2 |
| [0003](../09_ADR/ADR-0003-rust-core.md) | Rust Core and shared CLI |
| [0004](../09_ADR/ADR-0004-local-first.md) | Local-first |
| [0005](../09_ADR/ADR-0005-no-ai-trusted-core.md) | No AI in the trusted core |
| [0006](../09_ADR/ADR-0006-mvp-format-scope.md) | MVP format scope |
| [0007](../09_ADR/ADR-0007-core-first-adapter-driven.md) | Core-first, adapter-driven architecture |
| [0008](../09_ADR/ADR-0008-async-boundary.md) | Async boundary |
| [0009](../09_ADR/ADR-0009-storage-rusqlite.md) | SQLite via rusqlite |
| [0010](../09_ADR/ADR-0010-artifact-parser.md) | Artifact parsing stack |
| [0011](../09_ADR/ADR-0011-frontend-baseline.md) | Frontend baseline: React |
| [0012](../09_ADR/ADR-0012-tracing.md) | Structured tracing |
| [0013](../09_ADR/ADR-0013-network-deferred.md) | Network client deferred |
| [0014](../09_ADR/ADR-0014-gpu-deferred.md) | GPU deferred; native island |
| [0015](../09_ADR/ADR-0015-release-update-lifecycle.md) | Release and update lifecycle |
| [0016](../09_ADR/ADR-0016-toolchain-pinning.md) | Toolchain pinning |
| [0017](../09_ADR/ADR-0017-git-cli-provenance.md) | Git CLI provenance adapter |
| [0018](../09_ADR/ADR-0018-ui-baseline-tokens-governance.md) | UI baseline and design-token governance |
| [0019](../09_ADR/ADR-0019-typed-ipc-bindings.md) | Typed IPC bindings |
| [0020](../09_ADR/ADR-0020-validation-sequence.md) | Validation sequence |
| [0021](../09_ADR/ADR-0021-memory-accounting.md) | Memory accounting |
| [0022](../09_ADR/ADR-0022-portable-schema-strictness.md) | Portable schema strictness |
| [0023](../09_ADR/ADR-0023-gate-five-state-semantics.md) | Gate five-state semantics |
| [0024](../09_ADR/ADR-0024-post-mvp-candidate-governance.md) | Post-MVP candidate governance |
| [0025](../09_ADR/ADR-0025-conditional-pre-g1-analyze-implementation.md) | Conditional pre-G1 Analyze implementation |
| [0026](../09_ADR/ADR-0026-open-source-mvp-first-delivery.md) | Open-source MVP-first delivery; G1 on P0 basis (license then still Proprietary; superseded by ADR-0035, Apache-2.0) |
| [0027](../09_ADR/ADR-0027-project-policy-and-provenance-adapter.md) | Project policy and provenance adapter |
| [0028](../09_ADR/ADR-0028-release-identity-bytes-as-evidence.md) | Release identity: the bytes are the evidence |
| [0029](../09_ADR/ADR-0029-repository-baseline-checksums-use-git-index-blobs.md) | `SHA256SUMS` uses Git index blobs |
| [0030](../09_ADR/ADR-0030-release-attached-byte-evidence.md) | Release-attached byte evidence (BIN/HEX) |
| [0031](../09_ADR/ADR-0031-developer-preview-theme.md) | Developer Preview theme: System / Light / Dark |
| [0032](../09_ADR/ADR-0032-desktop-ui-language.md) | Desktop UI language |
| [0033](../09_ADR/ADR-0033-object-library-attribution.md) | Object and library attribution from the GNU ld MAP (BASELINE 2026-10-15) |
| [0034](../09_ADR/ADR-0034-instrument-ledger-design-language.md) | Instrument Ledger: one design language for the app and every export; tokens 0.4.0 (BASELINE 2026-10-16); A1 tokens 0.4.1 layer scale and dialog width (2026-10-17) |
| [0035](../09_ADR/ADR-0035-apache-2-open-source-license.md) | FirmwareSight is open source under Apache-2.0 (BASELINE 2026-10-18) |
| [0036](../09_ADR/ADR-0036-armlink-map-adapter.md) | armlink (Keil MDK / Arm Compiler) MAP adapter (BASELINE 2026-10-18) |
| [0043](../09_ADR/ADR-0043-lto-aware-symbol-and-object-comparison.md) | LTO-aware symbol and object comparison; diff schema major 2 (D10a, 2026-11-26) |
| [0044](../09_ADR/ADR-0044-build-provenance-and-baseline-freshness.md) | Build provenance and baseline freshness; store schema 10, exit 7 (D10b, 2026-12-01) |
| [0045](../09_ADR/ADR-0045-multi-image-workflow.md) | The multi-image workflow: `[[images]]`, `--images` on analyze, diff and gate; BASELINE, D10c-1, D10c-2 and D10c-3 implemented (D10c, 2026-12-01) |
| [0046](../09_ADR/ADR-0046-dwarf-evidence-after-lto.md) | DWARF evidence after LTO: `gimli` behind the `dwarf` feature, outside Core; inline attribution, then struct/union layout, then per-function frame size; BASELINE 2026-12-02, no slice authorized (D11) |
| [0047](../09_ADR/ADR-0047-accepted-growth-in-the-cli-gate.md) | Accepted growth in the CLI Gate: `firmwaresight-accepted.toml`, bound to exact numbers; the finding stays REVIEW, the exit code follows the acceptance (BASELINE 2026-12-23) |
| [0048](../09_ADR/ADR-0048-ram-reserved-by-the-linker-script.md) | RAM reserved by the linker script: a Derived line under Runtime RAM in `analyze` and `diff`, from a GNU ld MAP; no total, budget or Gate result moves (BASELINE 2026-12-23) |
| [0049](../09_ADR/ADR-0049-source-files-inside-lto-partitions.md) | Source files inside LTO partitions: the folded partition row split by the file the code was written in, from DWARF; no total moves (BASELINE 2026-12-24) |

## Owner decisions 2026-10-16: R-series redesign

The Owner redirected the next round from closeout to product building with a complete UI/UX redesign of the desktop app and every export (HTML, SVG, PNG, Markdown, CLI text). The Owner's B1 "Quiet Canvas" package is reference only. Plan: [03_DESIGN/09](../03_DESIGN/09_R_REDESIGN_SPEC.md); phases R0–R7 in ADR-0034 D7.

| # | Decision |
|---|---|
| RD1 | The redesign overrides the "large UI reworks" exclusion in [06_DELIVERY/12](../06_DELIVERY/12_POST_M2_ROUTE.md) §4 for the R series only. |
| RD2 | Targeted token bump to v0.4.0 under ADR-0034. Palette, spacing, radius, motion and the no-shadow rule do not move. |
| RD3 | Spec and prototype first (R0). R1–R7 start only after the Owner accepts the R0 prototype, each named in ACTIVE_TASK. |
| RD4 | D3 (History baseline pin, compare from History) folds into R5. This is the written Owner exception to ADR-0024's "V1/user signal" entry condition that route §2 asks for. |
| RD5 | Light `color.diff.removed` becomes `#C7372C` (4.56:1 on `#FBECEA`); ADR-0031 D6's contrast exemption is retired and the goldens that print it are regenerated on purpose in R1. |
| RD6 | A human-readable Markdown report (Analyze, Compare, Gate) is added in R6 as candidate E1-B by Owner exception. It is a presentation format, not an interchange schema; it is not in the release bundle. Whether it may list per-object rows is settled in R6 against ADR-0033 D7 / ADR-0022 before that code lands. |
| RD7 | 2026-10-16: the Owner accepted the R0 prototype's visual direction; ADR-0034 is BASELINE and R1 (foundation) is authorized ([06_DELIVERY/15](../06_DELIVERY/15_R1_FOUNDATION.md)). |
| RD8 | R7 (2026-10-17, under the Owner's standing goal to carry the plan through without interim confirmation): tokens 0.4.1 is additive (ADR-0034 A1: `layout.dialog`, `layer.*`); the scrim stays transparent. Human-only checks (window-minimum drag, NVDA/Narrator, 125%/150% DPI) stay NOT_RUN and are listed in [06_DELIVERY/21](../06_DELIVERY/21_R7_QUALITY.md) §3. |

D2C's open items (R4, human native QA, Pilot approval, V1 re-freeze authorization, ArmClang samples) stay open; the redesign does not close them.

(RD8 was numbered RD6 when it was written in R7, colliding with the Markdown decision above; renumbered in D2C-R, wording unchanged.)

## Owner decisions 2026-10-17: R-series acceptance and D2C-R

The Owner accepted R0–R7 as delivered ([06_DELIVERY/22](../06_DELIVERY/22_R_SERIES_FINAL_REPORT.md)) and authorized the cleanup of the merged R-series branches (done with `git branch -d` only). NVDA/Narrator listening and real system DPI stay **to be verified by a person**; they do not block the R-series close, and no external release gate is claimed on the strength of R7. The Owner then started **D2C-R** ([06_DELIVERY/23](../06_DELIVERY/23_D2C_R.md)).

| # | Decision |
|---|---|
| DR1 | **Route decision R4 (M2 review S2.1) is decided conservatively.** Builds stored before migration 0007 do not gain Object/Library rows when re-imported. No silent backfill: stored history stays as it was observed. If re-analysis of old builds is wanted later, it is designed as an explicit, traceable update with its own task. Storage behaviour does not change in D2C-R. |
| DR2 | The Pilot direction is approved **in principle**; D2C-R prepares admission only. Nothing is distributed and nobody is recruited until the entry conditions in `PILOT_VALIDATION/PILOT_PROTOCOL.md` §3 hold (final Owner approval, the Pilot minimum of `evidence/D2C-R/HUMAN_QA_PACK.md`). |
| DR3 | The route D2C → D4/D5 → D6 stands, updated for what R4–R7 already shipped (the pinned baseline, D3, and the Markdown report). |
| DR4 | Not authorized in D2C-R: public release, external distribution of test installers, system-setting changes, unreviewed product changes. Integration to `main` keeps Standing Owner rule 1. |

## Standing Owner rules

1. **Push:** push only on explicit Owner authorization, as one ordinary fast-forward of the exact reviewed SHA. Never force-push or rewrite history.
2. **Native QA deferral (NEXT-47):** engineering integration may proceed while native desktop acceptance is NOT_VERIFIED, but only with a registered risk. Deferred items are never reported as PASS.
3. **Compatibility claims:** no Keil or IAR support claim without real vendor samples (NEXT-46).
4. **Evidence in the repository (2026-10-14):** commit a short summary, the AC matrix and a hashed ZIP. Do not commit expanded raw logs. Strip local paths before publishing.
5. **Worktree hygiene (2026-10-14):** delete review worktrees once their verdict is signed and evidence is packed. Archive any non-Cargo content first. Never write scratch files into `target/`. No global `CARGO_TARGET_DIR`, because `scripts/verify_package_artifacts.py` reads `target/release/bundle`.
6. **Protected checkout:** the Owner's original `main` checkout and its nine staged files stay untouched without an explicit decision.
7. **Post-M2 route (2026-10-15):** delivery batches after M2 are named D2C, D3–D6, never M3–M6, because `V1_VALIDATION/V1_METRICS.md` owns M1–M6. The sequence and entry conditions are in [06_DELIVERY/12](../06_DELIVERY/12_POST_M2_ROUTE.md). Formal V1 is to be re-frozen to an M2-era build (option b), in its own authorized round. M2 review S2.1 (backfill of pre-0007 builds) is open.

## Owner decisions 2026-10-18: open source and release direction

| # | Decision |
|---|---|
| OS1 | **Licence: Apache-2.0** ([ADR-0035](../09_ADR/ADR-0035-apache-2-open-source-license.md)). Closes L13. |
| OS2 | Human testing before release is not required: automated native QA driven with real Windows input stands in for it, and public users test after release. Checks automation cannot do (screen-reader listening, system DPI) are disclosed as untested, not claimed. |
| OS3 | The route continues without lengthy deliberation: open-source readiness, automated QA, then features worth adding (first: the armlink MAP adapter, D4). Release binaries may ship unsigned with the disclosure in `SECURITY.md`. Making a release public remains one explicit confirmation per release. |


## Owner decisions 2026-10-18: second release scope

The Owner asked for three features before judging a second public release: real-Keil validation of armlink with the repeated `RW_IRAM1` pairing fixed, IAR support, and code signing.

| # | Decision |
|---|---|
| V7-1 | armlink on real projects: ADR-0036 A1 (compressed RW) and A2 (pairing by role). |
| V7-2 | IAR: under Standing Owner rule 3 no adapter is built without real IAR `.out` + `.map` samples. None are on this machine or public in same-origin form, so IAR stays NOT_SUPPORTED / FIXTURE_BLOCKED until the Owner provides samples or a toolchain. |
| V7-3 | Signing: keyless build-provenance attestations now (ADR-0037). Authenticode and Apple notarization need Owner-held certificates and accounts. |

## Owner decision 2026-10-18: IAR samples from open-source projects

| # | Decision |
|---|---|
| V7-4 | Supersedes V7-2. IAR samples may come from build outputs that open-source projects committed publicly, instead of an installed IAR toolchain. Nine same-origin `.out` + `.map` pairs from permissively licensed repositories satisfy Standing Owner rule 3 for IAR ILINK for Arm. The samples are named by repository, commit and SHA-256 and are not committed (ADR-0038, `evidence/D4-IAR`). |

## Owner decision 2026-11-09: a feature round against "too monotonous"

The Owner judged the product too monotonous and approved a plan (session plan `zippy-chasing-gem`) of three batches. They come from the E3/GX candidate pool, which normally needs V1 or Pilot evidence; V1 has 0 sessions. As with RD4 and RD6, this is the Owner's written exception.

| # | Decision |
|---|---|
| F1 | **D7 visual exploration:** a composition treemap (region → section → object → symbol) in Analyze, a growth waterfall in Compare, and SVG/PNG/Markdown exports of both (ADR-0039). |
| F2 | **D8 trends and history:** per-region usage stored per build (migration 0009, no backfill under DR1), History trend views, Overview restored from History, and opt-in `fwsight --record` into the local store (ADR-0040, ADR-0041). Starts after D7 is merged. |
| F3 | **D9 CI/PR integration:** `gate --junit`, `diff --summary-md`, a composite GitHub Action that verifies the release attestation, and CI recipes (ADR-0042). It may run in parallel with D7 in its own worktree. |
| F4 | Out of this round: per-region or per-library budgets, percentage thresholds, `.su` stack evidence (D5), watch mode, DWARF, BIN/HEX content analysis, multi-project, Authenticode. |
| F5 | Constraints unchanged: no network in the product, Core synchronous and headless, no new chart library, Unknown never drawn as zero, push only on explicit approval as an ordinary fast-forward (Standing Owner rule 1). |
| F6 | Numbering and one plan adjustment, recorded as the batches landed. D9 landed before D8 and took ADR-0040, so D8's records are ADR-0041 (region usage and trends) and ADR-0042 (the CLI records to the local store). D8 draws headroom against the linker region's capacity, not a `firmwaresight.toml` budget line: History is the desktop's local project, which has no policy file. Policy budgets stay on the Release Gate page (ADR-0041 D4). |

## Owner decision 2026-11-26: D10, LTO-aware comparison and baseline freshness

The first real user report (FalconFOC: AT32F415, Arm GNU Toolchain 14.3.Rel1, `-Os`, partial LTO since its commit `10858bc`) was checked against its real builds by the maintainer and then re-checked twice by the project, which corrected the plan to r3 (session plan `zippy-chasing-gem`). The Owner approved r3.

| # | Decision |
|---|---|
| G1 | **D10a authorized, in two steps.** D10a-1: Core and CLI text/JSON. Bookkeeping symbols (ARM mapping symbols, FILE, SECTION) leave the symbol comparison; three-round symbol pairing with three suffix classes; LTO evidence; ltrans partitions folded into one row; RAM span and alignment gaps; diff schema major 2 (ADR-0043). D10a-2: the desktop and HTML presentation of the same facts. Each step is pushed on its own approval. |
| G2 | **D10b (baseline freshness) designed in r3, authorized separately** after D10a-1 lands: three provenance sources, the `.fwsight.provenance` ELF section (`commit`, `dirty`, `config`), the (config, file name, toolchain) key, the verdict table, exit 7, migration 0010 (ADR-0044). |
| G3 | Out of D10: DWARF inline attribution and struct/union layout (D11 candidate; needs a `gimli` ADR and `-g` builds), soft-float callers (a call graph, outside the boundary), the RAM budget basis, `gate --record`, per-region budgets. |
| G4 | Constraints unchanged: Core synchronous, headless and dependency-free; no network; no backfill (DR1); Unknown never shown as zero; push only on explicit approval as an ordinary fast-forward. |
| G5 | Real-sample evidence from FalconFOC is committed as summaries, commands and hashes only; the builds are reproducible from its public commits `2a2f3b5` and `10858bc`. |
| G6 | **Next round, approved 2026-12-01 (session plan `zippy-chasing-gem`, after FalconFOC validated `33026df`).** Four steps, each on its own branch and push approval: (1) D10a-3, fragments pair across sides (ADR-0043 A1); (2) D10b as designed in G2 (ADR-0044); (3) D10c, the multi-image workflow, ADR-0045 design first, implementation approved separately; (4) a read-only D11 DWARF spike outside the workspace, a report and a draft ADR only. Not this round: caller analysis, buffer risk profiles, an IDE plugin, more trend visuals, toolchain cohorts without a real user. |
| G7 | **ADR-0045 approved and D10c-1 authorized, 2026-12-01.** The Owner's words in chat: "批准，开始 D10c-1". Scope as in ADR-0045 "Slices": `[[images]]` config and schema, `analyze --images` (with `--record --commit`), `diff --images --base-root`, the `images:1` envelope, text, `--summary-md` and `--markdown`, `configMismatch`, the ADR-0044 D3 amendment, `project doctor` image listing, docs. Implementation settled five points the design left open (the `unchanged` status, the portable `analysis:1` document, row freshness, `unreadable` on either side, store-failure wording), recorded in ADR-0045. D10c-2 (`gate --images`) and D10c-3 (the store as a base) are not authorized. |
| G8 | **D10c-2 authorized, 2026-12-01**, after D10c-1 reached `main` at `b586a6d` (CI run `46808225530`, 11/11). The Owner's words in chat: "Start D10c-2". Scope as in ADR-0045 "Slices": `gate --images [--baseline-root]`, one Gate per image with that image's budgets, per-image JUnit suites, the `images:1` schema's `gate` verb, and an `images` input for the GitHub Action. Implementation settled four points, recorded in ADR-0045 as *(D10c-2)*: an untouched image is judged with Core's zero growth (`compare_memory`); every image that was read is judged; `configMismatch` changes no Gate exit code; and run ids match the single-image Gate. D10c-3 is not authorized. |
| G9 | **D11 spike, 2026-12-01**, plan step 4 of G6, after D10c-2 reached `main` at `c3ef66b` (CI run `46825152814`, 11/11). The Owner's words in chat: "D11 spike". A throwaway `gimli` reader outside the workspace read the reporting project's `-g` LTO image: the `.bin` is byte-identical without `-g`; all 755 inline records resolve their origin; struct layout is exact for the record checked; `.debug_frame` covers 376 of 392 functions and equals `.su` on all 44 shared ones; about 29 ms and 6.6 MiB per parse ([evidence/D11-SPIKE](../evidence/D11-SPIKE/README.md)). Result: draft ADR-0046, PROPOSED. No dependency was added to the product. ADR-0046 and each D11 slice need their own approval. |
| G10 | **ADR-0046 approved and D10c-3 authorized, 2026-12-02**, after the D11 spike reached `main` at `c132b13` (CI run `46832222702`, 11/11). The Owner, asked whether to approve ADR-0046 and whether to authorize D10c-3, answered in chat: "都批准". ADR-0046 is BASELINE: the `gimli` dependency case, the bounds and the order. No D11 slice is authorized, and the dependency is not added until one is. D10c-3 scope as in ADR-0045 D8: `diff --images --base-from-store --base-commit`. Implementation settled four points, recorded in ADR-0045 as *(D10c-3)*: the key is the configuration name and the file name; unnamed builds are never a base; an image not compared is `noBaseline` with the base verdict, so the `images:1` schema is unchanged; several builds with the same bytes are read by the first build id. |
| G11 | **D11-1 authorized, 2026-12-02**, after D10c-3 reached `main` at `3b37a17` (CI run `46841151615`, 11/11). The Owner's words in chat: "开始 D11-1". Scope as in ADR-0046 P3 item 1: inline attribution from DWARF, with `gimli` 0.34.0 entering `firmwaresight-artifact` behind the `dwarf` feature, enabled by the CLI. Implementation settled the open questions it touches, recorded in ADR-0046 "D11-1 clarifications": the facts go into `diff:2` as an optional `inlining` object, `analysis:1` is unchanged, the desktop comes later, a stored build keeps no DWARF facts, and the bounds are explicit. D11-2 and D11-3 are not authorized. |
| G12 | **ADR-0043 A2 approved, 2026-12-02**, after D11-1 reached `main` at `d83350d`. D11-1's evidence found that a `-g` LTO build puts symbols in `.debug_*` sections, which entered the symbol comparison as `Added` rows of kind `Unknown`, most of them ambiguous. The Owner, asked whether to approve the A2 draft (the section's role is `Debug`; the diff schema stays major 2), answered in chat: "Approve A2". A2 is BASELINE: such symbols leave the comparison and are counted in an optional `excluded.debug`. A section that is only not allocated (`.spim`, `.export_exit`) keeps its symbols. The implementation slice is not authorized. |
| G13 | **D10a-4 authorized, 2026-12-02**, right after G12. The Owner, asked whether to authorize the A2 implementation slice, answered in chat: "Start A2 slice". Scope as in ADR-0043 A2 "Implementation": Core reads each side's section roles, `excluded.debug` in Core, the report (text, Markdown, HTML, JSON), the diff schema (optional key inside major 2) with a contract test, the desktop IPC and its line in both locales, and tests on `fixtures/elf/dwarf` from the CLI and from the store. Branch `feature/d10a-4-debug-symbols` from `main` `d83350d`. |
| G14 | **D11-2 authorized, 2026-12-03**, after D10a-4 reached `main` at `084627c` (CI run `46906596214`: 10 of 11 jobs passed; `Package macOS` was cancelled each time it waited for a hosted macOS runner, and the Owner chose not to rerun it again). The Owner's words in chat: "开始 D11-2". Scope as in ADR-0046 P3 item 2: struct and union layout from DWARF and a layout comparison between two builds. Implementation settled open question 2 and refined P2 on bitfields, recorded in ADR-0046 "D11-2 clarifications": types are matched by name alone, the facts go into `diff:2` as an optional `layout` object, `analysis:1` and the desktop are unchanged, and bitfields are exact to the bit. D11-3 is not authorized. |
| G15 | **D11-3 authorized, 2026-12-03**, after D11-2 reached `main` at `41db47a` and the fix for the yanked `pin-project-lite` at `1caafcb` (CI run `47108700872`: 11 of 11 jobs passed). The Owner's words in chat: "D11-3开始". Scope as in ADR-0046 P3 item 3: per-function frame size from `.debug_frame`, checked against GCC's `.su` where present, with a difference reported and not resolved; per function only, with no call graph and no stack depth. ADR-0046 "D11-3 clarifications" records what the implementation settled: the facts go into `diff:2` as an optional `frames` object; `analysis:1` and the desktop are unchanged; frames are read from `.debug_frame` whether or not `.debug_info` exists; and `.su` is read only by `analyze --su`. |
| G16 | **ADR-0047 approved and its implementation authorized, 2026-12-23**, step 2 of the plan drawn from how FalconFOC uses the tool. The Owner's words in chat: "Implement as drafted". Each of the ADR's three questions is answered as recommended: an entry binds the exact numbers; an accepted growth exits 0; the desktop and `release prepare` do not read the file. The push is not part of it. Implementation settled the points the ADR lists under "Implementation clarifications". Steps 3 (reserved memory as its own line) and 4 (source files after LTO, research only) are not authorized. |
| G17 | **ADR-0048 approved and its implementation authorized, 2026-12-23**, step 3 of the same plan. The Owner's words in chat: "Implement as drafted". Both of the ADR's questions are answered as recommended: the CLI only, and Keil's `STACK` and `HEAP` do not count. The push is not part of it. Implementation made the rule stricter and corrected one sentence about the store; the ADR lists both under "Implementation clarifications". Step 4 (source files after LTO, research only) is not authorized. |
| G18 | **ADR-0049 approved and its implementation authorized, 2026-12-24**, step 4 of the same plan. The Owner's words in chat: "Implement as drafted". All three of the ADR's questions are answered as recommended: a byte counts for the file it was written in; code from a header counts for the including file; only LTO partitions are split. The push is not part of it. The ADR lists what the implementation settled under "Implementation clarifications". |
