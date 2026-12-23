#!/usr/bin/env python3
r"""Generate the script-reserve fixture set (ADR-0048) and record it in the fixture manifest.

One small program linked with ``fixtures/elf/reserve/source/firmware.ld``, whose last section holds nothing and
only moves the address, the way vendor scripts check that heap and stack still fit:

- ``v1``      3 bytes of alignment, then 0x200 + 0x400 reserved by the script.
- ``v2``      ``history`` grew by 256 bytes; the script is the same, so the reserve does not grow with it.
- ``none``    the same program as ``v1`` without that section.

Every variant also has the two sections that look alike and are not reservations: ``.noinit`` holds a C array and
``.asmstack`` holds space an assembly file sets aside, both under input section names without a leading dot.

Each variant is built in a scratch directory outside the repository, so the MAP names ``main.o`` and
``stack.o`` and nothing else. ``assert_no_host_path`` refuses to commit a file that names a machine path.
Nothing in the repository is deleted: the scratch directory is left to the system's temporary files.

Usage:  python scripts/gen_reserve_fixtures.py [--force]

Requires arm-none-eabi-gcc (checked with Arm GNU Toolchain 14.3.Rel1). The binaries are committed, so the
tests do NOT need the toolchain; only regenerating the set does.
"""

from __future__ import annotations

import argparse
import datetime
import hashlib
import json
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SET = ROOT / "fixtures" / "elf" / "reserve"
SOURCE = SET / "source"

FLAGS = ["-Os", "-mcpu=cortex-m4", "-mthumb", "-fdata-sections", "-ffunction-sections"]

# variant -> (compiler defines, linker defsyms, description)
VARIANTS = {
    "v1": ([], ["RESERVE=1"], "the script reserves 0x600 bytes after 3 bytes of alignment"),
    "v2": (["-DHISTORY=96"], ["RESERVE=1"], "history grew by 256 bytes; the reserve did not"),
    "none": ([], ["RESERVE=0"], "the v1 program without a reservation"),
}

DRIVE_PATH = re.compile(rb"[A-Za-z]:[\\/][^\x00\n\t]{2,}")


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def tool_version(exe: str) -> str:
    out = subprocess.run([exe, "--version"], capture_output=True, text=True, check=True)
    return out.stdout.splitlines()[0].strip()


def run(cmd: list[str], cwd: Path) -> None:
    printable = " ".join(cmd)
    print(f"    $ {printable}")
    result = subprocess.run(cmd, cwd=cwd, capture_output=True, text=True)
    if result.returncode != 0:
        sys.exit(f"command failed: {printable}\n{result.stdout}\n{result.stderr}")


def build(variant: str, gcc: str) -> list[str]:
    """Build one variant in a scratch directory and copy its ELF and MAP into the set. Return its commands."""
    defines, defsyms, _ = VARIANTS[variant]
    work = Path(tempfile.mkdtemp(prefix=f"fwsight-reserve-{variant}-"))
    print(f"    build directory: {work}")
    for source in ("main.c", "stack.S", "firmware.ld"):
        shutil.copyfile(SOURCE / source, work / source)
    link = ["-nostdlib", "-nostartfiles", "main.o", "stack.o", "-T", "firmware.ld",
            *[f"-Wl,--defsym={symbol}" for symbol in defsyms], "-Wl,-Map=firmware.map", "-o", "firmware.elf"]
    commands = []
    for args in (["-c", *defines, "main.c", "-o", "main.o"], ["-c", "stack.S", "-o", "stack.o"], link):
        run([gcc, *FLAGS, *args], work)
        commands.append(" ".join(["arm-none-eabi-gcc", *FLAGS, *args]))
    out = SET / variant
    out.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(work / "firmware.elf", out / "firmware.elf")
    # ld writes text in the host's line endings; the committed copy uses \n.
    (out / "firmware.map").write_bytes((work / "firmware.map").read_bytes().replace(b"\r\n", b"\n"))
    return commands


def assert_no_host_path(path: Path) -> None:
    data = path.read_bytes()
    for needle in {str(ROOT).encode(), ROOT.as_posix().encode(), tempfile.gettempdir().encode()}:
        if needle in data:
            sys.exit(f"{path} names a machine directory; refusing to commit it")
    found = DRIVE_PATH.search(data)
    if found:
        sys.exit(f"{path} contains a drive path ({found.group(0)[:60]!r}); refusing to commit it")


def measure(variant: str, gcc: str) -> dict[str, int]:
    """Read the section sizes back with readelf, so the recorded figures are measured, not assumed."""
    listing = subprocess.run([gcc.replace("gcc", "readelf"), "-SW", str(SET / variant / "firmware.elf")],
                             capture_output=True, text=True, check=True).stdout
    sizes = {}
    for key, name in {"bss": ".bss", "noinit": ".noinit", "asmstack": ".asmstack",
                      "reserve": "._user_heap_stack"}.items():
        found = re.search(rf"\] {re.escape(name)}\s+\S+\s+\S+\s+\S+\s+([0-9a-f]+)", listing)
        sizes[f"{key}_bytes"] = int(found[1], 16) if found else 0
    return sizes


def fixture_toml(variant: str, gcc: str, commands: list[str], sizes: dict[str, int]) -> str:
    lines = [
        "# Provenance record for a committed ADR-0048 fixture. Generated by scripts/gen_reserve_fixtures.py.",
        "",
        f'fixture_id = "reserve-{variant}"',
        f'purpose = "RAM reserved by the linker script (ADR-0048), {variant} variant: {VARIANTS[variant][2]}."',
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
        'rebuild_script = "scripts/gen_reserve_fixtures.py"',
        'sources = "fixtures/elf/reserve/source"',
        "",
        "[measured]",
        *[f"{key} = {value}" for key, value in sizes.items()],
        "",
        "[[known_limitations]]",
        'description = "a small program written to exercise the rule, not a vendor SDK or a customer image"',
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
    kept = [e for e in existing["files"] if not e["path"].startswith("fixtures/elf/reserve/")]
    generators = list(existing.get("generators", []))
    if "scripts/gen_reserve_fixtures.py" not in generators:
        generators.append("scripts/gen_reserve_fixtures.py")
    existing["generators"] = generators
    existing["files"] = sorted(kept + entries, key=lambda e: e["path"])
    path.write_text(json.dumps(existing, indent=2) + "\n", encoding="utf-8", newline="\n")
    print(f"manifest: {len(kept)} existing entries kept, {len(entries)} reserve entries recorded")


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
                            "fixture": "reserve-source", "purpose": "fixture-support"})
    for variant in VARIANTS:
        print(f"  {variant}")
        commands = build(variant, gcc)
        out = SET / variant
        for name in ("firmware.elf", "firmware.map"):
            assert_no_host_path(out / name)
        sizes = measure(variant, gcc)
        print(f"    measured: {sizes}")
        (out / "fixture.toml").write_text(fixture_toml(variant, gcc, commands, sizes), encoding="utf-8", newline="\n")
        for name in ("firmware.elf", "firmware.map", "fixture.toml"):
            purpose = "fixture-support" if name == "fixture.toml" else "fixture-artifact"
            entries.append({"path": (out / name).relative_to(ROOT).as_posix(), "sha256": sha256(out / name),
                            "fixture": f"reserve-{variant}", "purpose": purpose})
    update_manifest(entries)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
