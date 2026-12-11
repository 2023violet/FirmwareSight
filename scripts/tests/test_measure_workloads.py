#!/usr/bin/env python3
"""The workload harness reads each child's own peak memory, its exit code and its stderr (PERF-03).

`scripts/measure_workloads.py` is how `04_TECH/06_PERFORMANCE_BUDGETS.md`'s peak-RSS row gets a
number. A harness that read the wrong process, or a sampled value that missed the peak, would print
a plausible figure that means nothing, so these tests give it children whose peak is known.

Run them with:

    python -m unittest discover -s scripts/tests -v
"""

from __future__ import annotations

import importlib.util
import sys
import unittest
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]

_spec = importlib.util.spec_from_file_location("measure_workloads", REPO / "scripts" / "measure_workloads.py")
assert _spec is not None and _spec.loader is not None
harness = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(harness)

# Writes every byte of 256 MiB, so each page is resident rather than a shared zero page. The size is
# far above any floor a host adds: on Linux a child's ru_maxrss also counts the high-water mark of the
# memory it replaced at exec, which under vfork is this test process's own.
TOUCH_256_MIB = "b = bytearray(b'\\x01') * (256 * 1024 * 1024); b[-1] = 2"


class RunMeasuredTests(unittest.TestCase):
    def test_the_peak_is_the_childs_own_and_is_not_missed_after_it_exits(self) -> None:
        _, _, _, (idle, _) = harness.run_measured([sys.executable, "-c", "pass"])
        _, _, _, (busy, _) = harness.run_measured([sys.executable, "-c", TOUCH_256_MIB])
        self.assertIsNotNone(idle, "this host must report a peak")
        self.assertIsNotNone(busy, "this host must report a peak")
        # The 256 MiB were freed before the child exited, so only a true peak, read after the exit,
        # can still hold them.
        self.assertGreaterEqual(busy, 256.0)
        self.assertGreaterEqual(busy - idle, 200.0, f"idle {idle} MiB, busy {busy} MiB")

    def test_the_exit_code_and_stderr_come_back_unchanged(self) -> None:
        code, stderr, total_ms, _ = harness.run_measured(
            # Raw UTF-8 bytes, as the Rust CLI writes them, whatever this host's console code page.
            [sys.executable, "-c", "import sys; sys.stderr.buffer.write('hash 1 ms, é\\n'.encode()); sys.exit(3)"]
        )
        self.assertEqual(code, 3)
        self.assertIn("hash 1 ms, é", stderr)
        self.assertGreater(total_ms, 0.0)


if __name__ == "__main__":
    unittest.main()
