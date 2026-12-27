# SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
# SPDX-License-Identifier: Apache-2.0
"""Tutorial, chapter 10: docs/pages/tutorial/write.md."""

from pathlib import Path

import cimhare
from cimhare_entsoe import cgmes3
import pytest


def test_write(ds: cgmes3.Dataset, out: Path) -> None:
    # --8<-- [start:write]
    report = ds.write(out / "all")  # a folder, or a zip: out / "all.zip"

    assert len(report.files) == 8
    assert (out / "all/20210325T1530Z_1D_BE_EQ_001.xml").exists()
    # --8<-- [end:write]


def test_changed(ds: cgmes3.Dataset, out: Path) -> None:
    # --8<-- [start:headers]
    ds.conform_loads()[0].set_p(5)

    report = ds.write(out, profiles=[cgmes3.Profiles.SSH])

    file = report.files[0]
    assert file.new_header
    assert file.supersedes == "urn:uuid:1b092ff0-f8a0-49da-82d3-75eff5f1e820"
    # --8<-- [end:headers]

    # --8<-- [start:stale]
    stale = report.stale[0]
    assert [p.keyword for p in stale.profiles] == ["TP"]
    # --8<-- [end:stale]

    # --8<-- [start:keep]
    report = ds.write(out / "same", headers="keep")  # or "new", for all files
    assert not any(file.new_header for file in report.files)
    # --8<-- [end:keep]


def test_missing(ds: cgmes3.Dataset, out: Path) -> None:
    # --8<-- [start:missing]
    eq = ds.instance(cgmes3.Profiles.EQ)
    eq.header.dependent_on = []  # forgets the boundary

    report = ds.write(out / "eq", instances=[eq])
    file, obj, name, target = report.missing[0]
    assert obj.class_name == "ACLineSegment"
    assert name == "ConductingEquipment.BaseVoltage"

    with pytest.raises(cimhare.WriteError):
        ds.write(out / "strict", instances=[eq], check="error")
    # --8<-- [end:missing]


def test_not_loaded(folder: Path, out: Path) -> None:
    # --8<-- [start:not-loaded]
    ds = cgmes3.read(folder / "MicroGrid-BE-MAS")  # without the boundary

    report = ds.write(out)
    assert report.not_loaded == ["urn:uuid:536f9bf1-3f8f-a546-87e3-7af2272f29b7"]
    # --8<-- [end:not-loaded]


def test_canonical(ds: cgmes3.Dataset, out: Path) -> None:
    # --8<-- [start:canonical]
    ds.write(out / "first", canonical=True)
    cgmes3.read(out / "first").write(out / "second", canonical=True)

    name = "20210325T1530Z_1D_BE_EQ_001.xml"
    assert (out / "first" / name).read_bytes() == (out / "second" / name).read_bytes()
    # --8<-- [end:canonical]
