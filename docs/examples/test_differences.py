# SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
# SPDX-License-Identifier: Apache-2.0
"""Tutorial, chapter 9: docs/pages/tutorial/differences.md."""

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
