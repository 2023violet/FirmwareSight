#!/usr/bin/env python3
r"""Generate the source-file fixture set (ADR-0049) and record it in the fixture manifest.

One small program, linked with partial LTO, ``-g`` and a MAP, so that its LTO partitions can be split by source
file. The sources produce, on purpose:

- a function of ``control/filter.c`` inlined into ``control/loop.c`` (inlining across files);
- a function of ``include/ring.h`` compiled into ``telemetry/frames.c`` (a header function);
- two identical functions, one in ``control/loop.c`` and one in ``telemetry/frames.c``, which LTO merges;
- a static variable, a static local, a constant table and a string literal;
- ``app/main.c``, built with ``-fno-lto``: an ordinary object beside the partitions.

Variants:

- ``one``     the program, built in ``/work/one``.
- ``two``     the same program, built in ``/home/ci/two``: same bytes, other DWARF paths.
- ``edited``  as ``one``, with more code in the inlined function of ``control/filter.c``.
- ``zero``    as ``one``, with ROM at address 0, ``--gc-sections`` and ``drivers/hal.c``, an ordinary object. The
  linker discards one of its functions and leaves that function's DWARF at address 0, over the live code.

``control/loop.c`` is named relative to the build directory and the other files by an absolute path, as CMake
and Ninja do for sources inside and outside the build tree. ``-ffile-prefix-map`` replaces the real directories
with the ones above, so no machine path reaches a committed file; ``assert_no_host_path`` checks that.

Usage:  python scripts/gen_source_fixtures.py [--force]

Requires arm-none-eabi-gcc (checked with Arm GNU Toolchain 14.3.Rel1). The binaries are committed, so the
tests do NOT need the toolchain; only regenerating the set does.
"""

from __future__ import annotations

import argparse
import datetime
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SET = ROOT / "fixtures" / "elf" / "sources"
SOURCE = SET / "source"

BASE_FLAGS = ["-g", "-Os", "-mcpu=cortex-m4", "-mthumb", "-ffunction-sections", "-fdata-sections"]
LTO = ["-flto", "-flto-partition=max"]
FILES = {
    "app/main.c": ["-fno-lto"],
    "control/loop.c": LTO,
    "control/filter.c": LTO,
    "telemetry/frames.c": LTO,
}
RELATIVE = "control/loop.c"
# The variant with ROM at address 0. The partitions come first, right after the vector table, so that the
# DWARF of the discarded function lies over them.
ZERO_FILES = {
    "control/loop.c": LTO,
    "control/filter.c": LTO,
    "telemetry/frames.c": LTO,
    "drivers/hal.c": ["-fno-lto"],
    "app/main.c": ["-fno-lto"],
}

# variant -> (the directory the DWARF names, extra flags of control/filter.c, description)
VARIANTS = {
    "one": ("/work/one", [], "the program, built in /work/one"),
    "two": ("/home/ci/two", [], "the same program, built in /home/ci/two"),
    "edited": ("/work/one", ["-DEDITED"], "as one, with more code in the inlined function of control/filter.c"),
    "zero": ("/work/one", [], "as one, with ROM at address 0 and a discarded function in an ordinary object"),
}

DRIVE_PATH = re.compile(rb"[A-Za-z]:[\\/][^\x00]{2,}")


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def tool_version(exe: str) -> str:
    out = subprocess.run([exe, "--version"], capture_output=True, text=True, check=True)
    return out.stdout.splitlines()[0].strip()


def run(cmd: list[str], cwd: Path, env: dict[str, str]) -> None:
    printable = " ".join(cmd)
    result = subprocess.run(cmd, cwd=cwd, capture_output=True, text=True, env=env)
    if result.returncode != 0:
        sys.exit(f"command failed: {printable}\n{result.stdout}\n{result.stderr}")


def build(variant: str, gcc: str) -> list[str]:
    """Build one variant; return its commands with the real directories written as ``<source>`` and ``<build>``."""
    directory, edited, _ = VARIANTS[variant]
    out = SET / variant
    work = out / "build"
    (work / "tmp").mkdir(parents=True)
    env = dict(os.environ)
    for key in ("TMP", "TEMP", "TMPDIR"):
        env[key] = "tmp"
    # The build directory lies two levels below the tree, so ../../source is right in both worlds.
    maps = [
        f"-ffile-prefix-map={real}={shown}"
        for real_dir, shown in ((work, f"{directory}/out/build"), (SOURCE, f"{directory}/source"))
        for real in (str(real_dir), real_dir.as_posix())
    ]
    shown_maps = [
        f"-ffile-prefix-map=<build>={directory}/out/build",
        f"-ffile-prefix-map=<source>={directory}/source",
    ]
    commands = []
    objects = []

    def step(before: list[str], after: list[str]) -> None:
        run([gcc, *before, *maps, *after], work, env)
        shown = " ".join(["arm-none-eabi-gcc", *before, *shown_maps, *after])
        commands.append(shown.replace(SOURCE.as_posix(), "<source>"))

    zero = variant == "zero"
    for name, flags in (ZERO_FILES if zero else FILES).items():
        obj = Path(name).stem + ".o"
        path = f"../../source/{name}" if name == RELATIVE else (SOURCE / name).as_posix()
        extra = edited if name == "control/filter.c" else []
        step([*BASE_FLAGS, *flags, *extra], ["-I", "../../source/include", "-c", path, "-o", obj])
        objects.append(obj)
    script = ["-Wl,--gc-sections,-u,hal_ready", "-T", "../../source/zero.ld"] if zero else [
        "-T", "../../source/firmware.ld"]
    step([*BASE_FLAGS, *LTO], ["-nostdlib", "-nostartfiles", "-e", "main", *objects,
                               *script, "-Wl,-Map=../firmware.map", "-o", "../firmware.elf"])
    shutil.rmtree(work)
    # GNU ld writes CRLF on Windows, and the full path of each ltrans object in the temporary directory. The
    # committed MAP has one line ending everywhere and `tmp/ccXXXXXX.ltransN.ltrans.o`; nothing else changes.
    text = (out / "firmware.map").read_bytes().replace(b"\r\n", b"\n")
    for prefix in {f"{work}{os.sep}", f"{work.as_posix()}/"}:
        text = text.replace(prefix.encode(), b"")
    (out / "firmware.map").write_bytes(text.replace(b"tmp\\cc", b"tmp/cc"))
    return commands


def assert_no_host_path(path: Path) -> None:
    data = path.read_bytes()
    for needle in {str(ROOT).encode(), ROOT.as_posix().encode()}:
        if needle in data:
            sys.exit(f"{path} names the repository directory; refusing to commit it")
    found = DRIVE_PATH.search(data)
    if found:
        sys.exit(f"{path} contains a drive path ({found.group(0)[:60]!r}); refusing to commit it")


def fixture_toml(variant: str, gcc: str, commands: list[str]) -> str:
    _, _, description = VARIANTS[variant]
    lines = [
        "# Provenance record for a committed source-file fixture. Generated by scripts/gen_source_fixtures.py.",
        "",
        f'fixture_id = "sources-{variant}"',
        f'purpose = "Source files inside LTO partitions (ADR-0049), variant {variant}: {description}."',
        'license = "Written for this project; no third-party code copied"',
        f'generated_on = "{datetime.date.today().isoformat()}"',
        "",
        "[toolchain]",
        'name = "arm-none-eabi-gcc"',
        f'version = "{tool_version(gcc)}"',
        f'linker = "{tool_version(gcc.replace("gcc", "ld"))}"',
        "",
        "[build]",
        "commands = [",
        *[f"  '''{command}'''," for command in commands],
        "]",
        'rebuild_script = "scripts/gen_source_fixtures.py"',
        'sources = "fixtures/elf/sources/source"',
        "",
        "[[known_limitations]]",
        'description = "controlled linker script and a small program, not a vendor SDK or a customer image"',
        "",
        "[[known_limitations]]",
        'description = "the build directory prefix of each ltrans object path in the MAP was cut to tmp/; a real MAP prints the machine temporary directory there"',
        "",
        "[[known_limitations]]",
        'description = "the directories in the DWARF are made up with -ffile-prefix-map; none existed on the build machine"',
        "",
        "[[files]]",
        'path = "firmware.elf"',
        "",
        "[[files]]",
        'path = "firmware.map"',
        "",
    ]
    return "\n".join(lines)


def update_manifest(entries: list[dict[str, str]]) -> None:
    path = ROOT / "fixtures" / "manifest.json"
    existing = json.loads(path.read_text(encoding="utf-8"))
    kept = [e for e in existing["files"] if not e["path"].startswith("fixtures/elf/sources/")]
    generators = list(existing.get("generators", []))
    if "scripts/gen_source_fixtures.py" not in generators:
        generators.append("scripts/gen_source_fixtures.py")
    existing["generators"] = generators
    existing["files"] = sorted(kept + entries, key=lambda e: e["path"])
    path.write_text(json.dumps(existing, indent=2) + "\n", encoding="utf-8", newline="\n")
    print(f"manifest: {len(kept)} existing entries kept, {len(entries)} source-file entries recorded")


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--force", action="store_true", help="overwrite the existing binaries")
    args = parser.parse_args()
    gcc = shutil.which("arm-none-eabi-gcc")
    if gcc is None:
        sys.exit("arm-none-eabi-gcc not found; it is only needed to regenerate this set")
    entries = []
    for variant in VARIANTS:
        if (SET / variant).exists():
            if not args.force:
                sys.exit(f"{(SET / variant).relative_to(ROOT)} exists; pass --force to regenerate it")
            shutil.rmtree(SET / variant)
        print(f"  {variant}")
        commands = build(variant, gcc)
        for name in ("firmware.elf", "firmware.map"):
            assert_no_host_path(SET / variant / name)
        (SET / variant / "fixture.toml").write_text(
            fixture_toml(variant, gcc, commands), encoding="utf-8", newline="\n"
        )
        for name, purpose in (("firmware.elf", "fixture-artifact"), ("firmware.map", "fixture-artifact"),
                              ("fixture.toml", "fixture-support")):
            path = SET / variant / name
            entries.append({"path": path.relative_to(ROOT).as_posix(), "sha256": sha256(path),
                            "fixture": f"sources-{variant}", "purpose": purpose})
    for path in sorted(p for p in SOURCE.rglob("*") if p.is_file()):
        entries.append({"path": path.relative_to(ROOT).as_posix(), "sha256": sha256(path),
                        "fixture": "sources-source", "purpose": "fixture-support"})
    update_manifest(entries)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
