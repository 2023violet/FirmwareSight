#!/usr/bin/env python3
r"""Generate the D11-3 frame size fixture set (ADR-0046) and record it in the fixture manifest.

One program in two versions (``fixtures/elf/frames/source/{v1,v2}``), each two C files and one assembly
file, built with ``-g -fstack-usage``. Both the ELF and GCC's ``.su`` files are committed:

- ``v1``      version 1 at ``-Os``. ``leaf`` reserves nothing; ``big_local`` holds a 256-byte buffer;
              ``scratch`` grows its frame with ``alloca`` (``.su`` says ``dynamic``); both files define a
              ``static helper``; ``asm_step`` has no CFI; ``Default_Handler`` has two weak aliases.
- ``v1-O0``   version 1 at ``-O0``. GCC sets up ``r7`` as a frame pointer, so the CFA moves off the stack
              pointer after the prologue; the frame sizes must still equal the ``.su`` rows.
- ``v2``      version 2 at ``-Os``: ``big_local``'s buffer is 512 bytes, ``retired`` is gone and
              ``log_event`` is new.

Each variant is built in a scratch directory outside the repository, from a copy of its sources, so the
``.su`` rows name ``src/<file>`` and DWARF names ``.`` for the build directory
(``-ffile-prefix-map``). ``assert_no_host_path`` refuses to commit a file that still names a machine path.
Nothing in the repository is deleted: the scratch directory is left to the system's temporary files.

Usage:  python scripts/gen_frames_fixtures.py [--force]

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
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SET = ROOT / "fixtures" / "elf" / "frames"
SOURCE = SET / "source"
LINKER = ROOT / "fixtures" / "elf" / "lto" / "source" / "firmware.ld"

BASE_FLAGS = ["-gdwarf-5", "-fstack-usage", "-mcpu=cortex-m4", "-mthumb", "-ffunction-sections", "-fdata-sections"]

# variant -> (source version, optimization, description)
VARIANTS = {
    "v1": ("v1", "-Os", "version 1 at -Os"),
    "v1-O0": ("v1", "-O0", "version 1 at -O0, where r7 serves as a frame pointer"),
    "v2": ("v2", "-Os", "version 2 at -Os: big_local's buffer doubled, retired removed, log_event added"),
}
UNITS = ("main.c", "other.c", "step.S")

DRIVE_PATH = re.compile(rb"[A-Za-z]:[\\/][^\x00\n\t]{2,}")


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
    """Build one variant in a scratch directory; copy its ELF and .su files into the set. Return its commands
    with the build directory written as ``<build>``."""
    version, optimization, _ = VARIANTS[variant]
    work = Path(tempfile.mkdtemp(prefix=f"fwsight-frames-{variant}-"))
    print(f"    build directory: {work}")
    (work / "src").mkdir()
    (work / "tmp").mkdir()
    for unit in UNITS:
        shutil.copyfile(SOURCE / version / unit, work / "src" / unit)
    env = dict(os.environ)
    for key in ("TMP", "TEMP", "TMPDIR"):
        env[key] = "tmp"
    flags = [optimization, *BASE_FLAGS]
    prefix_map = [f"-ffile-prefix-map={work}=.", f"-ffile-prefix-map={work.as_posix()}=."]
    shown_map = ["-ffile-prefix-map=<build>=."]
    commands = []
    objects = []
    for unit in UNITS:
        obj = unit.rsplit(".", 1)[0] + ".o"
        args = ["-c", f"src/{unit}", "-o", obj]
        run([gcc, *flags, *prefix_map, *args], work, env)
        commands.append(" ".join(["arm-none-eabi-gcc", *flags, *shown_map, *args]))
        objects.append(obj)
    link = ["-nostdlib", "-nostartfiles", "-e", "main", *objects, "-T"]
    run([gcc, *flags, *prefix_map, *link, str(LINKER), "-o", "firmware.elf"], work, env)
    commands.append(" ".join(["arm-none-eabi-gcc", *flags, *shown_map, *link,
                              "fixtures/elf/lto/source/firmware.ld", "-o", "firmware.elf"]))
    out = SET / variant
    out.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(work / "firmware.elf", out / "firmware.elf")
    for unit in UNITS:
        su = work / (unit.rsplit(".", 1)[0] + ".su")
        if su.exists():
            # GCC writes text in the host's line endings; the committed copy uses \n.
            text = su.read_text(encoding="utf-8").replace("\r\n", "\n")
            (out / su.name).write_text(text, encoding="utf-8", newline="\n")
    return commands


def assert_no_host_path(path: Path) -> None:
    data = path.read_bytes()
    for needle in {str(ROOT).encode(), ROOT.as_posix().encode(), tempfile.gettempdir().encode()}:
        if needle in data:
            sys.exit(f"{path} names a machine directory; refusing to commit it")
    found = DRIVE_PATH.search(data)
    if found:
        sys.exit(f"{path} contains a drive path ({found.group(0)[:60]!r}); refusing to commit it")


def frame_report(variant: str, gcc: str) -> dict[str, int]:
    """Count what the variant actually produced, so the recorded expectations are measured, not assumed."""
    readelf = gcc.replace("gcc", "readelf")
    frames = subprocess.run(
        [readelf, "--debug-dump=frames", str(SET / variant / "firmware.elf")], capture_output=True, text=True,
        check=True,
    ).stdout
    rows = [line for su in sorted((SET / variant).glob("*.su")) for line in su.read_text().splitlines() if line]
    return {
        "fdes": len(re.findall(r"\bFDE\b", frames)),
        "su_files": len(list((SET / variant).glob("*.su"))),
        "su_rows": len(rows),
        "su_dynamic_rows": sum(1 for row in rows if row.endswith("dynamic") or row.endswith("dynamic,bounded")),
        "cfa_on_r7": len(re.findall(r"DW_CFA_def_cfa_register: r7", frames)),
    }


def fixture_toml(variant: str, gcc: str, commands: list[str], counts: dict[str, int], files: list[str]) -> str:
    version, _, description = VARIANTS[variant]
    lines = [
        "# Provenance record for a committed D11-3 frame size fixture. Generated by scripts/gen_frames_fixtures.py.",
        "",
        f'fixture_id = "frames-{variant}"',
        f'purpose = "D11-3 frame size fixture set (ADR-0046), {variant} variant: {description}."',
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
        'rebuild_script = "scripts/gen_frames_fixtures.py"',
        f'sources = "fixtures/elf/frames/source/{version}"',
        'linker_script = "fixtures/elf/lto/source/firmware.ld"',
        "",
        "[measured]",
        *[f"{key} = {value}" for key, value in counts.items()],
        "",
        "[[known_limitations]]",
        'description = "a three-file program written to exercise frame sizes, not a vendor SDK or a customer image"',
        "",
        "[[known_limitations]]",
        'description = "built from a copy of the sources in a scratch directory mapped to . with -ffile-prefix-map, so no machine path is recorded"',
        "",
        *[line for name in files for line in ("[[files]]", f'path = "{name}"', "")],
    ]
    return "\n".join(lines)


def update_manifest(entries: list[dict[str, str]]) -> None:
    path = ROOT / "fixtures" / "manifest.json"
    existing = json.loads(path.read_text(encoding="utf-8"))
    kept = [e for e in existing["files"] if not e["path"].startswith("fixtures/elf/frames/")]
    generators = list(existing.get("generators", []))
    if "scripts/gen_frames_fixtures.py" not in generators:
        generators.append("scripts/gen_frames_fixtures.py")
    existing["generators"] = generators
    existing["files"] = sorted(kept + entries, key=lambda e: e["path"])
    path.write_text(json.dumps(existing, indent=2) + "\n", encoding="utf-8", newline="\n")
    print(f"manifest: {len(kept)} existing entries kept, {len(entries)} frames entries recorded")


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
                            "fixture": "frames-source", "purpose": "fixture-support"})
    for variant in VARIANTS:
        print(f"  {variant}")
        commands = build(variant, gcc)
        out = SET / variant
        files = ["firmware.elf", *sorted(p.name for p in out.glob("*.su"))]
        for name in files:
            assert_no_host_path(out / name)
        counts = frame_report(variant, gcc)
        print(f"    measured: {counts}")
        (out / "fixture.toml").write_text(
            fixture_toml(variant, gcc, commands, counts, files), encoding="utf-8", newline="\n"
        )
        for name in [*files, "fixture.toml"]:
            path = out / name
            purpose = "fixture-artifact" if name == "firmware.elf" else "fixture-support"
            entries.append({"path": path.relative_to(ROOT).as_posix(), "sha256": sha256(path),
                            "fixture": f"frames-{variant}", "purpose": purpose})
    update_manifest(entries)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
