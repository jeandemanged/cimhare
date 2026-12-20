# SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
# SPDX-License-Identifier: Apache-2.0

"""The stub describes the module, and the example fits the stub."""

import subprocess
import sys
from pathlib import Path

import pytest

pytest.importorskip("mypy")
ROOT = Path(__file__).parents[1]


def run(*args: object) -> None:
    command = [sys.executable, "-m", *map(str, args)]
    done = subprocess.run(command, cwd=ROOT, capture_output=True, text=True)
    assert done.returncode == 0, done.stdout + done.stderr


def test_stub():
    run("mypy.stubtest", "cimhare", "--allowlist", "tests/stubtest.txt")


def test_example(tmp_path):
    run("mypy", "--strict", "--cache-dir", tmp_path, "examples/tour.py")
