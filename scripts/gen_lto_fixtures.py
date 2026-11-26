#!/usr/bin/env python3
r"""Generate the D10 LTO fixture set (ADR-0043) and record it in the fixture manifest.

Why four builds of one source tree: the defects ADR-0043 fixes are what link-time optimization does to an
otherwise unchanged program, so every variant compiles the same three files and only the LTO switches
differ. A diff between any two of them shows LTO's effect and nothing else:

- ``nolto``     no LTO. GCC still makes ``.isra`` / ``.constprop`` clones and ``.part`` fragments at -Os,
                and the ELF carries ARM mapping symbols (``$t``, ``$d``) and FILE symbols, as every build does.
- ``full``      every file with ``-flto``, ``-flto-partition=max`` so the link has several ltrans partitions
                and statics referenced across them are promoted and renamed ``.lto_priv.N``.
- ``partial``   as ``full`` except ``anchor.c``, built with ``-fno-lto``: the MAP then holds ltrans
                partitions *and* an ordinary object, the configuration of the user report.
- ``one``       every file with ``-flto -flto-partition=one``: a single ltrans partition.

The sources also produce, on purpose:

- a global ``filter_table`` that LTO localizes (``R`` -> ``r``);
- a ``static`` and a global function of the same name in two files (``scale``);
- ``.data`` followed by an 8-byte-aligned ``.bss``, so RAM has a 4-byte alignment gap (ADR-0043 D5).

GCC writes ltrans objects to its temporary directory, and GNU ld prints their full path in the MAP. The
builds run with TMP/TEMP/TMPDIR set to a relative directory so no machine path reaches a committed MAP;
``assert_no_absolute_paths`` refuses to write one anyway.

Usage:  python scripts/gen_lto_fixtures.py [--force]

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
SET = ROOT / "fixtures" / "elf" / "lto"
ABSOLUTE_PATH_RE = re.compile(r"^[A-Za-z]:[\\/]|^/Users/|^/home/|^/tmp/|^/var/")

ANCHOR = r"""/*
 * FirmwareSight D10 LTO fixture: the anchor. In the ``partial`` variant this file is built with -fno-lto,
 * like the startup and vector files of a real project, so it stays an ordinary object in the MAP.
 */
#include "fixture.h"

int scale(int v);                          /* the global one, in telemetry.c */

unsigned int boot_flags = 0x5aa5u;         /* .data: 4 bytes, so .bss below starts after a gap */

int main(void)
{
    struct sample s = { 3, 4, 5 };
    int acc = 0;
    for (int i = 0; i < 8; ++i) {
        acc += control_step(&s, i);
        acc += scale(i);
    }
    return acc + (int)boot_flags + telemetry_flush(acc);
}
"""

CONTROL = r"""/*
 * FirmwareSight D10 LTO fixture: the control loop. Statics here are called from more than one function, so
 * with -flto-partition=max they are referenced across partitions and promoted as ``name.lto_priv.N``.
 */
#include "fixture.h"

/* A global table read only in this file: LTO sees every use and localizes it (R -> r). */
const int filter_table[16] = { 1, 3, 5, 7, 9, 11, 13, 15, 17, 19, 21, 23, 25, 27, 29, 31 };

/* Same name as the global ``scale`` in telemetry.c: a static and a global of one name. */
static int __attribute__((noinline)) scale(int v)
{
    return v * filter_table[v & 15];
}

/* Uses one field of a struct passed by pointer: a candidate for IPA-SRA (``.isra``). */
static int __attribute__((noinline)) gain_of(const struct sample *s)
{
    return s->gain * 7 + filter_table[s->gain & 15];
}

/* Always called with mode 2: a candidate for constant-propagation cloning (``.constprop``). */
static int __attribute__((noinline)) shaped(int v, int mode)
{
    if (mode == 1) {
        return v + filter_table[3];
    }
    if (mode == 2) {
        return v * 3 - filter_table[5];
    }
    return v ^ filter_table[7];
}

/* A cheap, likely test in front of a large cold body, and not marked noinline: partial inlining copies the
 * test into each caller and splits the body off as ``trip_resolve.part.0`` (a fragment). */
static int trip_resolve(int v)
{
    if (__builtin_expect(v < 100, 1)) {
        return v;
    }
    int acc = 0;
    for (int i = 0; i < 48; ++i) {
        acc += (v >> (i & 7)) * filter_table[i & 15];
        acc ^= acc << 3;
        acc += i * filter_table[(i * 5) & 15];
        acc -= (acc >> 5) * filter_table[(i * 3) & 15];
        if (acc & 0x100) {
            acc = acc * 7 + filter_table[(i + v) & 15];
        }
    }
    return acc;
}

int control_step(struct sample *s, int i)
{
    return scale(i) + gain_of(s) + shaped(i, 2) + trip_resolve(i * 13);
}

int control_idle(struct sample *s)
{
    return gain_of(s) + shaped(s->offset, 2) + trip_resolve(s->offset);
}
"""

TELEMETRY = r"""/*
 * FirmwareSight D10 LTO fixture: telemetry. Holds the global ``scale`` and the 8-byte aligned RAM buffer.
 */
#include "fixture.h"

/* .bss, 8-byte aligned: with boot_flags (4 bytes of .data) in front, RAM has a 4-byte alignment gap. */
static unsigned long long frames[24] __attribute__((aligned(8)));

int scale(int v)
{
    return v * 5 + 1;
}

int telemetry_flush(int value)
{
    struct sample s = { value, value >> 1, value >> 2 };
    frames[value & 15] += (unsigned long long)value;
    return (int)frames[3] + control_idle(&s);
}
"""

HEADER = r"""#ifndef FIXTURE_H
#define FIXTURE_H

struct sample {
    int gain;
    int offset;
    int bias;
};

int control_step(struct sample *s, int i);
int control_idle(struct sample *s);
int telemetry_flush(int value);

#endif
"""

LINKER_SCRIPT = r"""/*
 * Controlled ROM/RAM layout for the D10 LTO fixture set. RAM (rwx) is live storage, ROM (rx) the load image.
 * .bss is 8-byte aligned and follows a 4-byte .data, so the RAM region holds a 4-byte alignment gap.
 */
MEMORY {
  ROM (rx)  : ORIGIN = 0x08000000, LENGTH = 64K
  RAM (rwx) : ORIGIN = 0x20000000, LENGTH = 16K
}

SECTIONS {
  .text : { *(.text*) } > ROM
  .rodata : { *(.rodata*) } > ROM
  .data : { *(.data*) } > RAM AT> ROM
  .bss (NOLOAD) : ALIGN(8) { *(.bss*) *(COMMON) } > RAM
}
"""

SOURCES = {
    "anchor.c": ANCHOR,
    "control.c": CONTROL,
    "telemetry.c": TELEMETRY,
    "fixture.h": HEADER,
}

BASE_FLAGS = ["-g0", "-Os", "-mcpu=cortex-m4", "-mthumb", "-ffunction-sections", "-fdata-sections"]

# variant -> (per-file extra compile flags, extra link flags, description)
VARIANTS = {
    "nolto": (
        {"anchor.c": [], "control.c": [], "telemetry.c": []},
        [],
        "no LTO: GCC clones and fragments, ARM mapping symbols and FILE symbols, ordinary objects",
    ),
    "full": (
        {name: ["-flto", "-flto-partition=max"] for name in ("anchor.c", "control.c", "telemetry.c")},
        ["-flto", "-flto-partition=max"],
        "full LTO with several ltrans partitions: localized globals and .lto_priv renames",
    ),
    "partial": (
        {
            "anchor.c": ["-fno-lto"],
            "control.c": ["-flto", "-flto-partition=max"],
            "telemetry.c": ["-flto", "-flto-partition=max"],
        },
        ["-flto", "-flto-partition=max"],
        "partial LTO: ltrans partitions plus one ordinary object built with -fno-lto",
    ),
    "one": (
        {name: ["-flto", "-flto-partition=one"] for name in ("anchor.c", "control.c", "telemetry.c")},
        ["-flto", "-flto-partition=one"],
        "LTO with a single ltrans partition",
    ),
}


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def tool_version(exe: str) -> str:
    out = subprocess.run([exe, "--version"], capture_output=True, text=True, check=True)
    return out.stdout.splitlines()[0].strip()


def run(cmd: list[str], cwd: Path, env: dict[str, str]) -> str:
    printable = " ".join(cmd)
    print(f"    $ {printable}")
    result = subprocess.run(cmd, cwd=cwd, capture_output=True, text=True, env=env)
    if result.returncode != 0:
        sys.exit(f"command failed: {printable}\n{result.stdout}\n{result.stderr}")
    return result.stdout


def build(variant: str, gcc: str) -> list[str]:
    per_file, link_extra, _ = VARIANTS[variant]
    out = SET / variant
    work = out / "build"
    if work.exists():
        shutil.rmtree(work)
    (work / "tmp").mkdir(parents=True)
    env = dict(os.environ)
    for key in ("TMP", "TEMP", "TMPDIR"):
        env[key] = "tmp"
    commands = []
    objects = []
    for name in ("anchor.c", "control.c", "telemetry.c"):
        obj = name.replace(".c", ".o")
        cmd = [gcc, *BASE_FLAGS, *per_file[name], "-I", "../../source", "-c", f"../../source/{name}", "-o", obj]
        run(cmd, work, env)
        commands.append(" ".join(["arm-none-eabi-gcc", *cmd[1:]]))
        objects.append(obj)
    link = [
        gcc, *BASE_FLAGS, *link_extra, "-nostdlib", "-nostartfiles", "-e", "main", *objects,
        "-T", "../../source/firmware.ld", "-Wl,-Map=../firmware.map", "-o", "../firmware.elf",
    ]
    run(link, work, env)
    commands.append(" ".join(["arm-none-eabi-gcc", *link[1:]]))
    relativize_temp_paths(out / "firmware.map", work)
    shutil.rmtree(work)
    return commands


def relativize_temp_paths(mapfile: Path, work: Path) -> None:
    r"""GCC resolves its temporary directory to an absolute path, so GNU ld prints each ltrans object as
    `<build dir>\tmp\ccXXXXXX.ltransN.ltrans.o`. The build directory prefix is cut, leaving `tmp\cc...`; nothing
    else in the MAP is touched. A real project's MAP prints the machine's own temporary directory there."""
    text = mapfile.read_text(encoding="utf-8")
    for prefix in {str(work) + "\\", str(work).replace("\\", "/") + "/"}:
        text = text.replace(prefix, "")
    mapfile.write_text(text, encoding="utf-8", newline="")


def assert_no_absolute_paths(path: Path) -> None:
    for lineno, line in enumerate(path.read_text(encoding="utf-8", errors="replace").splitlines(), 1):
        for token in line.strip().split():
            if ABSOLUTE_PATH_RE.match(token):
                sys.exit(f"{path}:{lineno} contains an absolute path ({token!r}); refusing to commit it")


def symbol_report(variant: str, gcc: str) -> dict[str, int]:
    """Count what the variant actually produced, so the recorded expectations are measured, not assumed."""
    readelf = gcc.replace("gcc", "readelf")
    table = subprocess.run(
        [readelf, "-sW", str(SET / variant / "firmware.elf")], capture_output=True, text=True, check=True
    ).stdout
    names = [line.split()[-1] for line in table.splitlines() if re.match(r"\s*\d+:", line) and len(line.split()) >= 8]
    kinds = [line.split()[3] for line in table.splitlines() if re.match(r"\s*\d+:", line) and len(line.split()) >= 8]
    mapfile = (SET / variant / "firmware.map").read_text(encoding="utf-8", errors="replace")
    return {
        "mapping": sum(1 for n in names if re.fullmatch(r"\$[atdx](\..*)?", n)),
        "file": sum(1 for k in kinds if k == "FILE"),
        "lto_priv": sum(1 for n in names if ".lto_priv." in n),
        "isra": sum(1 for n in names if ".isra." in n),
        "constprop": sum(1 for n in names if ".constprop." in n),
        "part": sum(1 for n in names if ".part." in n),
        "ltrans_objects": len(set(re.findall(r"[\w.-]*\.ltrans\d+\.ltrans\.o", mapfile))),
    }


def fixture_toml(variant: str, gcc: str, commands: list[str], counts: dict[str, int]) -> str:
    _, _, description = VARIANTS[variant]
    lines = [
        "# Provenance record for a committed D10 LTO fixture. Generated by scripts/gen_lto_fixtures.py.",
        "",
        f'fixture_id = "lto-{variant}"',
        f'purpose = "D10 LTO fixture set (ADR-0043), {variant} variant: {description}."',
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
        'rebuild_script = "scripts/gen_lto_fixtures.py"',
        "",
        "[measured]",
        *[f"{key} = {value}" for key, value in counts.items()],
        "",
        "[[known_limitations]]",
        'description = "controlled linker script and a three-file program, not a vendor SDK or a customer image"',
        "",
        "[[known_limitations]]",
        'description = "the build directory prefix of each ltrans object path in the MAP was cut to tmp/ (relativize_temp_paths); a real MAP prints the machine temporary directory there"',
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
    kept = [e for e in existing["files"] if not e["path"].startswith("fixtures/elf/lto/")]
    generators = list(existing.get("generators", []))
    if "scripts/gen_lto_fixtures.py" not in generators:
        generators.append("scripts/gen_lto_fixtures.py")
    existing["generators"] = generators
    existing["files"] = sorted(kept + entries, key=lambda e: e["path"])
    path.write_text(json.dumps(existing, indent=2) + "\n", encoding="utf-8", newline="\n")
    print(f"manifest: {len(kept)} existing entries kept, {len(entries)} LTO entries recorded")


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
    source = SET / "source"
    source.mkdir(parents=True)
    for name, text in SOURCES.items():
        (source / name).write_text(text, encoding="utf-8", newline="\n")
    (source / "firmware.ld").write_text(LINKER_SCRIPT, encoding="utf-8", newline="\n")

    entries = []
    for name in sorted([*SOURCES, "firmware.ld"]):
        path = source / name
        entries.append({"path": path.relative_to(ROOT).as_posix(), "sha256": sha256(path),
                        "fixture": "lto-source", "purpose": "fixture-support"})
    for variant in VARIANTS:
        print(f"  {variant}")
        (SET / variant).mkdir()
        commands = build(variant, gcc)
        assert_no_absolute_paths(SET / variant / "firmware.map")
        counts = symbol_report(variant, gcc)
        print(f"    measured: {counts}")
        (SET / variant / "fixture.toml").write_text(
            fixture_toml(variant, gcc, commands, counts), encoding="utf-8", newline="\n"
        )
        for name, purpose in (("firmware.elf", "fixture-artifact"), ("firmware.map", "fixture-artifact"),
                              ("fixture.toml", "fixture-support")):
            path = SET / variant / name
            entries.append({"path": path.relative_to(ROOT).as_posix(), "sha256": sha256(path),
                            "fixture": f"lto-{variant}", "purpose": purpose})
    update_manifest(entries)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
