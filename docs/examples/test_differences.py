# SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
# SPDX-License-Identifier: Apache-2.0
"""Tutorial, chapter 11: docs/pages/tutorial/differences.md."""

from pathlib import Path

import cimhare
from cimhare_entsoe import cgmes3
import pytest


def test_differences(folder: Path) -> None:
    # --8<-- [start:read]
    ds = cgmes3.read(
        folder / "MicroGrid-NL-MAS",
        folder / "MicroGrid-NL-MAS-EQ_diff",
        folder / "MicroGrid-BD-MAS",
    )

    assert len(ds.breakers()) == 11  # 0 without the difference
    # --8<-- [end:read]

    # --8<-- [start:apply]
    ds = cgmes3.read(folder / "MicroGrid-NL-MAS", folder / "MicroGrid-BD-MAS")
    before = ds.checkpoint()
    eq = ds.instance(cgmes3.Profiles.EQ)
    assert eq.header.id == "urn:uuid:87da6373-3b6c-47a2-9493-1918a8d9df61"

    applied = ds.apply(folder / "MicroGrid-NL-MAS-EQ_diff", message="New Dutch grid")

    assert applied.instances == [eq]  # the file that changed, with the id of the difference
    assert eq.header.id == "urn:uuid:9adc1c2c-deb0-4e3b-ac80-1d131f9cb8b8"
    created = ds.changes(before).created
    assert sum(obj.class_name == "Breaker" for obj in created) == 11

    ds.undo()  # as any other change
    assert eq.header.id == "urn:uuid:87da6373-3b6c-47a2-9493-1918a8d9df61"
    # --8<-- [end:apply]
    ds.redo()

    # --8<-- [start:conflict]
    with pytest.raises(cimhare.DifferenceError) as error:
        ds.apply(folder / "MicroGrid-NL-MAS-EQ_diff")  # a second time

    conflicts = error.value.conflicts
    assert len(conflicts) == 387
    assert conflicts[0].kind == "missing"
    assert conflicts[0].name == "TapChangerTablePoint.x"
    assert conflicts[0].value == "5.68125"  # what the difference removes
    assert conflicts[0].found == "5.650056"  # what the model has
    # --8<-- [end:conflict]

    # --8<-- [start:ignore]
    applied = ds.apply(folder / "MicroGrid-NL-MAS-EQ_diff", to=eq.name, on_conflict="ignore")

    assert len(applied.conflicts) == 387  # applied in spite of these
    # --8<-- [end:ignore]


def test_write_since(folder: Path, tmp_path: Path) -> None:
    out = tmp_path / "out"
    # --8<-- [start:write-since]
    ds = cgmes3.read(folder / "MicroGrid-NL-MAS", folder / "MicroGrid-BD-MAS")
    before = ds.checkpoint()
    line = ds.ac_line_segments()[0]
    line.r = 0.5

    report = ds.write_differences(out, since=before)

    (file,) = report.files  # only EQ changed
    assert file.name == "20210325T1530Z_1D_NL_EQ_001_diff.xml"
    assert file.supersedes == "urn:uuid:87da6373-3b6c-47a2-9493-1918a8d9df61"
    assert file.id == ds.instance(cgmes3.Profiles.EQ).header.id  # a new one

    other = cgmes3.read(folder / "MicroGrid-NL-MAS", folder / "MicroGrid-BD-MAS", out)
    assert other.ac_line_segment(line.iri).r == 0.5
    # --8<-- [end:write-since]

    # --8<-- [start:inverse]
    after = ds.checkpoint()
    ds.undo_to(before)

    ds.write_differences(out / "back", since=after)

    other.apply(out / "back")
    assert other.ac_line_segment(line.iri).r == line.r != 0.5
    # --8<-- [end:inverse]


def test_write_base(folder: Path, tmp_path: Path) -> None:
    out = tmp_path / "out"
    # --8<-- [start:write-base]
    day = folder.parent / "MicroGrid-Type3/IGMs"
    old = cgmes3.read(day / "20210423T0830Z_1D_BE_SSH_001.xml")
    new = cgmes3.read(day / "20210423T0930Z_1D_BE_SSH_001.xml")

    report = new.write_differences(out, base=old, check="off")  # SSH alone refers to EQ

    ssh = new.instance(cgmes3.Profiles.SSH)
    assert report.files[0].id == ssh.header.id  # it leads to exactly this file

    old.apply(out)
    assert old.instance(cgmes3.Profiles.SSH).header.id == ssh.header.id
    assert old.conform_load("cb459405-cc14-4215-a45c-416789205904").p == 195  # was 200
    # --8<-- [end:write-base]
    assert new.write_differences(out / "none", base=old, check="off").files == []
