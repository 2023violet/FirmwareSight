# FirmwareSight in CI

FirmwareSight runs in your pipeline the same way it runs on your machine:
- **Local:** the binary reads the build and its MAP, and writes files. It opens no network connection.
- **The wrapper:** only the wrapper (the GitHub Action below, or your own script) downloads the CLI and posts comments.

Background: ADR-0040 (`09_ADR/ADR-0040-ci-integration-junit-summary-action.md`), and the "CI exports" section of `04_TECH/07_CLI_SPEC.md`.

## What to read: the exit code

| Exit | Meaning | Typical CI handling |
|---:|---|---|
| `0` | Gate **PASS**, or the only open review is a growth the project has [accepted](#accept-a-growth-review) | pass |
| `4` | Gate **REVIEW**: a person owes a decision | fail, or allow with `fail-on: block` |
| `5` | Gate **BLOCK** | fail |
| `2` | usage or `firmwaresight.toml` error | fail (fix the job) |
| `3` | the artifact or MAP could not be read | fail (fix the build) |
| `6` | an export could not be written (for example, the file already exists) | fail (use a fresh path) |
| `7` | `diff --require-fresh-baseline`: the base build is STALE against `--base-commit` (with `--images`: any image's base) | fail (rebuild the baseline) |

Never decide by parsing the text output: the exit code is the contract.

## Files for people

- `fwsight gate … --junit gate.xml`: one test case per Gate rule.
  - BLOCK is a failure.
  - REVIEW is skipped as "needs review", or as "accepted by …".
  - N/A is skipped as "not applicable".
  - GitHub (through a JUnit reporter action), GitLab (`artifacts:reports:junit`) and Jenkins (`junit`) all read it.
- `fwsight gate … --summary-md gate.md` and `fwsight diff … --summary-md size.md`: short Markdown blocks for a PR comment or `$GITHUB_STEP_SUMMARY`. Each starts with `<!-- firmwaresight-summary -->`.

Exports never replace an existing file, so write them to a fresh directory on each run.

## Accept a growth review

When a build grows past `[diff]`'s threshold, `fwsight gate` exits `4` until a person has accepted it. To accept it from the command line (ADR-0047):

1. Run the Gate. stderr shows the entry to add, its numbers filled in.
2. Paste it into `firmwaresight-accepted.toml`, beside `firmwaresight.toml`, and fill in `by`, `date` and `reason`. An empty field is an error.
3. Commit it with the change it accepts.

```toml
schema_version = 1

[[accepted]]
rule = "diff.growth"
flash = { base = 122760, target = 124008, threshold = 1024 }   # +1248 B
by = "Project owner"
date = "2026-12-15"
reason = "UART P1/P2: version and table fingerprint, batch read, telemetry push"
```

- **It accepts those numbers and no others.** One more byte, another baseline or another threshold is a new review. After the merge the next comparison has another base, so the entry matches nothing. Keep it as a record or delete it.
- **The Gate then exits `0`**, or `4`/`5` if anything else is open. Every report still lists the finding as REVIEW, with who accepted it, and the verdict reads `PASS after 1 accepted review`.
- **With `--images`**, each entry names its image: `image = "res-default"`. An entry without one accepts nothing there.
- **Whoever can change this file can turn a REVIEW into a pass**, in the same pull request that grows the image. They can also raise the threshold in `firmwaresight.toml`. If a second person must agree, protect both files, for example with `CODEOWNERS` and required reviews. FirmwareSight does not check who `by` is.
- **`by` and `reason` appear in the PR comment** as you wrote them, cut to 120 characters each. GitHub turns an `@name` there into a mention that notifies that account, so write a plain name if you do not want one.
- **Keep the file in Git.** Its history is the record of who accepted what. Do not put it in `.gitignore`.
- A release bundle does not use this file: `release prepare` still answers REVIEW, and the desktop's Release page accepts it there.

## The Action's PR comment

- **One per pull request.** The Action updates its own earlier comment, the one by a bot that starts with the marker. A second invocation in the same PR (for example a matrix of targets) updates that same comment.
- **Fork pull requests:** the token is read-only, so no comment is posted. The step prints a warning, and the job summary still shows the result. `fail-on` alone decides whether the job fails.

## Recipes

- [`github-actions.yml`](github-actions.yml): the composite Action with a baseline from the target branch, the job summary and one PR comment.
- [`gitlab-ci.yml`](gitlab-ci.yml): the CLI in a GitLab job, with the JUnit report shown in the merge request.
- [`pre-push`](pre-push): a Git hook that runs the Gate before every push.
- [`provenance.md`](provenance.md): embed the commit in the image (GNU make, CMake, objcopy) and stop a comparison against a stale baseline.
- [`multi-image.md`](multi-image.md): declare every image of a commit once, then analyze, compare, record and Gate the whole set in one run (the Action's `images: true`).
