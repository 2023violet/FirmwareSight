# D10b: baseline freshness on the reporting user's real builds

ADR: [ADR-0044](../../09_ADR/ADR-0044-build-provenance-and-baseline-freshness.md). Decision record: `.ai/DECISIONS.md` G2, G6 step 2.

## Inputs

- **The builds.** Two FalconFOC builds, the same ones as [D10-LTO](../D10-LTO/README.md). They are reproducible from the open-source project's public commits, and only hashes are committed here.
  - `rom-default`, at commit `2a2f3b5eb6b98b728b70da48c189652e604c6381`: ELF `389807eb2c660613546753c5cf9c18398a34a2dfca9fe8ad5c1aee0e90fabfb1`.
  - `res-default`, at commit `10858bc40a648c928c3ad6735b1af9ec480e2c23`: ELF `0c519fc244f82bd87b3de33a37fc1ad052fce5f14dc14af372e05555fe0db10c`.
- **The provenance is added here, not by the project.** Those builds carry no provenance section; the project has said it will add the recipe to its CMake. Copies outside the project's tree were given one section each with `arm-none-eabi-objcopy --add-section`, as `docs/ci/provenance.md` describes:
  - `res-default`, dirty: `commit=10858bc…`, `dirty=1`, `config=res-default`. ELF `76624715c02c1b1dbfb3733684a2e2e5afcc986200ecbc4d8669f93f2b82d06b`.
  - `res-default`, clean: the same with `dirty=0`. ELF `cb27c9014415785cbe394c19346b3af522f8f7a110892276b6542e6f432f6531`.
  - `rom-default`: `commit=2a2f3b5…`, `dirty=0`, `config=rom-default`. ELF `c5a0a516c4db72e94233fb2763fad3ba69c7df343b8a5e283e57cad1a669a841`.
- **Outputs.** A debug build of `feature/d10b-freshness`; only hashes are committed:
  - case 1 text: `b09c4736bddf260bacd8127437b1091626cb7db28141c3932d7edcdd4a41e428`;
  - case 2 JSON: `5ffda22d040307beee62dd181b633a5657a79b0b6aa590c3e22d58351c76d211`;
  - case 3 text: `8821819b98a1b00b5349006e2838de0ac1f07f114720606da9bbd36af1a21d7a`.

  None of them contains a host path.

## Results

| Check (plan, "acceptance case") | Command | Result |
|---|---|---|
| The section costs nothing | `objcopy -O binary` of the plain, dirty and clean `res-default` | One `.bin`, `315b6c3c318a6af1…`, for all three. Flash 109,916 → 103,920 B and RAM unchanged against the plain pair. **PASS** |
| A dirty rebuild of `res-default` as the baseline | `diff dirty clean --base-commit 10858bc… --require-fresh-baseline` | Base **REVIEW**, on embedded evidence: "built with uncommitted changes". Exit 0. **PASS** (the near-miss the project caught by hand) |
| A baseline of the wrong commit | `diff rom clean --base-commit 10858bc… --target-commit 10858bc… --require-fresh-baseline --json` | Base **STALE**: "the image says it was built from commit 2a2f3b5…". Target FRESH. Exit **7**. **PASS** |
| No provenance | `diff rom-plain res-plain --base-commit 2a2f3b5… --require-fresh-baseline` | Base **UNKNOWN**: "cannot be proven". Exit 0, never FRESH. **PASS** |
| Six images per commit, four sharing a file name and `.comment` | Not on disk: the project's other images were built from uncommitted source and must not stand in for a commit | Covered by tests on the same shape:<br>- `provenance::tests::six_images_without_names_are_indistinguishable_not_inconsistent` and `…the_same_six_images_with_names_are_fresh`;<br>- CLI `unnamed_images_of_one_commit_are_indistinguishable_and_names_resolve_it`.<br>Configuration indistinguishable without a name, FRESH with one. **Covered, not measured** |

**Also seen.**
- With a section on both sides, the comparison lists `.fwsight.provenance` as one changed non-allocated section (18 → 19 changed sections).
- objcopy adds one SECTION symbol per side, which the symbol comparison excludes as bookkeeping (16 → 17).
- Every other count is unchanged.
- ADR-0044 records this under Consequences.

## Committed fixtures

`fixtures/elf/provenance/` (generator `scripts/gen_provenance_fixtures.py`) is `fixtures/elf/lto/nolto/firmware.elf` with a `clean`, `dirty`, `other` (another commit) or `malformed` (a prefix) section. `apps/cli/tests/provenance_cli.rs` asserts every verdict, exit 7 and the store rules through the shipped CLI.
