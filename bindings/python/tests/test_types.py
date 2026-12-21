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


def test_docstrings():
    """Every class and public member of the compiled module has a docstring at runtime."""
    import inspect

    import cimhare

    missing = []
    for cname, c in vars(cimhare._cimhare).items():
        if not inspect.isclass(c):
            continue
        if not (c.__doc__ or "").strip():
            missing.append(cname)
        for mname, m in vars(c).items():
            if not mname.startswith("_") and not (getattr(m, "__doc__", None) or "").strip():
                missing.append(f"{cname}.{mname}")
    assert not missing, missing
