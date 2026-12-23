# SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
# SPDX-License-Identifier: Apache-2.0
"""Tutorial, chapter 6: docs/pages/tutorial/journal.md."""

from pathlib import Path

import cimhare
from cimhare_entsoe import cgmes3


def test_journal(ds: cgmes3.Dataset) -> None:
    # --8<-- [start:checkpoint]
    line = ds.ac_line_segment("17086487-56ba-4979-b8de-064025a6b4da")
    start = ds.checkpoint("as received")

    with ds.edit("First try"):
        line.set_r(2.5)
    with ds.edit("Second try"):
        line.set_r(3)
        line.set_x(70)

    assert [commit.message for commit in ds.history()] == ["First try", "Second try"]
    # --8<-- [end:checkpoint]

    # --8<-- [start:changes]
    changes = ds.changes(since=start)
    values = {change.property: (change.old, change.new) for change in changes}

    assert values == {"ACLineSegment.r": (2.2, 3), "ACLineSegment.x": (68.2, 70)}
    # --8<-- [end:changes]

    # --8<-- [start:undo]
    ds.undo()
    assert line.r == 2.5

    ds.redo()
    assert line.r == 3

    ds.undo_to(start)
    assert line.r == 2.2
    # --8<-- [end:undo]

    # --8<-- [start:release]
    start.release()
    # --8<-- [end:release]
    assert ds.checkpoints == []


def test_listener(ds: cgmes3.Dataset) -> None:
    line = ds.ac_line_segment("17086487-56ba-4979-b8de-064025a6b4da")
    # --8<-- [start:listener]
    messages: list[str | None] = []

    def listener(changes: cimhare.Changes) -> None:
        if changes.touches("ACLineSegment"):
            messages.append(changes.message)

    with ds.subscribe(listener):
        with ds.edit("New impedance"):
            line.set_r(2.5)
        with ds.edit("New load"):
            ds.conform_loads()[0].set_p(5)

    assert messages == ["New impedance"]
    # --8<-- [end:listener]


def test_record(folder: Path) -> None:
    ds = cgmes3.read(folder / "MicroGrid-BE-MAS")
    # --8<-- [start:record]
    before = ds.checkpoint("before the boundary")
    ds.add(folder / "MicroGrid-BD-MAS", record=True)
    assert len(ds.instances) == 8

    ds.undo()
    assert len(ds.instances) == 7
    # --8<-- [end:record]
    before.release()
