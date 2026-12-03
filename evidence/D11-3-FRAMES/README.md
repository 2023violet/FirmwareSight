# D11-3: per-function frame sizes on the reporting user's real builds and on the fixtures

ADR: [ADR-0046](../../09_ADR/ADR-0046-dwarf-evidence-after-lto.md), "D11-3 clarifications". Decision record: `.ai/DECISIONS.md` G15. The spike that read the same image first: [D11-SPIKE](../D11-SPIKE/README.md). The other two facts on the same image: [D11-1-INLINE](../D11-1-INLINE/README.md), [D11-2-LAYOUT](../D11-2-LAYOUT/README.md).

## Inputs

- **The same three FalconFOC builds as D11-1 and D11-2** (AT32F415, Arm GNU Toolchain 14.3.Rel1). They were copied into a scratch directory as `rom.elf`, `g.elf` and `nog.elf`; those names appear in the outputs hashed below. The project's worktree was read, not written to, and only hashes are committed here.

  | Build | ELF SHA-256 | DWARF | LTO |
  |---|---|---|---|
  | `rom-default` | `389807eb2c660613546753c5cf9c18398a34a2dfca9fe8ad5c1aee0e90fabfb1` | no | no |
  | `res-g` | `d0cc060b26c1febcf22d800df21dc90da41ada959ce653f4832e5ce75836c687` | yes | partial |
  | `res-nog` | `aa07fa1da23629150a53ce72e255b3fc23b25a9c4521725be6528247ca3f1bf8` | no | partial |

- **Stack usage files.** The spike's 48 rows from the 5 `.su` files the build produced, concatenated into one file (SHA-256 `727bba78edf621a431c270f763a552eeb4b41aa811cdd22aedf25299d6365664`). GCC writes `.su` only for the units built with `-fno-lto`.
- **What these builds are not.** `res-g` and `res-nog` come from source that was not committed (D10B, "Inputs"). Neither is a baseline.
- **Only one real `-g` build exists.** The two-sided comparison of the project's own functions needs a second `-g` build. It is shown on the fixtures below.
- **Build.** A release build of `feature/d11-3-frames`, Windows x64. No store was opened.

## Results

| Check | Command | Result |
|---|---|---|
| `analyze` reads the `-g` image's frames | `analyze g.elf --su all.su` | 400 functions (499 function symbols, of which 99 are aliases at an address another function holds, chiefly the vendor's weak interrupt handlers). 378 have a frame size and 22 have no call frame information: the startup code, the default handler and some libgcc assembly. 16 FDEs lie outside the image's code sections (code the linker discarded, typically). **PASS** |
| The frames the spike read | same | `foc_runtime_init` 1,216 B, `foc_board_init_with_calibration` 576 B, `foc_runtime_control` 576 B, `foc_board_calibration_poll` 520 B, then `foc_board_encoder_lut_fit.part.0` 488 B. The first four equal the spike. **PASS** |
| `.su` against `.debug_frame` | same | 48 rows: 44 compared, 44 agree, 0 differ. 4 name no function of the image. Equal to the spike. **PASS** |
| Frame pointers | `analyze g.elf --frames` | No function moves its CFA off the stack pointer in this `-Os` build. The `-O0` fixture covers that case. **PASS** |
| A build without `-g` | `analyze nog.elf` | 49 of 400 functions have a frame, all library code (`__udivmoddi4` 32 B, `atanf` 24 B, …). The other 351 have none, and their frames are unknown, not 0. **PASS** |
| A base without `-g` compares only what it describes | `diff rom.elf g.elf --json` | Both sides are available: the base has library frames only. 49 library functions are unchanged and 456 functions are not compared, because the base has no frame for them. 12 functions exist only in the `-g` LTO image and are listed as added with their frame, led by `foc_board_encoder_lut_fit.part.0` (488 B) and `cal_apply` (320 B). No frame of the project's own code is claimed to have changed. **PASS** |
| | `diff nog.elf g.elf --json` | 0 functions differ, 49 unchanged, 351 not compared. **PASS** |
| D11-1 and D11-2 are unchanged | both diffs | In each document, `inlining` and `layout` equal the D11-2 run. Apart from the new `frames` object, the only difference is the file names of the scratch copies. **PASS** |
| Deterministic | each command twice | Identical stdout each time. `analyze --su` text `2ec5ba463a2547c03c95f6332538bc68af7c2620a775a64020e4b072c7df73c6`; `analyze --frames` text `c9e7e11308969027e7589c6c0441c501d62f9fa6dec06095846fa9ae77bce0ba`; `diff rom → g` JSON `b617bf86f1be72a629dc6c09ccccd6a6d23b18c92382497639f4a6e33e5fa4f6`; `diff nog → g` JSON `bae6e9aa9687817293d9a48c8db726828e3142f19f7804739ba35419adde32cd`. **PASS** |
| Cost | `analyze`, parse stage, six warm runs each | `g.elf` 16–23 ms with all three DWARF passes (D11-2: 18–21 ms with two), `nog.elf` 0 ms. **PASS** |
| No host path | every output above | No scratch, user or worktree path in any output, and no `.su` source path. **PASS** |

### Fixtures (`fixtures/elf/frames`)

One program of two C files and one assembly file, in two versions (`source/v1`, `source/v2`), built with `-g -fstack-usage`. GCC's `.su` files are committed beside each ELF.

| Variant | ELF SHA-256 |
|---|---|
| `v1` (`-Os`) | `a273ec8cc41487e72873b2fcbc3cb5f0a5427119e01dbf013e5b96bda745ffd5` |
| `v1-O0` (`-O0`, `r7` frame pointer) | `0398368ff6908d914804a68221b44e4f4483e4cec1d320a5405712224d96ea6d` |
| `v2` (`-Os`) | `f9ef8a3156ef4da11124bbd98120a8a4ba11de22415444471380bb58511acf0d` |

- **`v1` against its `.su`:** 9 rows, 7 compared, 7 agree.
  - The two `static helper` share a name, so their rows are not joined.
  - `scratch` is `dynamic` (`alloca`).
  - `leaf` has a known 0.
  - `asm_step` has no FDE and its frame is unknown.
  - `Default_Handler` carries its two weak aliases.
- **`v1-O0` against its `.su`:** 7 of 7 agree, with every function's CFA on `r7` after its prologue.
- **`diff v1 v2`** (JSON `8c64db815ef0f7c33909257c74f91e670b9cd731c17e81103cff33305ab01124`, twice): 3 functions differ, 5 are unchanged, and 2 are not compared (the shared `helper` name, and `asm_step`).

| Function | Frame | Change |
|---|---|---|
| `big_local` | 264 B → 520 B | +256 B: its buffer doubled |
| `log_event` | — → 32 B | added |
| `retired` | 16 B → — | removed |

- **`v1`'s `.su` against `v2`'s image:** `big_local` is listed as a difference (`.debug_frame` 520 B, `.su` 264 B), not resolved. `retired` names no function of the image.
