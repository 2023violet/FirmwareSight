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
DIRTY=$(test -z "$(git status --porcelain)" && echo 0 || echo 1)
printf 'commit=%s\ndirty=%s\nconfig=%s\n' "$COMMIT" "$DIRTY" res-default > provenance.txt
arm-none-eabi-objcopy --add-section .fwsight.provenance=provenance.txt firmware.elf
```

`--add-section` without section flags makes a non-allocated section. The `.bin` and `.hex` you ship are produced from the ELF exactly as before.

### GNU make

```make
COMMIT := $(shell git rev-parse HEAD)
DIRTY  := $(if $(shell git status --porcelain),1,0)

firmware.elf: $(OBJS)
	$(CC) $(LDFLAGS) $^ -o $@
	printf 'commit=%s\ndirty=%s\nconfig=%s\n' '$(COMMIT)' '$(DIRTY)' '$(CONFIG)' > $@.provenance
	$(OBJCOPY) --add-section .fwsight.provenance=$@.provenance $@
```

### CMake (POST_BUILD)

```cmake
execute_process(COMMAND git rev-parse HEAD
                WORKING_DIRECTORY ${CMAKE_SOURCE_DIR}
                OUTPUT_VARIABLE FW_COMMIT OUTPUT_STRIP_TRAILING_WHITESPACE)
execute_process(COMMAND git status --porcelain
                WORKING_DIRECTORY ${CMAKE_SOURCE_DIR}
                OUTPUT_VARIABLE FW_STATUS)
if(FW_STATUS)
  set(FW_DIRTY 1)
else()
  set(FW_DIRTY 0)
endif()
file(WRITE ${CMAKE_BINARY_DIR}/provenance.txt
     "commit=${FW_COMMIT}\ndirty=${FW_DIRTY}\nconfig=${FW_CONFIG}\n")

add_custom_command(TARGET firmware POST_BUILD
  COMMAND ${CMAKE_OBJCOPY} --add-section
          .fwsight.provenance=${CMAKE_BINARY_DIR}/provenance.txt
          $<TARGET_FILE:firmware>
  VERBATIM)
```

`execute_process` runs at configure time, so the commit is the one configured. When the tree moves without a reconfigure, re-run CMake or compute the file in a custom command that depends on `.git/HEAD`. `dirty=1` then flags the mismatch.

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
