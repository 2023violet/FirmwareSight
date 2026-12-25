# D11: discarded functions where code starts at address 0 (ADR-0046)

`--gc-sections` leaves the DWARF of a discarded function in the image, moved to address 0. Where code starts at 0, that is inside live code. The inlining figures and the frame sizes of ADR-0046 took such functions for real ones. The review of ADR-0049 found it; the source-file split has had the rule from the start.

## Before and after

| Image | Figure | Before | After |
|---|---|---:|---:|
| `fixtures/elf/sources/zero`, one function discarded | function bytes that are inlined code | 70 of 294 | 52 of 294 |
| A small image from the review of ADR-0049: nothing live has inlined code | the same | 48 of 232 | 0 of 232 |
| A small image linked for this task: `start`, at address 0, with a frame of 0 B | stack frame of `start` | 128 B | unknown |

## The rule

- A function with a range that begins at 0 counts as discarded, with everything inlined into it. Inlining and the source-file split share the code for it.
- A frame record (FDE) that starts at 0 is not used and is counted apart.
- The cost: neither record says whether its function was discarded. A live function at 0 is therefore not split, and its frame is unknown. In most images the vector table lies there.

## Checks

- **Tests:** two at the reader and two through the CLI (inlining and frames), on `fixtures/elf/sources/zero`. Each failed before its correction, as the session that wrote them reported.
- **`main`'s binary (`2803f37`) against the merged one:** 250 `analyze` and `diff` runs over the fixtures, ten real or reviewed builds and seven images with code at 0, comparing stdout, stderr, Markdown, HTML and the summary. The 220 without code at address 0 are identical. Of the other 30, 18 differ, and the source-file block is the same in all.

## Gate

After the merge with `main` `2803f37`, `scripts/check.py`, its four groups run separately on Windows: rust 3/3 (1,723 tests passed, 2 ignored), frontend 6/6, deny 1/1, drift 9/9. CI has not run.
