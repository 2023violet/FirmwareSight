#!/usr/bin/env python3
"""The recipes in `docs/ci/provenance.md` name the commit an image was linked at (ADR-0044 D2).

The first published CMake recipe read Git when CMake configured. A rebuild after a new commit, or after an
uncommitted edit, kept the old commit with `dirty=0`, so a stale baseline was judged FRESH. No one had
run the recipe. These tests take the code blocks out of the document itself, build a small project with
them, and read the section back.

They need git, cmake, make, a POSIX sh, and a GCC that links ELF. Without them they skip on a developer's
machine and fail in CI, where a skip would hide the check.

Run them with:

    python -m unittest discover -s scripts/tests -v
"""

from __future__ import annotations

import os
import re
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
RECIPE = REPO / "docs" / "ci" / "provenance.md"
SCRIPT_NAME = "cmake/fwsight-provenance.cmake"

PROJECT = """cmake_minimum_required(VERSION 3.16)
set(CMAKE_TRY_COMPILE_TARGET_TYPE STATIC_LIBRARY)
project(demo C)
add_executable(firmware main.c)
target_link_options(firmware PRIVATE -nostdlib -Wl,-e,main)
"""


MAKEFILE = """SHELL := sh
OBJS := main.o
LDFLAGS := -nostdlib -Wl,-e,main
all: firmware.elf
"""


def recipe_blocks(heading: str, language: str) -> list[str]:
    """The fenced blocks of one recipe, in document order."""
    text = RECIPE.read_text(encoding="utf-8")
    section = re.search(rf"^### {heading}.*?(?=^##+ )", text, re.MULTILINE | re.DOTALL)
    assert section is not None, f"docs/ci/provenance.md has no recipe headed {heading!r}"
    return re.findall(rf"^```{language}\n(.*?)^```", section.group(0), re.MULTILINE | re.DOTALL)


def toolchain() -> tuple[str, str, str] | None:
    """(compiler, objcopy, make), or None when this host cannot link and read an ELF."""
    make = next((name for name in ("make", "mingw32-make") if shutil.which(name)), None)
    if make is None or not all(shutil.which(name) for name in ("git", "cmake", "sh")):
        return None
    pairs = [("arm-none-eabi-gcc", "arm-none-eabi-objcopy")]
    if sys.platform.startswith("linux"):
        pairs.append(("gcc", "objcopy"))
    for compiler, objcopy in pairs:
        if shutil.which(compiler) and shutil.which(objcopy):
            return compiler, objcopy, make
    return None


class RecipeTests(unittest.TestCase):
    def setUp(self) -> None:
        found = toolchain()
        if found is None:
            if os.environ.get("CI"):
                self.fail("CI must be able to run the recipes: git, cmake, make, sh, and an ELF GCC")
            self.skipTest("needs git, cmake, make, sh, and a GCC that links ELF")
        self.compiler, self.objcopy, self.make = found
        scratch = tempfile.TemporaryDirectory(ignore_cleanup_errors=True)
        self.addCleanup(scratch.cleanup)
        self.source = Path(scratch.name) / "source"
        self.build = Path(scratch.name) / "build"
        self.source.mkdir()
        # A hook's GIT_DIR would send these commits into the caller's repository. The ceiling keeps Git from
        # finding a repository above the scratch directory.
        self.env = {name: value for name, value in os.environ.items() if not name.startswith("GIT_")}
        self.env["GIT_CEILING_DIRECTORIES"] = str(self.source.parent)
        self.write("main.c", "int main(void) { return 1; }\n")
        self.write(".gitignore", "*.o\n*.elf\n*.provenance\n")

    def write(self, name: str, text: str) -> None:
        (self.source / name).parent.mkdir(exist_ok=True)
        (self.source / name).write_text(text, encoding="utf-8", newline="\n")

    def run_tool(self, *argv: str) -> str:
        done = subprocess.run(argv, cwd=self.source, env=self.env, capture_output=True, check=False)
        output = (done.stdout + done.stderr).decode("utf-8", "replace")
        self.assertEqual(done.returncode, 0, f"{' '.join(argv)}\n{output}")
        return done.stdout.decode("utf-8", "replace").strip()

    def commit(self, message: str) -> str:
        self.run_tool("git", "add", "-A")
        identity = ["-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false"]
        self.run_tool("git", *identity, "commit", "-q", "-m", message)
        return self.run_tool("git", "rev-parse", "HEAD")

    def configure(self, *options: str) -> None:
        *scripts, snippet = recipe_blocks("CMake", "cmake")
        for script in scripts:
            self.write(SCRIPT_NAME, script)
        self.write("CMakeLists.txt", PROJECT + snippet)
        self.first = self.commit("first") if (self.source / ".git").exists() else None
        system = [] if self.compiler == "gcc" else ["-DCMAKE_SYSTEM_NAME=Generic"]
        generator = "MinGW Makefiles" if self.make == "mingw32-make" else "Unix Makefiles"
        self.run_tool(
            "cmake", "-S", str(self.source), "-B", str(self.build), "-G", generator, *system,
            f"-DCMAKE_C_COMPILER={self.compiler}", *options,
        )

    def cmake_provenance(self) -> str | None:
        # --clean-first: a coarse file time must not hide an edit made right after the last build.
        self.run_tool("cmake", "--build", str(self.build), "--clean-first")
        return self.section(self.build / "firmware")

    def make_provenance(self, *variables: str) -> str | None:
        self.run_tool(self.make, "-B", f"CC={self.compiler}", f"OBJCOPY={self.objcopy}", *variables)
        return self.section(self.source / "firmware.elf")

    def section(self, elf: Path) -> str | None:
        """The section's text, or None when the image carries no section."""
        dump = self.source.parent / "section.txt"
        dump.unlink(missing_ok=True)
        subprocess.run(
            [self.objcopy, "--dump-section", f".fwsight.provenance={dump}",
             str(elf), str(self.source.parent / "copy.elf")],
            capture_output=True, check=False,
        )
        return dump.read_text(encoding="utf-8") if dump.exists() else None

    def test_cmake_names_the_commit_and_state_of_every_link(self) -> None:
        self.run_tool("git", "init", "-q")
        self.configure("-DFW_CONFIG=demo")
        self.assertEqual(self.cmake_provenance(), f"commit={self.first}\ndirty=0\nconfig=demo\n")

        # The two steps the configure-time recipe got wrong: neither runs CMake's configure again.
        self.write("main.c", "int main(void) { return 2; }\n")
        second = self.commit("second")
        self.assertEqual(self.cmake_provenance(), f"commit={second}\ndirty=0\nconfig=demo\n")
        self.write("main.c", "int main(void) { return 3; }\n")
        self.assertEqual(self.cmake_provenance(), f"commit={second}\ndirty=1\nconfig=demo\n")

    def test_cmake_without_a_configuration_name_leaves_the_line_out(self) -> None:
        self.run_tool("git", "init", "-q")
        self.configure()
        # An empty `config=` would make the whole section malformed.
        self.assertEqual(self.cmake_provenance(), f"commit={self.first}\ndirty=0\n")

    def test_cmake_outside_a_repository_builds_and_claims_nothing(self) -> None:
        self.configure("-DFW_CONFIG=demo")
        self.assertIsNone(self.cmake_provenance())

    def test_make_names_the_commit_and_state_of_every_link(self) -> None:
        self.write("Makefile", MAKEFILE + recipe_blocks("GNU make", "make")[0])
        self.run_tool("git", "init", "-q")
        first = self.commit("first")
        self.assertEqual(self.make_provenance("CONFIG=demo"), f"commit={first}\ndirty=0\nconfig=demo\n")
        self.write("main.c", "int main(void) { return 2; }\n")
        second = self.commit("second")
        self.assertEqual(self.make_provenance(), f"commit={second}\ndirty=0\n")
        self.write("main.c", "int main(void) { return 3; }\n")
        self.assertEqual(self.make_provenance(), f"commit={second}\ndirty=1\n")

    def test_the_shell_recipe_names_the_commit_and_state(self) -> None:
        script = recipe_blocks("Any build", "bash")[0].replace("arm-none-eabi-objcopy", self.objcopy)
        self.run_tool("git", "init", "-q")
        first = self.commit("first")
        for dirty in (0, 1):
            if dirty:
                self.write("main.c", "int main(void) { return 2; }\n")
            self.run_tool(self.compiler, "main.c", "-nostdlib", "-Wl,-e,main", "-o", "firmware.elf")
            self.run_tool("sh", "-ec", script)
            self.assertEqual(
                self.section(self.source / "firmware.elf"),
                f"commit={first}\ndirty={dirty}\nconfig=res-default\n",
            )

    def test_no_repository_setting_hides_a_change_from_any_recipe(self) -> None:
        # `ignore = all` hides an edited submodule and `showUntrackedFiles = no` a new file from a plain
        # `git status --porcelain`, so an image built from either said `dirty=0`.
        library = self.source.parent / "library"
        library.mkdir()
        (library / "lib.c").write_text("int lib;\n", encoding="utf-8", newline="\n")
        self.run_tool("git", "init", "-q", str(library))
        identity = ["-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false"]
        self.run_tool("git", "-C", str(library), "add", "-A")
        self.run_tool("git", "-C", str(library), *identity, "commit", "-q", "-m", "library")
        self.run_tool("git", "init", "-q")
        self.run_tool("git", "-c", "protocol.file.allow=always", "submodule", "add", "-q", str(library), "lib")
        self.run_tool("git", "config", "-f", ".gitmodules", "submodule.lib.ignore", "all")
        self.run_tool("git", "config", "status.showUntrackedFiles", "no")
        self.write("Makefile", MAKEFILE + recipe_blocks("GNU make", "make")[0])
        self.configure()
        self.assertIn("dirty=0", self.cmake_provenance() or "")
        self.assertIn("dirty=0", self.make_provenance() or "")

        shell_status = re.search(r"git status [^)]*", recipe_blocks("Any build", "bash")[0])
        assert shell_status is not None
        for name in ("lib/lib.c", "new.c"):
            before = (self.source / name).read_text(encoding="utf-8") if name == "lib/lib.c" else None
            self.write(name, "int changed;\n")
            with self.subTest(changed=name):
                self.assertEqual(self.run_tool("git", "status", "--porcelain"), "", "the setting hides it")
                self.assertIn("dirty=1", self.cmake_provenance() or "")
                self.assertIn("dirty=1", self.make_provenance() or "")
                self.assertNotEqual(self.run_tool(*shell_status.group(0).split()), "")
            if before is None:
                (self.source / name).unlink()
            else:
                self.write(name, before)


if __name__ == "__main__":
    unittest.main()
