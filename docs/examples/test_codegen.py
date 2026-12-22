# SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
# SPDX-License-Identifier: Apache-2.0
"""Tutorial, chapter 13: docs/pages/tutorial/codegen.md. Runs the command of codegen.txt."""

import os
import shlex
import shutil
import subprocess
from pathlib import Path

import pytest

HERE = Path(__file__).resolve().parent


def test_codegen(folder: Path, rdfs: Path, out: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    shutil.copytree(rdfs, out / "rdfs")
    shutil.copytree(folder / "MicroGrid-BE-MAS", out / "model")
    path = os.environ.get("CIMHARE_PROGRAM", str(HERE.parents[1] / "target/release/cimhare"))
    program = shutil.which(path)  # adds .exe on Windows
    assert program, "no program: cargo build --release -p cimhare-cli"
    command = shlex.split((HERE / "codegen.txt").read_text())
    subprocess.run([program, *command[1:]], cwd=out, check=True)
    assert (out / "generated/java/src/main/java/com/example/mygrid/MygridDataset.java").exists()

    monkeypatch.syspath_prepend(out / "generated/python")
    monkeypatch.chdir(out)
    # --8<-- [start:use]
    import mygrid  # type: ignore[import-not-found]

    ds = mygrid.read("model")
    assert len(ds.ac_line_segments()) == 7
    # --8<-- [end:use]
