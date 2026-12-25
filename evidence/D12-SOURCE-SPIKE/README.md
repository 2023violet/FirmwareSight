# D12 step 4 spike: which source file the bytes of an LTO partition came from

Draft ADR: [ADR-0049](../../09_ADR/ADR-0049-source-files-inside-lto-partitions.md) (PROPOSED). Step 4 of the plan drawn from how FalconFOC uses the tool: research only.

This is a capability spike. It asks whether the bytes the object table folds into `LTO partitions` can be split by source file, and which rule gives the more useful answer. Nothing in the product changed. The scripts are not in the repository.

## Inputs

- **Real builds**, copied from the reporting project (FalconFOC, AT32F415, Arm GNU Toolchain 14.3.Rel1, GCC 14.3.1, DWARF 5). The project was read, not written to. Some come from source that was not committed, so they show what the compiler emits and are no baseline.

  | Build | ELF SHA-256 | MAP SHA-256 |
  |---|---|---|
  | `accept-power` | `aa4e87ee53aef9ef5f53c91c86ef0130371533403f80020d6cba4690f23b195d` | `ec8ef381ed58f8255fd77bf2296bbe2626a9ef36de97491e12607eaf1ed8ad2d` |
  | `accept-locked` | `a6671aa4aa4b15a315f30e9c8e0f70abb9e843e2158b81dca37276f6947d8201` | `a4eea8621e626a33d7e6d8d0ea6e9d9cfcd628661ff926330e4f8a2bb38fbf72` |
  | `flash-g` | `feaf4a8064aeb91db7c4c0decc47e4b4a44654e41956e14747608b696cc24e67` | `39f5bfaa82c567896e0f343983f7647a52b5025c431878838e7b6a1c72cb62fd` |
  | `res-g` (as in [D11-SPIKE](../D11-SPIKE/README.md)) | `d0cc060b26c1febcf22d800df21dc90da41ada959ce653f4832e5ce75836c687` | `97ea6106cf5d10a7d6aa4e75def03bb3fd79fbd1d7e3a07fda689a58d5aba23c` |

- **Six builds made for this spike** in a scratch directory, from the project's public commit `17784e0f2c9a8043802a0ee4a04bc68e398b2af9` with `-g` and `FALCONFOC_BOARD_PERSISTENCE=ON`. They differ only as stated. The hashes are of the raw image (`objcopy -O binary`), because an ELF holds the build path.

  | Build | Difference | Image | SHA-256 |
  |---|---|---:|---|
  | `one` | none: the project's own `-flto -flto-partition=one` | 116,900 B | `4410e40b9c15944d92359df8775cad1afbec4c8898c39d6a3b1a70353a48bd99` |
  | `balanced` | GCC's default partitioning (3 partitions) | 117,040 B | `b7b94abe4e61650223dd8c97c61bcdc8460d0ac697985f60ce9216b040062f34` |
  | `1to1` | `-flto-partition=1to1` | 117,056 B | `348b9fd01e05a5bfb896b8cf469a997fb6a351e0e75f1140f0970bc322925648` |
  | `nolto` | no LTO | 122,008 B | `5996d1ca8aee0d99577e10d0989be4ae4294ddfde87410778ebb814d1042f810` |
  | `one-edit` | `one`, with one `if` and two float expressions added to a function in `foc_flux_id.c` | 117,024 B | `aca87b4fb8352e46206066990887431592645b92526db999ee89e5d807e9e790` |
  | `nolto-edit` | `nolto`, same edit | 122,136 B | `cb7b3ed3fa74a99cdb58280de0dd3496daa7543b66eed846cb850519a1b3428c` |

- **The reader:** Python 3.13 with pyelftools 0.33. `spike.py` `e8cbe3c2d478c0f073161e90e65afb4a4e21225bee76a0a4c4ae1f671fb4200b`, `truth.py` `3df26455f68f620f3019a33eee1962a8619923f88acb954a91d9c0b68f79fa13`, `cmp.py` `fe095adf4f14fa02c1829c90ef3d1fa627a4ee620364bd8e61d1e9f62888ae25`, `ed.py` `1b7d91972379f123cf8b782f7e0ef771e73567343977a1af977341e1f1a4e0ae`.

## The two rules compared

Both look only at the bytes of the MAP rows that belong to a partition object.

- **By function:** a byte belongs to the file that defines the function it lies in. This is what `nm -l` gives.
- **By origin:** a byte belongs to the file that defines the innermost function it was compiled from. Code inlined from another file stays with that file.

The two rules name different files for 30,890 B (29 %) of the partition code in `accept-power`. "File" is the compile unit, the `.c` file that was compiled. A variable belongs to the unit that defines it, under both rules.

## Results

### Coverage

| Build | Partition code | Named by DWARF | Partition constants | Named | Partition RAM | Named |
|---|---:|---:|---:|---:|---:|---:|
| `accept-power` | 105,238 B | 105,186 B (99.95 %) | 3,117 B | 2,990 B | 1,432 B | all |
| `accept-locked` | 104,758 B | 104,706 B (99.95 %) | 3,117 B | 2,990 B | 1,432 B | all |
| `flash-g` | 103,594 B | 103,522 B (99.93 %) | 2,962 B | 2,747 B | 1,368 B | all |
| `res-g` | 84,812 B | 84,802 B (99.99 %) | 2,739 B | 2,540 B | 1,368 B | all |

What stays without a name is 0.2–0.3 % of each partition row, mostly padding between functions, string literals, and the tables GCC makes from a `switch` (`CSWTCH.N`), which have a symbol but no DWARF variable.

### Is the file right?

| Check | Result |
|---|---|
| Functions and variables of the partitions, against the symbol lists of the original `.obj` files (`gcc-nm`, which does not use DWARF); `accept-power` and `flash-g` | 408 of 408 symbols that could be checked name the same file. `gcc-nm` does not list static functions of LTO objects, so 301 symbols could not be checked this way |
| The same, static functions included, for `one` against the MAP rows of `nolto` | 348 symbols (96,366 B) agree. 6 (170 B) differ, all merged copies, see below. 12 do not exist in `nolto`, 2 share a name between files, 3 (27 B) have no DWARF |
| The rule on a build without LTO: by function against the MAP's own object rows, `nolto` | 0 bytes differ |
| 8,000 random code addresses, against `addr2line -i` (reads the line table) | by function: 7,998 the same file, 2 a header. By origin: 7,580 the same file, 416 a header that file includes, 4 differ |

### Which rule answers the question

The same source without LTO is the closest thing to a true answer: there the MAP names an object for every byte.

| File, Flash | Without LTO (MAP) | LTO, by function | LTO, by origin |
|---|---:|---:|---:|
| `foc_board_calibrate.c` | 15,686 B | 25,978 B | 14,640 B |
| `foc_runtime.c` | 17,588 B | 21,648 B | 16,436 B |
| `foc_board_fast.c` | 2,556 B | 8,104 B | 2,550 B |
| `foc_fast.c` | 4,347 B | 119 B | 4,823 B |
| `foc_flux_id.c` | 3,042 B | 0 B | 2,504 B |
| `foc_thermal.c` | 860 B | 0 B | 772 B |
| Sum of all differences over all files | — | **48,060 B** | **8,152 B** |

LTO itself saved 5,094 B in these files, so some difference is real.

**A controlled change.** The edit adds code to `foc_flux_id.c`, in a function LTO inlines into `foc_board_calibrate.c`:

| Build pair | Total | Credited to |
|---|---:|---|
| without LTO (MAP) | +128 B | `foc_flux_id.c` +128 |
| LTO, by function | +124 B | `foc_board_calibrate.c` +124 |
| LTO, by origin | +124 B | `foc_flux_id.c` +120, `foc_board_calibrate.c` +6, `foc_motor_id.c` −2 |

`fwsight diff` today reports `+124 LTO partitions`, and names the function (`foc_flux_id_finish` 812 → 932 B inside `cal_electrical`), not the file.

**Noise.** `one` against `balanced`, the same source with different partitioning: 140 B of real change. The changes add up to 250 B by function and 358 B by origin, 62 B of each in the remainder; the largest for one file is 54 B and 46 B.

### Other facts

- **Merged copies.** GCC merges functions with identical code across files, and constants with identical bytes. In `one`, 8 groups (222 B) share an address, `foc_motion_clamp` and `foc_trajectory_clamp` for example. DWARF names one file for each.
- **Inline functions in headers** hold 3,962 B of the partition code in `accept-power` (3.8 %) and 7,392 B in `flash-g` (7.1 %). The compile unit is the `.c` file that includes them.
- **Names.** Every unit is recorded with its full path. After the longest common directory is removed, all 47 files of `one`, `balanced` and `one-edit` have the same names, although they were built in different directories. None stays absolute.
- **Without `-g`** the ELF cannot answer. The FILE symbols of LTO code are empty strings.
- **The MAP cannot answer.** `-Wl,--cref` lists a variable's object but gives the partition for `main`. `1to1` makes 43 partitions, numbered and not named, and code inlined from another file still lies in the partition it was inlined into.

## Found on the way

With `-g` and LTO, GCC adds one `ccXXXXXX.debug.temp.o` per source file to the link, named at random, with no byte in the image. They are not recognized as LTO temporaries. In `one` → `one-edit` they are 47 of the 48 added and 47 of the 48 removed objects `diff` reports, and 47 of the 68 "objects outside LTO". ADR-0043 D4 says no such name may reach a comparison. This is a defect of its own and is not fixed here.

## Limits

- One project, one toolchain, C only. C++ was only tried on a three-file example (one copy of a shared inline function survives, and names one unit). Clang's LTO object (`….lto.o`) is not recognized as a partition today. armlink and IAR were not tried.
- The spike marks bytes one by one in Python. It says nothing about the cost in the product.
- "Without LTO" is a comparison, not a truth: inlining differs between the two builds.
