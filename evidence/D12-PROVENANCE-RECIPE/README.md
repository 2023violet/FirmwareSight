# D12 step 1: the CMake provenance recipe named the wrong commit

Authorized by the Owner in chat on 2026-12-22 ("Start step 1"). Documentation and a test; no product code. FalconFOC reported the defect on 2026-12-02, after trying D10b on its real images. The report was not acted on until its records were read again for this plan.

## The defect

`docs/ci/provenance.md` called `execute_process(git ...)` in `CMakeLists.txt`. That runs when CMake configures, not when it builds. The document also said that `dirty=1` "then flags the mismatch"; it did not, because `dirty` was read at configure time too.

Commit A, then commit B with other code, then an uncommitted edit, each rebuilt without configuring again. CMake 4.4.4, Ninja, Arm GNU Toolchain 14.3.Rel1; verdicts from `fwsight` 0.10.0 with `--base-commit <expected> --require-fresh-baseline`:

| Image linked from | Expected commit | Old recipe | New recipe |
|---|---|---|---|
| A | A | FRESH, exit 0 | FRESH, exit 0 |
| B | A | **FRESH, exit 0** | STALE, exit 7 |
| B plus an uncommitted edit | A | **FRESH, exit 0** | STALE, exit 7 |
| B plus an uncommitted edit | B | STALE, exit 7 | REVIEW, exit 0 |

The two bold cells are false. `fwsight` read the section correctly each time; the section was wrong.

## The change

- The recipe is a script that `POST_BUILD` runs with `cmake -P`, so Git is read after every link.
- Without `FW_CONFIG` the old recipe wrote an empty `config=`, which makes the whole section malformed. The line is now left out.
- Outside a repository the old recipe wrote an empty `commit=` with `dirty=0`. The new one warns, adds no section and lets the build pass, so the image reads as Unknown.
- The document tells anyone who copied the old recipe to replace it and rebuild, and lists what `dirty=0` cannot see.

## What the independent review found, and what was done

The review confirmed the table above, and then found cases the first draft had missed. The first draft also said that the GNU make recipe was right as published. It was not.

| Finding | Result |
|---|---|
| `submodule.<name>.ignore = dirty` or `all` hides an edited submodule from `git status --porcelain`; `status.showUntrackedFiles = no` hides a new source file. The image said `dirty=0` and read FRESH. All three recipes | Fixed: `--untracked-files=normal --ignore-submodules=none` |
| The GNU make recipe wrote an empty `config=` when `CONFIG` was not set (malformed, so Unknown) | Fixed: the line is left out |
| A commit made while the build runs: CMake can name the commit after the code, GNU make the commit before it | Documented: do not commit during a build used as a baseline |
| Files skipped with `git update-index`; a source tree unpacked inside another repository | Documented |
| Running the shell recipe twice on one ELF fails in objcopy, and its `provenance.txt` made a source-root build dirty | Documented; the file is now named after the ELF, like the others |
| CMake 3.x may read `"${CONFIG}"` as a variable name in a script that sets no policy (suspected, no 3.x to test) | Prevented: the script states `cmake_minimum_required(VERSION 3.16)` |
| `git status` after the link may take the index lock (suspected) | Prevented in the CMake recipe: `--no-optional-locks` |
| The test passed the caller's `GIT_DIR` on, so it could commit into that repository | Fixed: the test drops every `GIT_*` variable |
| On Windows with Ninja, a source path containing `&` breaks the post-build command | Not changed: the build fails and says so |

## The tests

`scripts/tests/test_provenance_recipe.py`, six cases, in `drift/python regressions`. They take the code blocks out of the document, so what is published is what is tested. Against the document at `41a52cd`, five of the six fail; the one that passes is the plain shell recipe on ordinary changes, which was right. All six pass now. A developer's machine without the tools skips them; CI fails instead of skipping. `MINIMUM_PYTHON_TESTS` rises from 6 to 14, the number the folder now holds.

The table was measured again with the final recipe: the same four verdicts.

Not verified here: Linux and CMake 3.x. CI runs the tests on Ubuntu with the host GCC.

## Gate

`scripts/check.py`, its four groups run separately on Windows: rust 3/3, frontend 6/6, drift 9/9 (14 Python cases), deny 1/1. The drift group ran on the final recipes and tests. After it, only this section was written and the manifests regenerated.
