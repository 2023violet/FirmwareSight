#!/usr/bin/env python3
r"""Generate the D11-2 struct and union layout fixture set (ADR-0046) and record it in the fixture manifest.

Two versions of one two-file program (``fixtures/elf/layout/source/{v1,v2}``), built with ``-g``:

- ``v1``          version 1, DWARF 5. Bitfields carry ``DW_AT_data_bit_offset``.
- ``v2``          version 2, DWARF 5: ``sensor_frame`` reordered, a bitfield added to ``ctrl_reg_t``,
                  ``calib`` grown, ``legacy`` replaced by ``log_entry``. ``word`` and ``shared_cfg`` unchanged.
- ``v1-dwarf4``   version 1 again, DWARF 4. Bitfields carry the older ``DW_AT_bit_offset`` counted from the
                  storage unit's most significant bit, so the reader must place them the same as in ``v1``.

Both files define a ``struct state`` of their own, so the name is ambiguous in every build.

Only the ELF is committed: layout reads DWARF, not the MAP. DWARF records the build directory
(``DW_AT_comp_dir``), so every compile and the link run with ``-ffile-prefix-map=<build dir>=.``, and
``assert_no_host_path`` refuses to commit an image that still names the build directory or any drive path.

Usage:  python scripts/gen_layout_fixtures.py [--force]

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
SET = ROOT / "fixtures" / "elf" / "layout"
SOURCE = SET / "source"
LINKER = "../../../lto/source/firmware.ld"

BASE_FLAGS = ["-Os", "-mcpu=cortex-m4", "-mthumb", "-ffunction-sections", "-fdata-sections"]

# variant -> (source version, debug flag, description)
VARIANTS = {
    "v1": ("v1", "-gdwarf-5", "version 1 with DWARF 5"),
    "v2": ("v2", "-gdwarf-5", "version 2 with DWARF 5: reordered, grown, added and removed types"),
    "v1-dwarf4": ("v1", "-gdwarf-4", "version 1 with DWARF 4, whose bitfields use DW_AT_bit_offset"),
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
    version, debug, _ = VARIANTS[variant]
    out = SET / variant
    work = out / "build"
    if work.exists():
        shutil.rmtree(work)
    (work / "tmp").mkdir(parents=True)
    env = dict(os.environ)
    for key in ("TMP", "TEMP", "TMPDIR"):
        env[key] = "tmp"
    flags = [debug, *BASE_FLAGS]
    prefix_map = [f"-ffile-prefix-map={work}=.", f"-ffile-prefix-map={work.as_posix()}=."]
    shown_map = ["-ffile-prefix-map=<build>=."]
    commands = []
    objects = []
    for name in ("main.c", "other.c"):
        obj = name.replace(".c", ".o")
        args = ["-I", f"../../source/{version}", "-c", f"../../source/{version}/{name}", "-o", obj]
        run([gcc, *flags, *prefix_map, *args], work, env)
        commands.append(" ".join(["arm-none-eabi-gcc", *flags, *shown_map, *args]))
        objects.append(obj)
    link = ["-nostdlib", "-nostartfiles", "-e", "main", *objects, "-T", LINKER, "-o", "../firmware.elf"]
    run([gcc, *flags, *prefix_map, *link], work, env)
    commands.append(" ".join(["arm-none-eabi-gcc", *flags, *shown_map, *link]))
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
        "structure_types": len(re.findall(r"DW_TAG_structure_type", info)),
        "union_types": len(re.findall(r"DW_TAG_union_type", info)),
        "data_bit_offset": len(re.findall(r"DW_AT_data_bit_offset", info)),
        "bit_offset": len(re.findall(r"DW_AT_bit_offset", info)),
    }


def fixture_toml(variant: str, gcc: str, commands: list[str], counts: dict[str, int]) -> str:
    version, _, description = VARIANTS[variant]
    lines = [
        "# Provenance record for a committed D11-2 layout fixture. Generated by scripts/gen_layout_fixtures.py.",
        "",
        f'fixture_id = "layout-{variant}"',
        f'purpose = "D11-2 layout fixture set (ADR-0046), {variant} variant: {description}."',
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
        'rebuild_script = "scripts/gen_layout_fixtures.py"',
        f'sources = "fixtures/elf/layout/source/{version}"',
        'linker_script = "fixtures/elf/lto/source/firmware.ld"',
        "",
        "[measured]",
        *[f"{key} = {value}" for key, value in counts.items()],
        "",
        "[[known_limitations]]",
        'description = "a two-file program written to exercise layout, not a vendor SDK or a customer image"',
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
    kept = [e for e in existing["files"] if not e["path"].startswith("fixtures/elf/layout/")]
    generators = list(existing.get("generators", []))
    if "scripts/gen_layout_fixtures.py" not in generators:
        generators.append("scripts/gen_layout_fixtures.py")
    existing["generators"] = generators
    existing["files"] = sorted(kept + entries, key=lambda e: e["path"])
    path.write_text(json.dumps(existing, indent=2) + "\n", encoding="utf-8", newline="\n")
    print(f"manifest: {len(kept)} existing entries kept, {len(entries)} layout entries recorded")


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--force", action="store_true", help="overwrite the existing fixture set")
    args = parser.parse_args()
    gcc = shutil.which("arm-none-eabi-gcc")
    if gcc is None:
        sys.exit("arm-none-eabi-gcc not found; it is only needed to regenerate this set")
    existing = [SET / variant for variant in VARIANTS if (SET / variant).exists()]
    if existing and not args.force:
        sys.exit(f"{existing[0].relative_to(ROOT)} exists; pass --force to regenerate the set (files are overwritten)")
    entries = []
    for source in sorted(SOURCE.rglob("*")):
        if source.is_file():
            entries.append({"path": source.relative_to(ROOT).as_posix(), "sha256": sha256(source),
                            "fixture": "layout-source", "purpose": "fixture-support"})
    for variant in VARIANTS:
        print(f"  {variant}")
        (SET / variant).mkdir(parents=True, exist_ok=True)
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
                            "fixture": f"layout-{variant}", "purpose": purpose})
    update_manifest(entries)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
