---
title: "ADR-0047: Accepted growth in the CLI Gate"
doc_id: "FS-ADR-0047"
product: "FirmwareSight"
version: "0.10.0"
status: "BASELINE"
owner: "Engineering"
last_updated: "2026-12-23"
---

# ADR-0047: Accepted growth in the CLI Gate

## Status

**BASELINE** (2026-12-23). The Owner asked for the draft in chat ("Draft the ADR"), then approved it and its implementation ("Implement as drafted"), which takes the recommended answer to each of the three questions below. It extends ADR-0023's review acceptance and `04_TECH/27_GATE_STATE_SEMANTICS.md` to the CLI. "Implementation clarifications" records what the code settled.

## Context

- **A growth review cannot be closed from the command line.** `diff.growth` answers REVIEW when a build grows past `[diff]`'s threshold, and tells the reader to "accept the review with a reason". Only the desktop's Release page can do that. `fwsight gate` keeps exiting 4 on the same two builds, whoever has looked.
- **The reporting project (FalconFOC) uses the CLI only, and has met this three times.** It wrote each acceptance in its maintenance log, noting twice that the Gate has no file for it and will answer REVIEW again.

| Accepted | Side over | Growth | Threshold |
|---|---|---|---|
| 2026-12-15 | Flash 122,760 → 124,008 B | +1,248 B | 1,024 B |
| 2026-12-15 | RAM 14,956 → 21,116 B | +6,160 B | 512 B |
| 2026-12-19 | Flash | +2,504 B | 1,024 B |

  - `fwsight` 0.10.0 gives the first two again from the kept images, and `diff.growth` is the only open finding in both.
  - The project will not raise the threshold instead, and is right not to: that would let the next growth of that size through unseen.
- **Core can already count an acceptance.** `GateEvaluation::aggregate_with_acceptances` takes finding ids. The finding keeps its REVIEW, and only the aggregate moves. What is missing is an input for the CLI.
- **A finding id cannot be that input.** It is `<run id>#<rule>`, and the run id covers the Git HEAD and dirty state. Measured on the first case: one more commit with an unrelated file, the same two images, and the run id changed. A committed record that named a finding id would be void because it was committed. A commit id fails the same way, and so does the image's SHA-256 when the image names its own commit (ADR-0044 D2).

## Decision

### D1. A file beside the policy

`firmwaresight-accepted.toml`, next to `firmwaresight.toml`, optional:

```toml
schema_version = 1

[[accepted]]
rule = "diff.growth"
flash = { base = 122760, target = 124008, threshold = 1024 }   # +1248 B
by = "Project owner"
date = "2026-12-15"
reason = "UART P1/P2: version and table fingerprint, batch read, telemetry push"
```

- `fwsight gate` reads it when it is there. There is no flag. Without the file, the exit code and every output are as today, except one sentence (D4).
- **A file of its own, not a table in `firmwaresight.toml`:**
  - a project can require another reviewer for it (`CODEOWNERS`) than for the policy;
  - the desktop rewrites `firmwaresight.toml` on save and drops its comments;
  - an acceptance is not policy, so the policy fingerprint does not move.

### D2. What an entry accepts

An entry accepts the run's `diff.growth` finding when all of this holds:

- the finding's state is REVIEW;
- the entry names exactly the sides that are over their threshold: `flash` (nonvolatile), `ram` (runtime RAM), or both;
- for each of those sides, `base`, `target` and `threshold` are the run's own numbers, to the byte.

What follows from that:

- **One more byte of growth is a new review.** So is another base, or an edited threshold.
- **A side below its threshold does not matter.** In the second case above, Flash moved by 8 B between two measurements while RAM did not. The entry would have held.
- **It retires itself.** Once the change is merged, the next comparison has another base and the entry matches nothing. It can stay as a record or be removed.
- **It says nothing about content.** Two different changes with the same base, target and threshold match the same entry. The finding is about those numbers and nothing else, so accepting it can cover no more. The entry's reason and the change under review are where content is judged.

### D3. What it can never do

- **Only `diff.growth`.** Another `rule` is an error. `evidence.unknown_review` can also be REVIEW, but it asks a person to look at missing evidence, and nobody has needed to accept one.
- **Never UNKNOWN, never BLOCK.** Growth with no baseline or on partial evidence is UNKNOWN and stays so. A budget overrun blocks whatever is accepted.
- **Never the finding.** Its state stays REVIEW in every output (ADR-0023).
- **`fwsight` never writes the file.** On an unaccepted growth review it prints an entry with the numbers filled in and `by`, `date` and `reason` empty, on stderr. An entry with an empty field is an error, so pasting it without filling it in accepts nothing.

### D4. Outputs and exit code

- **Exit code.** It follows `aggregate_with_acceptances`: 0 when the accepted growth was the only thing open, 4 when another review is, 5 when anything blocks. With `--images`, the worst image decides, as today.
- **Every output names the acceptance:** who, when and why, beside a finding that still says REVIEW. A verdict never reads as a plain PASS:

| Output | With an accepted review |
|---|---|
| Text, `--markdown`, `--summary-md` | the verdict line says `PASS after 1 accepted review`; the finding is listed as REVIEW with "accepted by … on …: reason" |
| `--json` | `gate-results:1` gains `extensions.acceptance`: the disposition, and each accepted finding with `by`, `date` and `reason`. `overall_effective_severity` keeps its meaning, the aggregate without acceptances |
| `--junit` | the case stays skipped, and its message names the acceptance |

- **The run id does not move.** An acceptance is not a fact the rules read.
- **One sentence changes for everyone:** the text report's "Next" says today that a REVIEW is accepted in the desktop's Release page. It will name the file too.
- **Entries that match nothing** are counted in one `diagnostics:` line and change nothing else.

### D5. Several images

- An entry takes an optional `image`, the `[[images]]` name.
- `gate --images` applies an entry only to the image it names. An entry without `image` accepts nothing there, so one entry cannot cover two images by accident.
- `gate --artifact` knows no image name and applies only entries without one.

### D6. A file that cannot be read in full is an error

- Exit 2, before any image is read, for: a TOML or type error, an unknown `schema_version`, an unknown key, an empty `by`, `date` or `reason`, a `date` that is not `YYYY-MM-DD`, no side at all, a target that is not above its base by more than the threshold, two entries accepting the same thing, more than 64 entries, or more than 64 KiB.
- **An unknown key is an error here, and a warning in `firmwaresight.toml`.** A later version may add a key that narrows an entry. An older `fwsight` that ignored it would accept more than was meant.
- A `fwsight` older than this decision does not read the file and answers REVIEW, which is safe.

### D7. Who accepted is a claim

- `by`, `date` and `reason` are **Declared** (AGENTS.md §8). `fwsight` cannot check them and says "declared".
- ADR-0023 asks for an immutable audit record. The desktop's record is immutable because the store refuses to change it. Here Git is that record: who committed the entry, and who approved the change.
- An entry works before it is committed, so that a person can try it. When the workspace has uncommitted changes, a `diagnostics:` line says the acceptance may not be in Git.
- **Whoever can change this file can turn REVIEW into exit 0.** The same person can already raise the threshold in `firmwaresight.toml`. The difference is that this change names the growth, the person and the reason. A project that wants a second person protects both files; the CI guide will say so.

### D8. What does not change

- **The desktop and `release prepare` do not read the file.** A release bundle takes its acceptances from the desktop's stored record, with a run and a time of day. The same build can therefore exit 0 in `gate` and still wait for an acceptance before a bundle. Joining the two is a separate decision, for when a project needs it.
- No database change, no new dependency (`firmwaresight-project` reads TOML already), no network, no capability change.

## Where it lives

- **Core** compares an entry with the run's growth facts and thresholds, and returns the finding ids that are accepted. The CLI and the reports never compare numbers.
- **`firmwaresight-project`** reads and validates the file.
- **`firmwaresight-report`** prints the acceptance.
- **The CLI** connects them and maps the disposition to the exit code.
- A schema, `schemas/project-accepted.schema.json`, with a contract test.

## Implementation (one slice)

Done when:

1. The two kept FalconFOC pairs exit 0 with their entry and 4 without it, with the same run id and the same finding.
2. One byte more in `target`, another `base` or another `threshold` gives exit 4 again.
3. A budget overrun with accepted growth exits 5. Growth without a baseline exits as today with any entry in the file.
4. Flash and RAM both over, with an entry for one of them, exits 4.
5. `--images`: an entry for one image does not accept another's equal numbers.
6. Every error in D6 exits 2, and no input panics.
7. Without the file, every CLI case of the comparison set prints the same bytes as before, but for the one sentence in D4.
8. The GitHub Action reports PASS with the acceptance in its summary.
9. The CLI spec, the config spec, `04_TECH/27`, the CI guide and the changelog describe it.

## Implementation clarifications

- **Two sentences change for everyone, not one (D4, criterion 7).** The Markdown report's Limits said an acceptance counts "only in the desktop record". That is no longer true, so it names the file as well. Every other byte of `gate`'s outputs is as before without the file. stderr gains the entry to complete (D3).
- **Criterion 1's "same run id" is for the same Git facts.** Adding the file to a clean workspace makes it dirty, and committing it moves HEAD. Either one moves the run id, as any edit does, and the entry still holds.
- **Where the next step was.** An accepted finding shows who accepted it in place of its next step, in text, Markdown and JUnit. The JSON finding is unchanged.
- **JUnit** also gains a `firmwaresight.disposition` property when a review is accepted. `firmwaresight.verdict` keeps its meaning.
- **`extensions.acceptance`** is `disposition`, `basis` (always `declared`) and `accepted[]` (`finding_id`, `rule_id`, `by`, `date`, `reason`). It is absent when nothing is accepted.
- **The Git notice (D7)** also appears when the workspace's Git state is unknown. A file that `.gitignore` hides leaves the workspace clean, so the notice cannot see that case; the CI guide says not to ignore it.
- **`image`** must be a valid image name. One that `[[images]]` does not declare matches nothing and is counted, like any other entry that does not apply.
- **`date`** may also be TOML's own date, `2026-12-15` without quotes. It must be a day that exists.
- **Empty (D3, D6)** means without a letter or a digit in any script, so a zero-width or control character is not a name or a reason.
- **What the file says is escaped wherever it is shown**, in the errors too: control, bidirectional and zero-width characters never reach a terminal, a log or a report raw. JSON keeps the text as written.
- **The summary (D4)** cuts `by` and `reason` to 120 characters each, as it cuts a finding's summary.
- **Error codes:** `ERR-CONFIG-7009` when the file is there and the system will not let it be read, a link to a missing file included; `ERR-CONFIG-7010` for everything else in D6, a directory in its place included.

## Questions for the Owner

All three were answered as recommended (2026-12-23).


1. **Exact numbers, or a ceiling?** The draft binds the exact target. The alternative accepts the growth *up to* the target from the same base, so a branch that shrinks or wobbles keeps its acceptance. It asks less often, and it also passes sizes nobody has seen. **Recommended: exact.** The three real acceptances were each given once, at the end of the work.
2. **Exit 0 after an acceptance?** Keeping 4 and only printing the acceptance would change no exit code, and would leave the problem as it is. **Recommended: 0.**
3. **The desktop and the release bundle stay out?** **Recommended: yes**, until a project that releases bundles asks.

## Alternatives rejected

- **A flag such as `--accept-growth`:** it leaves no record, and a CI script would carry it forever.
- **Raising the threshold for one change:** the next growth of that size passes unseen.
- **`gate --record` with acceptances in the store:** excluded earlier (`.ai/DECISIONS.md` G3), and a CI machine has no store that lasts.
- **An expiry date:** the base already retires an entry, and a verdict that changes with the calendar cannot be reproduced.
- **Binding the image's SHA-256:** committing the entry changes the SHA-256 of an image that names its commit.
