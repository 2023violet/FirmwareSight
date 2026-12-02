# D10c-1: the multi-image workflow on the reporting user's real images

ADR: [ADR-0045](../../09_ADR/ADR-0045-multi-image-workflow.md). Decision record: `.ai/DECISIONS.md` G6 step 3, G7.

## Inputs

- **Six FalconFOC images, one layout.** These are copies of the six build directories the project produces per commit. They were read from the project's worktree, which was not written to. All six share the file name `falconfoc-v2-at32f415.elf`. Only hashes are committed here.

  | Entry | ELF SHA-256 |
  |---|---|
  | `rom-default` | `389807eb2c660613546753c5cf9c18398a34a2dfca9fe8ad5c1aee0e90fabfb1` (commit `2a2f3b5`, as in [D10-LTO](../D10-LTO/README.md)) |
  | `rom-persist` | `1db99497e888b583c56bba64b6df739c586e00c4403841d42bc7f34a8b9d4432` |
  | `rom-exp-lto` | `6b4e90d470ab77071f8a72de3f0db852832166a6af16404f9429bf5dc7e350cd` |
  | `rom-exp-lto-persist` | `ca59392b179776897ab550bd85b1157bd61cae63323da677975993de7c8397c2` |
  | `res-default` | `0c519fc244f82bd87b3de33a37fc1ad052fce5f14dc14af372e05555fe0db10c` (commit `10858bc`, as in [D10B](../D10B-FRESHNESS/README.md)) |
  | `res-persist` | `81d0727646a842f9fdec64be55850ca570c190bde648db2c71e09689fbf046ea` |

- **What these images are not.** Only `rom-default` and `res-default` are known builds of a public commit. The other four were built from source that was not committed (D10B, "Inputs"). Here they exercise the layout only: six slots, one file name, real sizes. They are not presented as builds of one commit.
- **The trees.**
  - Target tree: the six images, each at `build/<entry>/`.
  - Base tree: the same six, except that `res-default`'s base is `rom-default`, the D10a pair. So five images are unchanged and one changes.
  - A `firmwaresight.toml` declares the six `[[images]]` entries with their MAPs.
- **The declared commit is synthetic.** `--commit 10858bc0000000000000000000000000000000aa` is a made-up id, used only to show that recorded names resolve the configuration key. It says nothing about which commit built the images.
- **Build.** A release build of `feature/d10c-multi-image`. All stores were scratch files; the desktop's store was not opened.

## Results

| Check | Command (from the scratch tree) | Result |
|---|---|---|
| The set analyzes in one run | `analyze --images --project proj --root target` | Six `ok` rows, exit 0, 461 ms. Flash/RAM: 109,916/22,132 · 115,532/22,276 · 95,008/15,388 · 99,392/15,516 · 103,920/14,036 · 109,264/14,180 B. **PASS** |
| The set compares in one run | `diff --images … --base-root base` | Five `unchanged` rows and `res-default` `ok`: Flash ▼5,996 B, RAM ▼8,096 B, the D10a figures. Exit 0, 186 ms. **PASS** |
| A row's document is the single-image document | `diff --images … --json` vs `diff base/…/res-default… target/…/res-default… --json` | The `res-default` row's `document` equals the single `diff --json` output: compared as parsed JSON, **True**. **PASS** |
| The analyze document is portable | `analyze --images … --json` | `verb: analyze`. Every row's `document` is `urn:firmwaresight:schema:analysis:1`. **PASS** |
| One PR comment for the set | `diff --images … --summary-md` | One block under `<!-- firmwaresight-summary -->`: a six-row table, then a `#### res-default` section. Its largest Flash mover is `LTO partitions` ▼5,970 B. **PASS** |
| Names resolve the configuration key | `analyze --images --record --commit <synthetic> --store S`, then `diff --images … --store S --base-commit <synthetic> --target-commit <synthetic> --json` | Six builds recorded. No "configuration indistinguishable" verdict. All six images are FRESH on both sides, with the freshness carried in the row for the five `unchanged` rows. With `--require-fresh-baseline`: exit 0. **PASS** |
| No host path | grep of every output for user, scratch and drive paths | None found. **PASS** |

**Covered by tests rather than measured here** (no real image is missing, unreadable or mislabelled):
- `missing` and `unreadable` (exit 3);
- `configMismatch` (exit 7 under `--require-fresh-baseline`);
- `noBaseline`;
- the usage errors.

These are in `apps/cli/tests/images_cli.rs`, using the committed `fixtures/elf/lto` and `fixtures/elf/provenance` images.

## Output hashes

| Output | SHA-256 |
|---|---|
| analyze text | `b2903c143eb2e3d65bcfc52db803c93a530cb3dc73f939187f4addf6e361867d` |
| analyze JSON | `a38be7e93513a18a3fd7bff919b59a1b5458cba5a1259a1ed0691c64a2476e60` |
| diff text | `dbf26b7e0aca7e83f074b5d147ec24fce1e286ae989584ff08c3355f177d67e8` |
| diff JSON | `71989d6350ad531ba1101d1a9aa0052f34d9f7971631930c8eb6fef4d31a8415` |
| diff summary Markdown | `b4bed7c69cdd667d077cc0bb5d1b07c0cbf5900a460b218bd7ec607c92105ba5` |
| single `res-default` diff JSON | `71cf9132de220ea6f335c00baf7515a2093e13eac07df3d6539b37735d01bb64` |
| diff JSON with freshness | `e531784468c4f99fac62bc95f2b0ec0b2e1f0671bc97cd49ccbd258cd9922e59` |

Two runs of the same commands, before and after the row-freshness change, gave the same diff JSON and summary hashes. Without `--base-commit` no freshness is written, so the output is deterministic.

## Seen, not changed

- **`res-default`'s base still comes out FRESH.** Its bytes are `rom-default`'s, and the store recorded them under the name `rom-default`. This is the defined behavior: `configMismatch` (ADR-0045 D5) rests only on the image's own embedded `config=`, and these images carry none. Flagging a store-declared name that differs from the slot would be a semantic change, so it is left as a candidate for the Owner.
- **The store is keyed by snapshot, not by ELF bytes.** A build recorded without its MAP and assessed with it reads as a different build (UNKNOWN). ADR-0044 D4 says records are "keyed by its bytes". This predates D10c and is reported as a follow-up. It does not affect `--images`, which records and assesses with the same declared MAP.
