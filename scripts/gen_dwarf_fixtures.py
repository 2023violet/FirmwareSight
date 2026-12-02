#!/usr/bin/env python3
r"""Generate the D11 DWARF fixture set (ADR-0046) and record it in the fixture manifest.

Two builds with ``-g`` of the D10 LTO sources (``fixtures/elf/lto/source``, read and never rewritten), so an
inline split has something to find:

- ``nolto``    no LTO. Each file inlines only its own static functions.
- ``partial``  ``control.c`` and ``telemetry.c`` with ``-flto -flto-partition=max``, ``anchor.c`` with
               ``-fno-lto``. LTO can now inline across files, ``control_idle`` into ``telemetry_flush`` for
               one, and the DWARF has early-debug units and ltrans partitions, as in the user report.

Only the ELF is committed: inline attribution reads DWARF, not the MAP. DWARF records the build directory
(``DW_AT_comp_dir``), so every compile and the link run with ``-ffile-prefix-map=<build dir>=.``, and
``assert_no_host_path`` refuses to commit an image that still names the build directory or any drive path.

Usage:  python scripts/gen_dwarf_fixtures.py [--force]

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
SOURCE = ROOT / "fixtures" / "elf" / "lto" / "source"
SET = ROOT / "fixtures" / "elf" / "dwarf"

BASE_FLAGS = ["-g", "-Os", "-mcpu=cortex-m4", "-mthumb", "-ffunction-sections", "-fdata-sections"]

# variant -> (per-file extra compile flags, extra link flags, description)
VARIANTS = {
    "nolto": (
        {"anchor.c": [], "control.c": [], "telemetry.c": []},
        [],
        "no LTO with -g: each file inlines only its own static functions",
    ),
    "partial": (
        {
            "anchor.c": ["-fno-lto"],
            "control.c": ["-flto", "-flto-partition=max"],
            "telemetry.c": ["-flto", "-flto-partition=max"],
        },
        ["-flto", "-flto-partition=max"],
        "partial LTO with -g: inlining across files, early-debug units and ltrans partitions",
    ),
}

DRIVE_PATH = re.compile(rb"[A-Za-z]:[\\/][^\x00]{2,}")


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def tool_version(exe: str) -> str:
    out = subprocess.run([exe, "--version"], capture_output=True, text=True, check=True)
    return out.stdout.splitlines()[0].strip()


def run(cmd: list[str], cwd: Path, env: dict[str, str]) -> None:
    printable = " ".join(cmd)
    print(f"    $ {printable}")
    result = subprocess.run(cmd, cwd=cwd, capture_output=True, text=True, env=env)
    if result.returncode != 0:
        sys.exit(f"command failed: {printable}\n{result.stdout}\n{result.stderr}")


def build(variant: str, gcc: str) -> list[str]:
    """Build one variant; return its commands with the build directory written as ``<build>``."""
    per_file, link_extra, _ = VARIANTS[variant]
    out = SET / variant
    work = out / "build"
    if work.exists():
        shutil.rmtree(work)
    (work / "tmp").mkdir(parents=True)
    env = dict(os.environ)
    for key in ("TMP", "TEMP", "TMPDIR"):
        env[key] = "tmp"
    prefix_map = [f"-ffile-prefix-map={work}=.", f"-ffile-prefix-map={work.as_posix()}=."]
    shown_map = ["-ffile-prefix-map=<build>=."]
    commands = []
    objects = []
    for name in ("anchor.c", "control.c", "telemetry.c"):
        obj = name.replace(".c", ".o")
        args = [*BASE_FLAGS, *per_file[name], "-I", "../../../lto/source", "-c", f"../../../lto/source/{name}", "-o", obj]
        run([gcc, *args[:len(BASE_FLAGS)], *prefix_map, *args[len(BASE_FLAGS):]], work, env)
        commands.append(" ".join(["arm-none-eabi-gcc", *args[:len(BASE_FLAGS)], *shown_map, *args[len(BASE_FLAGS):]]))
        objects.append(obj)
    link = [*BASE_FLAGS, *link_extra, "-nostdlib", "-nostartfiles", "-e", "main", *objects,
            "-T", "../../../lto/source/firmware.ld", "-o", "../firmware.elf"]
    run([gcc, *link[:len(BASE_FLAGS)], *prefix_map, *link[len(BASE_FLAGS):]], work, env)
    commands.append(" ".join(["arm-none-eabi-gcc", *link[:len(BASE_FLAGS)], *shown_map, *link[len(BASE_FLAGS):]]))
    shutil.rmtree(work)
    return commands


def assert_no_host_path(path: Path) -> None:
    data = path.read_bytes()
    for needle in {str(ROOT).encode(), ROOT.as_posix().encode()}:
        if needle in data:
            sys.exit(f"{path} names the repository directory; refusing to commit it")
    found = DRIVE_PATH.search(data)
    if found:
        sys.exit(f"{path} contains a drive path ({found.group(0)[:60]!r}); refusing to commit it")


def debug_report(variant: str, gcc: str) -> dict[str, int]:
    """Count what the variant actually produced, so the recorded expectations are measured, not assumed."""
    readelf = gcc.replace("gcc", "readelf")
    info = subprocess.run(
        [readelf, "--debug-dump=info", str(SET / variant / "firmware.elf")], capture_output=True, text=True, check=True
    ).stdout
    return {
        "compile_units": len(re.findall(r"DW_TAG_compile_unit", info)),
        "inlined_subroutines": len(re.findall(r"DW_TAG_inlined_subroutine", info)),
    }


def fixture_toml(variant: str, gcc: str, commands: list[str], counts: dict[str, int]) -> str:
    _, _, description = VARIANTS[variant]
    lines = [
        "# Provenance record for a committed D11 DWARF fixture. Generated by scripts/gen_dwarf_fixtures.py.",
        "",
        f'fixture_id = "dwarf-{variant}"',
        f'purpose = "D11 DWARF fixture set (ADR-0046), {variant} variant: {description}."',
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
        'rebuild_script = "scripts/gen_dwarf_fixtures.py"',
        'sources = "fixtures/elf/lto/source"',
        "",
        "[measured]",
        *[f"{key} = {value}" for key, value in counts.items()],
        "",
        "[[known_limitations]]",
        'description = "controlled linker script and a three-file program, not a vendor SDK or a customer image"',
        "",
        "[[known_limitations]]",
        'description = "the build directory is mapped to . with -ffile-prefix-map, so DW_AT_comp_dir names no machine path"',
        "",
        "[[files]]",
        'path = "firmware.elf"',
        "",
    ]
    return "\n".join(lines)


def update_manifest(entries: list[dict[str, str]]) -> None:
    path = ROOT / "fixtures" / "manifest.json"
    existing = json.loads(path.read_text(encoding="utf-8"))
    kept = [e for e in existing["files"] if not e["path"].startswith("fixtures/elf/dwarf/")]
    generators = list(existing.get("generators", []))
    if "scripts/gen_dwarf_fixtures.py" not in generators:
        generators.append("scripts/gen_dwarf_fixtures.py")
    existing["generators"] = generators
    existing["files"] = sorted(kept + entries, key=lambda e: e["path"])
    path.write_text(json.dumps(existing, indent=2) + "\n", encoding="utf-8", newline="\n")
    print(f"manifest: {len(kept)} existing entries kept, {len(entries)} DWARF entries recorded")


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--force", action="store_true", help="overwrite the existing fixture set")
    args = parser.parse_args()
    gcc = shutil.which("arm-none-eabi-gcc")
    if gcc is None:
        sys.exit("arm-none-eabi-gcc not found; it is only needed to regenerate this set")
    if SET.exists():
        if not args.force:
            sys.exit(f"{SET.relative_to(ROOT)} exists; pass --force to regenerate it")
        shutil.rmtree(SET)
    entries = []
    for variant in VARIANTS:
        print(f"  {variant}")
        (SET / variant).mkdir(parents=True)
        commands = build(variant, gcc)
        assert_no_host_path(SET / variant / "firmware.elf")
        counts = debug_report(variant, gcc)
        print(f"    measured: {counts}")
        (SET / variant / "fixture.toml").write_text(
            fixture_toml(variant, gcc, commands, counts), encoding="utf-8", newline="\n"
        )
        for name, purpose in (("firmware.elf", "fixture-artifact"), ("fixture.toml", "fixture-support")):
            path = SET / variant / name
            entries.append({"path": path.relative_to(ROOT).as_posix(), "sha256": sha256(path),
                            "fixture": f"dwarf-{variant}", "purpose": purpose})
    update_manifest(entries)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
