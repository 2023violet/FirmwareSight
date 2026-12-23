# Embedding build provenance

A comparison is only as good as its baseline. FirmwareSight can check that the baseline image comes from the commit you expect (ADR-0044, `09_ADR/ADR-0044-build-provenance-and-baseline-freshness.md`). The most reliable way is for the image to name its commit itself.

## The convention

- Add a non-allocated ELF section named `.fwsight.provenance` that holds UTF-8 `key=value` lines:

  ```text
  commit=<full 40- or 64-character lowercase hex commit id>
  dirty=0
  config=res-default
  ```

  - `commit` is required. A short prefix is refused.
  - `dirty` (`0` or `1`) is optional.
  - `config` is optional: 1–64 characters of `A–Z a–z 0–9 . _ -`. Set it when one commit produces several images that share a file name and toolchain. Without it, FirmwareSight cannot tell those images apart, and says so.
- **It occupies no device memory.** It is not loaded, `objcopy -O binary` output is byte-identical, and Flash and RAM figures do not change.
- **It is bounded.** A section over 4 KiB, or one that breaks these rules, is reported as malformed, with the reason, and treated as no provenance.

## Recipes

### Any build: objcopy after the link

```bash
COMMIT=$(git rev-parse HEAD)
DIRTY=$(test -z "$(git status --porcelain --untracked-files=normal --ignore-submodules=none)" && echo 0 || echo 1)
printf 'commit=%s\ndirty=%s\nconfig=%s\n' "$COMMIT" "$DIRTY" res-default > firmware.elf.provenance
arm-none-eabi-objcopy --add-section .fwsight.provenance=firmware.elf.provenance firmware.elf
```

Run it once, right after the link. On an ELF that already has the section, objcopy fails and leaves it as it was.

`--add-section` without section flags makes a non-allocated section. The `.bin` and `.hex` you ship are produced from the ELF exactly as before.

### GNU make

```make
COMMIT := $(shell git rev-parse HEAD)
DIRTY  := $(if $(shell git status --porcelain --untracked-files=normal --ignore-submodules=none),1,0)

firmware.elf: $(OBJS)
	$(CC) $(LDFLAGS) $^ -o $@
	printf '%s\n' 'commit=$(COMMIT)' 'dirty=$(DIRTY)' $(if $(CONFIG),'config=$(CONFIG)') > $@.provenance
	$(OBJCOPY) --add-section .fwsight.provenance=$@.provenance $@
```

`CONFIG` is optional.

### CMake (POST_BUILD)

Read Git when the image is linked, not when CMake configures. Save this script as `cmake/fwsight-provenance.cmake`:

```cmake
# Runs after every link (cmake -P), so Git is read then and not when CMake configured.
cmake_minimum_required(VERSION 3.16)
execute_process(COMMAND git rev-parse HEAD WORKING_DIRECTORY "${SOURCE_DIR}"
                RESULT_VARIABLE commit_result OUTPUT_VARIABLE commit
                OUTPUT_STRIP_TRAILING_WHITESPACE)
execute_process(COMMAND git --no-optional-locks status --porcelain
                        --untracked-files=normal --ignore-submodules=none
                WORKING_DIRECTORY "${SOURCE_DIR}"
                RESULT_VARIABLE status_result OUTPUT_VARIABLE status)
if(NOT commit_result EQUAL 0 OR NOT status_result EQUAL 0)
  message(WARNING "Git did not answer; the image carries no provenance")
  return()
endif()

set(dirty 1)
if("${status}" STREQUAL "")
  set(dirty 0)
endif()
set(text "commit=${commit}\ndirty=${dirty}\n")
if(NOT "${CONFIG}" STREQUAL "")
  string(APPEND text "config=${CONFIG}\n")
endif()
file(WRITE "${ELF}.provenance" "${text}")

execute_process(COMMAND "${OBJCOPY}" --add-section
                        ".fwsight.provenance=${ELF}.provenance" "${ELF}"
                RESULT_VARIABLE objcopy_result)
if(NOT objcopy_result EQUAL 0)
  message(FATAL_ERROR "objcopy could not add .fwsight.provenance")
endif()
```

Then call it from `CMakeLists.txt`, with your own target in place of `firmware`. `FW_CONFIG` is optional:

```cmake
add_custom_command(TARGET firmware POST_BUILD
  COMMAND ${CMAKE_COMMAND}
          -DSOURCE_DIR=${CMAKE_SOURCE_DIR}
          -DELF=$<TARGET_FILE:firmware>
          -DOBJCOPY=${CMAKE_OBJCOPY}
          -DCONFIG=${FW_CONFIG}
          -P ${CMAKE_SOURCE_DIR}/cmake/fwsight-provenance.cmake
  VERBATIM)
```

**If you copied this recipe before 2026-12-23, replace it.** The earlier version called `execute_process` in `CMakeLists.txt`, which runs only when CMake configures. After a new commit or an uncommitted edit, a rebuild kept the old commit and `dirty=0`, so a stale baseline could be judged FRESH. Images built that way cannot be trusted to name their commit: rebuild them, or treat them as having no provenance.

### What every recipe shares

- **The section belongs to one link.** A commit that changes nothing the image is built from does not link it again, so the image keeps naming the older commit. Judged against the new commit it is STALE, which errs on the safe side. A clean build names the new commit.
- **`dirty` is what `git status` lists.** Any untracked file counts, so keep build output in `.gitignore`. The two options make Git list untracked files and changed submodules even where a repository's own settings hide them.
- **What `dirty=0` cannot see:**
  - files Git ignores, or was told to skip with `git update-index`, that are compiled into the image;
  - a commit made while the build is running: the image may hold the code from before it and name the commit after it, or the reverse. Do not commit during a build that you will use as a baseline;
  - a source tree with no repository of its own, unpacked inside another one: Git answers for the outer repository.

## Without an embedded section

- `fwsight analyze firmware.elf --record --commit <sha> [--dirty] [--config NAME]` records the commit as declared by the build (Declared).
- `fwsight analyze firmware.elf --record --workspace .` records the workspace HEAD as observed when recording (Derived).
  - It says where the workspace is, not which commit the image came from.
  - It can only raise REVIEW.
  - In CI, downloaded artifacts carry fresh modification times, so its "image older than HEAD" check is silent there.

## Checking a baseline in CI

```bash
fwsight diff base/firmware.elf firmware.elf \
  --base-commit "$BASE_SHA" --target-commit "$GITHUB_SHA" \
  --require-fresh-baseline --summary-md size.md
```

- **Exit `7`:** the base image is STALE. Its own section, or a commit declared for it in the store, names another commit.
- **Every other verdict passes, with its reasons printed:**
  - FRESH;
  - REVIEW: built dirty, or the only evidence is the workspace;
  - INCONSISTENT: the same named configuration has other bytes;
  - configuration indistinguishable;
  - Unknown: no provenance at all, which is never reported as fresh.
- Add `--store FILE` to read declared commits from a store, and `--record` to store both builds.
