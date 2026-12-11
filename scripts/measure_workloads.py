#!/usr/bin/env python3
"""Measure the P0 size-guard and analysis workload, and print rows for the performance report.

Every number in the emitted table is read from a real run of the release binary on this machine:
stage timings come from the CLI's own stderr diagnostics line, and the total is measured around
the process. Nothing is estimated, and a workload that was not run is reported as such.

Peak memory is read from the operating system for each run, after the process has exited, so it
is exact rather than sampled (PERF-03; P0 left the column NOT MEASURED because polling misses the
peak of a process that lives for milliseconds):

- Windows: `GetProcessMemoryInfo` on the child's process handle, which `subprocess` keeps open
  after the child exits. The peak working set is the column; the peak commit is printed beside it.
- Linux and macOS: the `ru_maxrss` that `os.wait4` returns for that child. On Linux it also counts
  the high-water mark of the memory the child replaced at exec, which under vfork is this script's
  own, so a reading there is never below this script's peak (some tens of MiB). The large rows are
  the child's; a few-MiB fixture row is not.

The CLI itself is unchanged and takes no new dependency: the harness asks the operating system.

Usage:
    python scripts/measure_workloads.py            # real fixtures + generated workloads
    python scripts/measure_workloads.py --runs 5   # repeat count (default 3)
"""

from __future__ import annotations

import argparse
import ctypes
import os
import platform
import re
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BIN = ROOT / "target" / "release" / ("fwsight.exe" if platform.system() == "Windows" else "fwsight")

DIAGNOSTICS = re.compile(
    r"hash (?P<hash>\d+) ms, read (?P<read>\d+) ms, parse (?P<parse>\d+) ms, "
    r"normalize (?P<normalize>\d+) ms"
)
ERROR_LINE = re.compile(r"^error: (.*?) \(code (ERR-[A-Z]+-\d+)", re.MULTILINE)

WORKLOADS = (
    ("fixtures/elf/p0-basic/firmware.elf", "real ELF fixture", None),
    ("fixtures/elf/p0-dual-region/firmware.elf", "real ELF fixture + GNU ld MAP",
     "fixtures/elf/p0-dual-region/firmware.map"),
    ("fixtures/generated/guard-100mib.elf", "Synthetic Performance Workload", None),
    ("fixtures/generated/guard-256mib.elf", "Synthetic Performance Workload", None),
    ("fixtures/generated/guard-512mib.elf", "Synthetic Performance Workload", None),
    ("fixtures/generated/guard-over-512mib.elf", "Synthetic Performance Workload", None),
)


def measure(path: Path, map_path: Path | None) -> dict:
    argv = [str(BIN), "analyze", str(path)]
    if map_path is not None:
        argv += ["--map", str(map_path)]

    # One cold run so the first sample is not paying for the operating system's page cache being
    # cold on a gigabyte file, then timed repeats.
    # Output discarded, not decoded: the CLI writes UTF-8, and decoding it with the console's code
    # page (GBK on a Chinese Windows) raised in the reader thread.
    subprocess.run(argv, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=False)

    rows: list[dict] = []
    for _ in range(runs):
        exit_code, stderr, total_ms, peak = run_measured(argv)

        match = DIAGNOSTICS.search(stderr)
        error = ERROR_LINE.search(stderr)
        rows.append(
            {
                "total_ms": round(total_ms, 1),
                "peak_mib": peak[0],
                "commit_mib": peak[1],
                "exit": exit_code,
                "hash": int(match.group("hash")) if match else None,
                "read": int(match.group("read")) if match else None,
                "parse": int(match.group("parse")) if match else None,
                "normalize": int(match.group("normalize")) if match else None,
                "result": "accepted" if exit_code == 0 else f"rejected: {error.group(1) if error else 'unknown'}",
                "code": error.group(2) if error else "",
            }
        )

    return {
        "bytes": path.stat().st_size,
        "rows": rows,
        "best": min(rows, key=lambda row: float(row["total_ms"])),
    }


MIB = 1024 * 1024


class _ProcessMemoryCounters(ctypes.Structure):
    """`PROCESS_MEMORY_COUNTERS` from psapi.h."""

    _fields_ = [
        ("cb", ctypes.c_uint32),
        ("PageFaultCount", ctypes.c_uint32),
        ("PeakWorkingSetSize", ctypes.c_size_t),
        ("WorkingSetSize", ctypes.c_size_t),
        ("QuotaPeakPagedPoolUsage", ctypes.c_size_t),
        ("QuotaPagedPoolUsage", ctypes.c_size_t),
        ("QuotaPeakNonPagedPoolUsage", ctypes.c_size_t),
        ("QuotaNonPagedPoolUsage", ctypes.c_size_t),
        ("PagefileUsage", ctypes.c_size_t),
        ("PeakPagefileUsage", ctypes.c_size_t),
    ]


def run_measured(argv: list[str]) -> tuple[int, str, float, tuple[float | None, float | None]]:
    """Run `argv` once: exit code, stderr, wall milliseconds, and (peak MiB, peak commit MiB).

    stderr goes to a temporary file rather than a pipe, so nothing has to read it while the child
    runs and the wait below is the only wait. A peak the host cannot report is None, never a guess.
    """
    import tempfile

    with tempfile.TemporaryFile() as err:
        started = time.perf_counter()
        child = subprocess.Popen(argv, stdout=subprocess.DEVNULL, stderr=err)
        if platform.system() == "Windows":
            child.wait()
            total_ms = (time.perf_counter() - started) * 1000.0
            counters = _ProcessMemoryCounters()
            counters.cb = ctypes.sizeof(counters)
            psapi = ctypes.WinDLL("psapi")
            psapi.GetProcessMemoryInfo.argtypes = [ctypes.c_void_p, ctypes.c_void_p, ctypes.c_uint32]
            # `_handle` is the child's process handle; it stays open until `child` is collected.
            ok = psapi.GetProcessMemoryInfo(int(child._handle), ctypes.byref(counters), counters.cb)
            peak = (
                (round(counters.PeakWorkingSetSize / MIB, 1), round(counters.PeakPagefileUsage / MIB, 1))
                if ok
                else (None, None)
            )
            exit_code = child.returncode
        else:
            _, status, usage = os.wait4(child.pid, 0)
            total_ms = (time.perf_counter() - started) * 1000.0
            exit_code = os.waitstatus_to_exitcode(status)
            child.returncode = exit_code
            # ru_maxrss is KiB on Linux and bytes on macOS.
            scale = 1 if platform.system() == "Darwin" else 1024
            peak = (round(usage.ru_maxrss * scale / MIB, 1), None)
        err.seek(0)
        stderr = err.read().decode("utf-8", errors="replace")
    return exit_code, stderr, total_ms, peak


def measure_diff(old: Path, new: Path, old_map: Path | None, new_map: Path | None) -> dict:
    """`fwsight diff --json` on one pair: wall time and peak memory, the median and the maximum."""
    argv = [str(BIN), "diff", str(old), str(new), "--json"]
    if old_map is not None and new_map is not None:
        argv += ["--old-map", str(old_map), "--new-map", str(new_map)]
    subprocess.run(argv, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=False)
    rows = [run_measured(argv) for _ in range(runs)]
    return {
        "exit": sorted({row[0] for row in rows}),
        "total_ms": median([row[2] for row in rows]),
        "peak_mib": max((row[3][0] for row in rows if row[3][0] is not None), default=None),
        "commit_mib": max((row[3][1] for row in rows if row[3][1] is not None), default=None),
    }


def mib(value: float | None) -> str:
    return "NOT MEASURED" if value is None else f"{value:,.1f}"


def median(values: list[float]) -> float:
    ordered = sorted(values)
    middle = len(ordered) // 2
    if len(ordered) % 2:
        return ordered[middle]
    return (ordered[middle - 1] + ordered[middle]) / 2


runs = 3


def main(argv: list[str]) -> int:
    global runs
    parser = argparse.ArgumentParser(description="Measure the P0 analysis workloads.")
    parser.add_argument("--runs", type=int, default=3, help="timed repetitions per workload")
    parser.add_argument(
        "--extra",
        action="append",
        default=[],
        metavar="ELF[,MAP]",
        help="also analyze this ELF (with its MAP), e.g. a real build or a large synthetic link. Repeatable",
    )
    parser.add_argument(
        "--diff",
        action="append",
        default=[],
        metavar="OLD,NEW[,OLD_MAP,NEW_MAP]",
        help="also time `fwsight diff --json` on this pair and record its peak memory. Repeatable",
    )
    args = parser.parse_args(argv[1:])
    runs = max(1, args.runs)

    if not BIN.exists():
        print(
            f"{BIN.name} not found. Build it first:\n"
            "  cargo build --release -p fwsight\n"
            "  python scripts/gen_p0_workload.py",
            file=sys.stderr,
        )
        return 1

    print(
        "| workload | file size | hash ms | read ms | parse ms | normalize ms | total ms | "
        "peak MiB | peak commit MiB | exit | result |"
    )
    print("| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |")

    extras = []
    for spec in args.extra:
        elf, _, map_ = spec.partition(",")
        extras.append((elf, "--extra + MAP" if map_ else "--extra", map_ or None))
    for rel, kind, map_rel in (*WORKLOADS, *extras):
        path = ROOT / rel
        if not path.exists():
            print(
                f"| `{Path(rel).name}` ({kind}) | - | - | - | - | - | - | - | - | - | "
                "NOT RUN (workload missing; run scripts/gen_p0_workload.py) |"
            )
            continue
        out = measure(path, ROOT / map_rel if map_rel else None)
        best = out["best"]
        totals = [float(row["total_ms"]) for row in out["rows"]]
        # The largest peak of the repeats: a budget is about the worst run, not the best one.
        peaks = [row["peak_mib"] for row in out["rows"] if row["peak_mib"] is not None]
        commits = [row["commit_mib"] for row in out["rows"] if row["commit_mib"] is not None]
        print(
            f"| `{path.name}` ({kind}) | {out['bytes']:,} | {best['hash']} | {best['read']} | "
            f"{best['parse']} | {best['normalize']} | {median(totals):.1f} (median of {len(totals)}) | "
            f"{mib(max(peaks, default=None))} | {mib(max(commits, default=None))} | "
            f"{best['exit']} | {best['result']} {best['code']} |"
        )

    if args.diff:
        print()
        print("| diff pair | total ms | peak MiB | peak commit MiB | exit |")
        print("| --- | --- | --- | --- | --- |")
        for spec in args.diff:
            parts = [ROOT / part for part in spec.split(",")]
            if len(parts) not in (2, 4):
                print(f"--diff takes OLD,NEW or OLD,NEW,OLD_MAP,NEW_MAP, not {spec!r}", file=sys.stderr)
                return 2
            out = measure_diff(parts[0], parts[1], *(parts[2:] or [None, None]))
            label = f"`{parts[0].name}` -> `{parts[1].name}`" + (" with both MAPs" if len(parts) == 4 else "")
            print(
                f"| {label} | {out['total_ms']:.1f} (median of {runs}) | {mib(out['peak_mib'])} | "
                f"{mib(out['commit_mib'])} | {out['exit']} |"
            )

    print()
    print(f"- Host: {platform.system()} {platform.release()} ({platform.machine()})")
    print(f"- Python harness: {sys.version.split()[0]}")
    print(f"- Logical CPUs: {os.cpu_count()}")
    print("- Build profile: release (opt-level 3, lto thin, codegen-units 1), Cargo.lock as committed")
    print(f"- Binary: {BIN.relative_to(ROOT)}, {BIN.stat().st_size:,} bytes")
    print(
        "- Peak memory: the largest of the repeats. Windows reports the peak working set "
        "(GetProcessMemoryInfo); Linux and macOS report ru_maxrss from wait4"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
