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

## D10c-2: `gate --images` on the same six images

Decision record: `.ai/DECISIONS.md` G8. Release build of `feature/d10c2-gate-images`. The trees and images are the ones above.

**The config.** A scratch `firmwaresight.toml` in the same layout:
- `[memory]` 131,072 B Flash and 32,768 B RAM;
- `[diff]` review thresholds of 4,096 B Flash and 2,048 B RAM;
- `require_release_notes = false`;
- one per-image budget: `rom-persist` `flash_budget = 114688`. It was chosen below that image's real 115,532 B to show a per-image budget at work. It is not the project's budget.

The project directory is not a Git repository, so `git.clean` is UNKNOWN for every image, and with `on_unknown` that is REVIEW.

| Check | Command (from the scratch tree) | Result |
|---|---|---|
| One Gate per image | `gate --images --project proj-gate --root target --baseline-root base` | Six rows. `res-default` is `ok`, the other five `unchanged`. Verdicts are REVIEW ×5 and BLOCK ×1 (`rom-persist`, `memory.flash_budget`: 115,532 B over its own 114,688 B). Exit **5**, 857 ms. **PASS** |
| The per-image budget judges that image only | same | Only `rom-persist` has a budget finding. The other five pass under `[memory]`'s 131,072 B. **PASS** |
| An untouched image is judged with zero growth | same | The five `unchanged` rows: `diff.growth` PASS against their own bytes (`baseline_snapshot_id` set). **PASS** |
| Growth is real where the image changed | same | `res-default` against `rom-default`: Flash −5,996 B and RAM −8,096 B, so `diff.growth` PASS. **PASS** |
| A row's document is the single-image Gate document | `gate --images … --json` vs `gate --project proj-gate --artifact target/…/res-default… --map … --baseline base/…/res-default… --baseline-map … --json` | The `res-default` row's `document` equals the single `gate --json` output: the same run id, compared as parsed JSON, **True**. The single run exits 4, its own verdict. **PASS** |
| No baseline tree | `gate --images --project proj-gate --root target` | `diff.growth` UNKNOWN → REVIEW for every image, as `gate` without `--baseline`. Exit 5 (`rom-persist`). **PASS** |
| Project-wide findings once | `--summary-md` | One `<!-- firmwaresight-summary -->` block: the six-row table with verdicts, one "Project-wide" table (`git.clean` UNKNOWN), then one `#### rom-persist` section with its budget finding and run id. **PASS** |
| One JUnit suite per image | `--junit` | Six `<testsuite>` elements named `FirmwareSight release Gate · <name>`, all with `errors="0"`. **PASS** |
| Deterministic, no host path | the JSON run twice; a grep of every output | The two JSON runs are byte-identical, and no output names a user, scratch or drive path. **PASS** |
| The Action's run step | `action.yml`'s run step, executed locally with `FS_IMAGES=true`, `FS_ROOT=target` and `FS_BASELINE_ROOT=base`, with the GitHub variables pointed at scratch files | `verdict=BLOCK`, `exit-code=5`. One marker in the job summary: the Gate block, then the per-image size block. With a seventh, unbuilt entry added: `verdict=ERROR`, `exit-code=3`. The size block is still kept, with a warning that the comparison exited 3. **PASS** |

**Covered by tests rather than measured here** (`apps/cli/tests/images_cli.rs`):
- a missing image with exit 3 and a JUnit `<error>`;
- a new image (`noBaseline`) judged with growth unknown;
- the usage errors;
- BLOCK outranking REVIEW with an image budget.

| Output | SHA-256 |
|---|---|
| gate text | `07554121329fcf0ae80a374842d06a486d338b65fe11b00655d4f8ce2fcc358c` |
| gate JSON (two runs) | `98ad5b0722314b0c2495efb3eec0bffa9f9e3abcf51115821bd86731f9416e95` |
| gate JUnit | `0ca9ca5ce5ee3ebe1d73ae8485a115cb1d9cfcae1c4511cbad86c59d029821bb` |
| gate summary Markdown | `b09ed7bba208a442ac529a842efdd31086925e0d75fdaa3a064a6cc1061df96f` |
| gate text without a baseline tree | `82219ac0402151fea30d775464354ee3352afac1dbd6ba7e78e8e4f7481e5361` |
| single `res-default` gate JSON | `728927f7c288f160c3a0e043ac9bc0104a2d83ba8b028c1da1f88984b3650e60` |

## D10c-3: the base from the store, on the same six images

Decision record: `.ai/DECISIONS.md` G10. Build: a release build of `feature/d10c3-store-base` (`fwsight.exe` SHA-256 `b2b9435429797c40c5f158aa31758a0f1f69e55d952ecf5359dcfbdf8c9018c6`). Every store below is a new scratch file. The desktop's store was not opened, and it hashed the same before and after.

The base tree was recorded first with `analyze --images --record --commit 10858bc0000000000000000000000000000000e1`, a synthetic id as above. Then the base tree was moved aside, so the store run could not read it.

| Check | Result |
|---|---|
| Six images, base from the store | `diff --images --base-from-store --base-commit E1`: exit 0, 302 ms, no file of the base tree read. Five rows `unchanged`, each with base FRESH on declared evidence. stderr names each stored base by SHA-256. **PASS** |
| Same rows as the base-tree run | The five `unchanged` rows are identical, field for field, to `--base-root` with the same store and commit. **PASS** |
| `res-default` in that run | `noBaseline`: "the store holds no build of commit … named `res-default` with this file name". In this layout, the base tree's `res-default` slot holds `rom-default`'s exact bytes (the D10a pair). Recording kept the first name given to those bytes, `rom-default`, and said so on stderr ("recorded earlier with other values; the earlier record is kept"). One set of bytes has one declared name per commit, so FirmwareSight does not take another image's build as this one's base. **Expected** |
| The same pair, named `res-default` | Recording only `res-default` from the base tree into a fresh store, then comparing: `ok`, Flash 109,916 → 103,920 B (−5,996), base FRESH. The diff document equals the `--base-root` document except in one field: the stored base has no region spans, with the reason "a stored build keeps per-region totals, not the section intervals a span is derived from" (ADR-0043 D5). That limit predates this change. **PASS** |
| Two builds under one name | That store, after `res-default` from the target tree was also recorded under E1: `noBaseline`, base INCONSISTENT, "the store holds 2 builds … with different bytes; FirmwareSight does not pick one". Exit 0 under `--require-fresh-baseline`, because INCONSISTENT is not STALE. **PASS** |
| Deterministic | Two runs of the six-image store comparison: the same JSON bytes. **PASS** |
| No host path | The JSON outputs name no drive or user directory. **PASS** |

**Covered by tests rather than measured here** (`apps/cli/tests/images_cli.rs`): a base read with its tree deleted; no stored build; configuration indistinguishable from an unnamed build; the usage errors (`--base-from-store` without `--base-commit`, with `--base-root`, or without `--images`).

| Output | SHA-256 |
|---|---|
| six images, base from the store, JSON (two runs) | `807c2d9e5e145e26f1b5329d1c029abc5cc520728571177d5fbc5803a4f5efd4` |
| six images, base tree, same store, JSON | `ac0f889b1b4d0c73703668f1baccfe2295b183bf5b35fa44e243a44f694a14f8` |
| `res-default`, two builds under one name, JSON | `29e5d1b72a199d17190fc0a184bb493882011937a7244beaf2d93d0a8493c40f` |
