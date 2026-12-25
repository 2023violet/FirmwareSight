---
title: "Current Project Status"
doc_id: "FS-AI-NOW"
product: "FirmwareSight"
version: "0.6.0"
status: "CURRENT_INDEX"
owner: "Engineering"
last_updated: "2026-12-25"
---

# FirmwareSight Now

This file is overwritten, never appended. History lives in [archive/](archive/2026-10-14/INDEX.md). Read Git and Actions for the live HEAD before making any claim. The latest `main` below was verified on 2026-12-25; older SHAs are as recorded when each batch closed.

## Code and CI

- **Last integrated code:** `76b5c2c` (NEXT-46 export privacy and stale-result fixes, integrated by NEXT-47). [Actions #113](https://github.com/2023violet/FirmwareSight/actions/runs/38595778036): 10/10 Jobs and 10/10 Check Runs.
- **Later documentation-only commits:** `71978d8` (NEXT-47 evidence upload, [Actions #114](https://github.com/2023violet/FirmwareSight/actions/runs/38602220781) 10/10). The 2026-10-14 lean batch follows; read Git for its SHA and CI.
- **M1 first-use round:** on `main` at `6804ae7` (Actions #116, 10/10). Copy cut, drag-and-drop intake, Overview memory bars, Release step order, table scrolling, native dialog language, and six native-QA fixes. Evidence: [evidence/M1](../evidence/M1/README.md).
- **M2 object and library attribution:** on `main` at `04d800c` ([Actions #117](https://github.com/2023violet/FirmwareSight/actions/runs/38826237431), 10/10). GNU ld MAP object rows are stored per build (migration 0007) and shown on Analyze, Compare, Overview and CLI text; M1 leftovers F2, N1 and N2 are closed. `ADR-0033` is BASELINE. Three independent review rounds; dispositions in [06_DELIVERY/11](../06_DELIVERY/11_M2_OBJECT_ATTRIBUTION.md) §8. Local gate at `04d800c`: `check.py` 18/18, 0 SKIP.
- **Actions #118 on `81e1345` (docs only):** `Desktop UI (ubuntu-latest)` failed on attempt 1 and passed on attempt 2. The failure is L23's eighth instance, repaired test-only with a mutation proof; a green rerun alone would not have closed it. See [P5_KNOWN_LIMITATIONS](../P5_VALIDATION/P5_KNOWN_LIMITATIONS.md), last section.
- **Route after M2:** batches D2C, D3–D6 with entry conditions in [06_DELIVERY/12](../06_DELIVERY/12_POST_M2_ROUTE.md).
- **D2C (on `main` at `e4d7f8b`, Actions #120):**
  - `fwsight diff` text now escapes control characters from user files.
  - Automated native QA of the M2 screens: 11 cases, all PASS ([evidence/D2C](../evidence/D2C/README.md)).
  - Written but waiting on a person: the Pilot protocol (Owner approval), the V1 re-freeze request (not authorized), the human native-QA runbook (not run), and the ArmClang sample request (no samples yet).
- **R-series redesign (ADR-0034):** complete. R0–R3 reached `main` at `465fe5f` (Actions #125); R4–R7 at `e1faeff` (run `39086793226`, 10/10). The closeout adds the skip link and heading focus (Q6) and runs the window-minimum drag, a keyboard-only flow, an Explorer drop, 125%/150% content scaling and an accessibility-tree audit with real Windows input ([evidence/R7C](../evidence/R7C/README.md)). Left to a person: NVDA/Narrator listening, real system DPI.
- **D2C-R (local branch `docs/d2c-r`):** R4 decided (no silent backfill); human QA pack for the R7 build (NOT_RUN); Pilot materials for the R7 build (approved in principle, register 0); a Core section-ranking defect found and documented, not yet fixed ([06_DELIVERY/24](../06_DELIVERY/24_CORE_SECTION_RANKING_REVIEW.md)); a synthetic armlink sample cross-checked, armlink still `NOT_SUPPORTED`. See [06_DELIVERY/23](../06_DELIVERY/23_D2C_R.md).
- **Since D2C-R:** NEXT-CORE-01 (the section ranking admits only budget sections) is on `main` at `abace77`. OSS-01 (Apache-2.0, ADR-0035; automated QA for Q1, Q2 and Q8) and D4 (armlink MAP adapter, ADR-0036) are on `feature/oss-apache-2.0`.
- **Public releases:** v0.6.0 (`3f8fa7d`, first open-source release) and **v0.7.0** (`03a6211`, run `39128572913` 10/10, all six packages' attestations verified). v0.7.0 contains: armlink checked on two real Keil projects and compressed RW fixed (ADR-0036 A1, [evidence/D4-REAL](../evidence/D4-REAL/README.md)), repeated `RW_IRAM1` pairs by role (A2), signed build provenance in CI (ADR-0037). **v0.8.0** (release branch `release/v0.8.0` from `11756f2`, CI run `39141088031` 10/10 on `11756f2`) adds the IAR ILINK MAP for Arm (ADR-0038, nine real open-source builds in [evidence/D4-IAR](../evidence/D4-IAR/README.md)). **v0.9.0** (release branch `release/v0.9.0` from `3b5d34b`, CI run `42793951584` 11/11 on `3b5d34b`) adds the composition treemap and growth waterfall (ADR-0039), CI integration with JUnit, PR summary and a GitHub Action (ADR-0040), History trends with stored region usage (ADR-0041) and `fwsight analyze --record` (ADR-0042). **v0.10.0** (`d0c8552`, CI run `47238989813` 11/11, all six packages' attestations verified) adds LTO-aware comparison (ADR-0043), baseline freshness (ADR-0044), several images per commit (ADR-0045) and inlining, struct layout and frame sizes from DWARF (ADR-0046).
- **D12 step 2 (on `main` at `f897d5f`, not released):** `fwsight gate` counts a growth review accepted in `firmwaresight-accepted.toml` (ADR-0047). `tao` moved to 0.37.2 for RUSTSEC-2026-0717 (`8540527`).
- **D12 step 3 (on `main` at `ad793e0`, not released):** `analyze` and `diff` show the RAM a GNU ld script reserves as a line of its own (ADR-0048).
- **Since v0.10.0 (on `main`, not released), also performance** with identical output: MAP parsing, frame comparison and object lookups no longer scale quadratically (PERF-01, PERF-02), CI tool cache and damaged-input tests (PERF-03), and `diff` of large images with a third less memory (PERF-04). See the [changelog](../CHANGELOG.md).
- **D12 undotted rows (on `main` at `5915673`, not released):** object rows for input sections without a leading dot ([evidence/D12-UNDOTTED-ROWS](../evidence/D12-UNDOTTED-ROWS/README.md)). Builds stored earlier keep the gap.
- **D12 step 4 (on `main` at `7ed79a1`, not released):** `analyze` and `diff` split the LTO partition row by source file, for images built with `-g` ([ADR-0049](../09_ADR/ADR-0049-source-files-inside-lto-partitions.md)).
- **D12 LTO names (on `main` at `2803f37`, not released):** early-debug objects of a `-g` LTO build are no object rows, and History's Trends show LTO partitions as one object ([evidence/D12-LTO-DEBUG-TEMP](../evidence/D12-LTO-DEBUG-TEMP/README.md)).
- **D11 discarded functions at address 0 (branch `claude/keen-agnesi-71efb5`, not on `main`):** where code starts at address 0, the inlining figures and frame sizes no longer take in a function the linker discarded ([evidence/D11-DISCARDED-AT-ZERO](../evidence/D11-DISCARDED-AT-ZERO/README.md)).
- **Latest `main`:** `2803f37`. CI run `51751186304`: 11 of 11 jobs passed, both macOS jobs included. Read Git for anything later.

## Gates

| Gate | State |
|---|---|
| Code integration (NEXT-47) | PASS |
| Native desktop user acceptance | **PASS_WITH_LIMITS** (M1, automated driver; independent review); gaps listed in [evidence/M1](../evidence/M1/README.md); native drag-and-drop NOT_RUN |
| Open-source license | **Apache-2.0** (ADR-0035, 2026-10-18) |
| Public binary release | Direction approved (OS3); each release needs one Owner confirmation; binaries unsigned and disclosed |
| Signing | Build-provenance attestations (Sigstore, keyless; ADR-0037). Authenticode and Apple notarization wait for Owner credentials |
| Updater | NOT_AUTHORIZED |

## Open risks (must close before the first external Developer Preview, Private Beta or RC, whichever comes first)

- NEXT-44 AC24, NEXT-44 AC26, NEXT-45 AC20: rated PASS_WITH_LIMITS by the independent review of M1 and still open. Not yet observed: deny, confirm, failure and retry on a visual export; the English replace confirmation; recorded Tab order; a screen reader; 1440×900; the non-Owner profile and human operator the [deferred register](../NEXT47_VALIDATION/evidence/04_NEXT47_DEFERRED_NATIVE_QA.md) asks for. See [evidence/M1](../evidence/M1/README.md).
- Native drag-and-drop from Explorer: PASS with a real mouse drag from Explorer (R7C DND-D01, 2026-10-17).
- Screen-reader check: listening with NVDA/Narrator not run; the accessibility tree UI Automation reads was audited on four workspaces (R7C SCALE-S03).
- M2's desktop surfaces (Objects/Libraries tabs, Compare "By object and library", Overview "Latest comparison"): automated native QA only (D2C C2). The human pass in [the runbook](../evidence/D2C/HUMAN_NATIVE_QA_RUNBOOK.md) has not run.

## Compatibility boundary

GCC + GNU ld and Clang + GNU ld are verified cohorts. Keil (armlink) and IAR (ILINK) compiler output is **UNVERIFIED** as a cohort. The armlink MAP is **supported** since ADR-0036 (one synthetic same-origin sample, cross-checked, plus two real Keil projects in `evidence/D4-REAL`); the IAR ILINK MAP for Arm is **supported** since ADR-0038 (nine real open-source builds, ILINK 7.50–9.20, in `evidence/D4-IAR`; on `main` since `11756f2`). See [04_TECH/39](../04_TECH/39_ELF_TOOLCHAIN_INTEROPERABILITY.md).

## Protected local state

The Owner's `main` checkout follows the remote: on 2026-12-24 it was at `7ed79a1` with a clean tree. Move it only by fast-forward, and only with the Owner's approval. The desktop's own store is the Owner's data; no task opens or changes it.

## Active task

[ACTIVE_TASK.md](ACTIVE_TASK.md).
