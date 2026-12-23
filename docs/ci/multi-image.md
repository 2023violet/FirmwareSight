# Several images per commit

Many firmware projects build more than one image from one commit, for example a ROM and a RAM-resident build, each with and without link-time optimization. FirmwareSight can analyze and compare the whole set in one run (ADR-0045, `09_ADR/ADR-0045-multi-image-workflow.md`).

## 1. Declare the images once

List each image in `firmwaresight.toml`. Paths are relative to a build tree, not to one machine:

```toml
[[images]]
name = "rom-default"
elf = "build/rom-default/firmware.elf"
map = "build/rom-default/firmware.map"

[[images]]
name = "res-default"
elf = "build/res-default/firmware.elf"
map = "build/res-default/firmware.map"
```

- `name` is the image's configuration name. Use the same name in the image's own `.fwsight.provenance` (`config=`, see [`provenance.md`](provenance.md)), so a build that lands in the wrong slot is caught.
- `fwsight project doctor` lists the declared images and whether each ELF is present.

## 2. Analyze the set

```bash
fwsight analyze --images
fwsight analyze --images --image res-default        # only some entries
fwsight analyze --images --root out/                # the same layout under another tree
```

You get one table, Flash and RAM per image, then each image's own report. An image whose ELF is absent is listed as `missing`, and the run exits `3`. It is never dropped silently.

## 3. Compare against the previous build tree

Keep the previous commit's build tree (a CI cache, an artifact download, or a second checkout), and point `--base-root` at it:

```bash
fwsight diff --images --base-root ../baseline \
  --summary-md size.md --json > images.json
```

- Each image is compared with the file at the same relative path under `--base-root`.
- An image that is new in this commit is `noBaseline`. An image whose bytes did not change (a bootloader, say) is `unchanged`. Both pass.
- `size.md` is one PR comment for the whole set: one table row per image, then a section per image. It starts with `<!-- firmwaresight-summary -->`, so the Action's comment update keeps working.
- `images.json` is `urn:firmwaresight:schema:images:1`. Each compared row holds the exact `diff:2` document that `fwsight diff --json` prints for that image.

## 4. Record the set, and refuse a stale baseline

```bash
# after the build of commit $SHA
fwsight analyze --images --record --commit "$SHA"

# in the pull request
fwsight diff --images --base-root ../baseline \
  --base-commit "$BASE_SHA" --target-commit "$SHA" --record \
  --require-fresh-baseline
```

- `--record --commit` stores every image with its entry name as its configuration. Images that share a file name and toolchain stay distinguishable without a `--config` per image.
- With `--require-fresh-baseline`, the run exits `7` when any image's base is STALE: built from another commit, or carrying an embedded `config=` that names another image. Every requested output is written first.

### Or take the base from the store

When every build is recorded with `--commit`, the previous build tree does not have to be kept at all:

```bash
fwsight diff --images --base-from-store --base-commit "$BASE_SHA" --store fwsight.sqlite \
  --summary-md size.md --json > images.json
```

- Each image's base is the stored build of `$BASE_SHA` with that image's name and file name.
- When the store holds two different builds under one name, or only builds that carry no name, the image is not compared, and its row says why. FirmwareSight does not pick a base for you.
- On a CI runner, keep the store file between jobs (a cache or an artifact), as you would keep the build tree.

## 5. Run the Gate on every image

```bash
fwsight gate --images --baseline-root ../baseline --junit gate.xml --summary-md gate.md
```

- Each image gets its own complete Gate, with its own budgets: add `flash_budget` / `ram_budget` to an entry to override `[memory]` for that image only.
- Git and the Release Notes are checked once and shared, so `gate.md` prints them once, then each image's own findings.
- `gate.xml` has one test suite per image. An image that was not built is a suite with one `<error>`.
- An untouched image (same bytes in both trees) is judged with zero growth; a new one with growth unknown, which follows `on_unknown`.
- To accept one image's growth, add an entry that names it to `firmwaresight-accepted.toml` ([how](README.md#accept-a-growth-review)).

The composite Action does the same with `images: true`:

```yaml
- uses: 2023violet/FirmwareSight@main   # no published release has --images yet
  with:
    fwsight-path: ./fwsight             # a CLI built from main; with a release, set `version` instead
    images: true
    root: .
    baseline-root: ../baseline
    comment: true
```

With `baseline-root`, the Action also posts the per-image size comparison below the Gate block, in the same comment.

## Exit codes for a set

| Exit | When |
|---:|---|
| `3` | any image is `missing`, or `unreadable` on either side |
| `5` | `gate`: none of the above, and any image is BLOCK |
| `4` | `gate`: none of the above, and any image is REVIEW |
| `7` | `diff`: none of the above, `--require-fresh-baseline` was given, and any image's base is STALE |
| `0` | otherwise |
| `2` | a usage error, a config without `[[images]]`, or an unknown `--image` (checked before any work) |
| `6` | an export or the store could not be written |

As everywhere else, read the exit code, not the text.
