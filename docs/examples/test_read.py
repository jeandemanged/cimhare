# SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
# SPDX-License-Identifier: Apache-2.0
"""Tutorial, chapter 1: docs/pages/tutorial/read.md shows the marked sections."""

from pathlib import Path

# --8<-- [start:imports]
import cimhare
import cimhare_cgmes3 as cgmes3
# --8<-- [end:imports]
import pytest


def test_read(folder: Path) -> None:
    # --8<-- [start:read]
    ds = cgmes3.read(folder / "MicroGrid-BE-MAS", folder / "MicroGrid-BD-MAS")

    assert len(ds.instances) == 8  # files
    assert len(ds.ac_line_segments()) == 7
    # --8<-- [end:read]

    # --8<-- [start:values]
    r = {line.name: line.r for line in ds.ac_line_segments()}

    assert r["BE-Line_1"] == 2.2
    # --8<-- [end:values]


def test_boundary(folder: Path) -> None:
    # --8<-- [start:add]
    ds = cgmes3.read(folder / "MicroGrid-BE-MAS")
    assert len(ds.unresolved) == 14  # referenced, but in no file

    ds.add(folder / "MicroGrid-BD-MAS")
    assert len(ds.unresolved) == 0
    # --8<-- [end:add]


def test_files(folder: Path) -> None:
    ds = cgmes3.read(folder / "MicroGrid-BE-MAS")
    # --8<-- [start:files]
    keywords = [[p.keyword for p in file.profiles] for file in ds.instances]
    assert keywords == [["DL"], ["EQ", "SC"], ["GL"], ["SSH"], ["SV"], ["TP"], ["DY"]]

    eq, ssh = ds.instances[1], ds.instances[3]
    assert ssh.header.scenario_time == "2021-03-25T15:30:00Z"
    assert ssh.header.dependent_on == [eq.header.id]
    # --8<-- [end:files]


def test_mistakes(folder: Path) -> None:
    # --8<-- [start:mistakes]
    good = (folder / "MicroGrid-BE-MAS/20210325T1530Z_1D_BE_EQ_001.xml").read_bytes()
    bad = good.replace(b"<cim:ACLineSegment.r>5.203<", b"<cim:ACLineSegment.r>5,203<")

    ds = cgmes3.read(bad)
    (warning,) = ds.warnings
    assert warning.kind == "InvalidValue" and warning.line == 295
    # --8<-- [end:mistakes]

    # --8<-- [start:strict]
    with pytest.raises(cimhare.ReadError):
        cgmes3.read(bad, strict=True)
    # --8<-- [end:strict]


def test_core(folder: Path, rdfs: Path) -> None:
    # --8<-- [start:core]
    profiles = cimhare.load_profiles(rdfs)
    ds = cimhare.read(folder / "MicroGrid-BE-MAS", profiles=profiles)

    r = {line["name"]: line["r"] for line in ds.objects("ACLineSegment")}
    assert r["BE-Line_1"] == 2.2
    # --8<-- [end:core]
