# SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
# SPDX-License-Identifier: Apache-2.0
"""Tutorial, chapter 9: docs/pages/tutorial/differences.md."""

from pathlib import Path

import cimhare
import cimhare_cgmes3 as cgmes3
import pytest


def test_differences(folder: Path) -> None:
    # --8<-- [start:read]
    ds = cgmes3.read(
        folder / "MicroGrid-NL-MAS",
        folder / "MicroGrid-NL-MAS-EQ_diff",
        folder / "MicroGrid-BD-MAS",
    )
    # --8<-- [end:read]
    changed = len(ds.objects())

    # --8<-- [start:apply]
    ds = cgmes3.read(folder / "MicroGrid-NL-MAS", folder / "MicroGrid-BD-MAS")
    before = ds.checkpoint()

    applied = ds.apply(folder / "MicroGrid-NL-MAS-EQ_diff", message="New Dutch grid")

    for file in applied.instances:
        print(file.name, "is now", file.header.id if file.header else None)
    changes = ds.changes(before)
    print(len(changes.created), "objects created,", len(changes.deleted), "deleted")

    ds.undo()  # as any other change
    # --8<-- [end:apply]
    assert len(applied.instances) == 1 and len(changes) > 0
    ds.redo()
    assert len(ds.objects()) == changed

    # --8<-- [start:conflict]
    try:
        ds.apply(folder / "MicroGrid-NL-MAS-EQ_diff")  # a second time
    except cimhare.DifferenceError as error:
        for conflict in error.conflicts:
            print(conflict.kind, conflict.object, conflict.name, conflict.value, conflict.found)
    # --8<-- [end:conflict]
    with pytest.raises(cimhare.DifferenceError):
        ds.apply(folder / "MicroGrid-NL-MAS-EQ_diff")

    eq = applied.instances[0].name
    # --8<-- [start:ignore]
    ds.apply(folder / "MicroGrid-NL-MAS-EQ_diff", to=eq, on_conflict="ignore")
    # --8<-- [end:ignore]
