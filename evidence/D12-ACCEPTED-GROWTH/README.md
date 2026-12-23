# D12 step 2: accepted growth in the CLI Gate (ADR-0047)

Authorized by the Owner in chat on 2026-12-23 ("Implement as drafted"). FalconFOC gates its builds with `fwsight gate` and had no way to record that a person had accepted a growth review: the exit code stayed 4, and its commits explained why.

## The two real reviews, replayed

FalconFOC's kept images and its own policy (Flash threshold 1,024 bytes, RAM 512). The old binary is `main` at `0191ca9`.

| Growth the project accepted | Old | New, no file | New, with the completed entry |
|---|---|---|---|
| Flash 122,760 to 124,008 (+1,248) | exit 4 | exit 4 | exit 0, finding still REVIEW |
| RAM 14,956 to 21,116 (+6,160) | exit 4 | exit 4 | exit 0, finding still REVIEW |

Each entry was the one `gate` printed, with `by`, `date` and `reason` filled in. The run id was the same with and without the file.

## The ADR's criteria

| Criterion | Result | Where |
|---|---|---|
| 1. A matching entry exits 0; same run id and findings; without the file, exit 4 | PASS | `accepted_cli.rs`; the table above |
| 2. One byte, another base or another threshold exits 4; an entry that would accept nothing is an error | PASS | `accepted_cli.rs`, `accepted/tests.rs` |
| 3. A budget overrun exits 5; no baseline is unchanged | PASS | `accepted_cli.rs` |
| 4. Both sides over and one named exits 4 | PASS | `accepted_cli.rs`, `growth_review.rs` |
| 5. `--images`: only the image an entry names | PASS | `accepted_cli.rs` |
| 6. Every D6 error exits 2 before an image is read | PASS | `accepted_cli.rs`, `accepted/tests.rs`, `accepted_schema_contract.rs` |
| 7. Without the file, output differs only where the ADR says | PASS | the comparison below |
| 8. The Action reports PASS for exit 0 and its summary names the acceptance | PASS, script only | the gate step of `action.yml` run locally on a real pair; not run on GitHub |
| 9. Full gate, tests, real builds, independent review, CI | see below; CI not run | |

**Comparison without the file.** 396 runs of the old and new binaries over the 31 fixture images, 14 kept FalconFOC builds and `--images`, with four policies: exit code, stdout (text or JSON), Markdown, summary, JUnit and stderr. Every difference is one of the two sentences that now name the file, or the entry printed on stderr for an open growth review. It was run again after the review's fixes, with the same result.

## Independent review

A reviewer who had not written the code tried to reach an exit code the ADR forbids, with about 45 malformed files and the numbers at their limits. None did, and nothing panicked. What it found:

| Finding | Result |
|---|---|
| Text from the file reached stderr raw in the errors, so a pull request could write terminal sequences to a CI log | Fixed: escaped, with a test |
| A `by` or `reason` of only zero-width, control or blank filler characters was not "empty" | Fixed: a letter or a digit is required |
| JUnit showed bidirectional and zero-width characters raw | Fixed: escaped for the acceptance |
| `@name` in `by` or `reason` becomes a mention in the PR comment; a URL becomes a link | Documented in the CI guide. The output was confirmed, GitHub's behaviour was not tried |
| A wrapped line of the text report can start with `::`, which a GitHub runner may read as a workflow command | Not changed. Not tried on a runner. Whoever can edit this file in a pull request usually also controls the build that prints to the same log |
| Three inexact sentences in the documents, and the summary's 120-character cut unmentioned | Fixed |
| No test for `ERR-CONFIG-7009`, nor for exit 2 under `--images` | Added. The test for a link to a missing file runs on Linux and macOS only, so it has not run yet |

## Found on the way: `tao`

`cargo deny` failed on the unchanged lock file: RUSTSEC-2026-0717 names `tao` 0.37.1, so `main` fails too. It is fixed in its own commit, by moving that one entry to 0.37.2. `cargo update` also moved twelve unrelated edges to other versions of `windows-sys` and `syn`; those were put back, and `cargo metadata --locked` accepts the file.

The advisory concerns Linux without a reachable X display. 0.37.2 also changes code for Windows and macOS. The desktop compiles and its tests pass on Windows; the window itself was not opened with it, on any system.

## Gate

`scripts/check.py`, its four groups run separately on Windows, on the final code and lock file: rust 3/3 (1,640 tests passed, 2 ignored), frontend 6/6, drift 9/9, deny 1/1. The frontend group ran before the review's fixes and the `tao` entry, which touch none of its sources; its license step was run again afterwards. After the drift group, only this section was written and the manifests regenerated.
