# SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
# SPDX-License-Identifier: Apache-2.0
"""Tutorial, chapter 5: docs/pages/tutorial/edit.md."""

import cimhare
from cimhare_entsoe import cgmes3
import pytest


def test_set(ds: cgmes3.Dataset) -> None:
    # --8<-- [start:set]
    line = ds.ac_line_segment("17086487-56ba-4979-b8de-064025a6b4da")

    line.set_r(2.5)
    assert line.r == 2.5

    line.unset_description()
    assert not line.has_description()
    # --8<-- [end:set]


def test_block(ds: cgmes3.Dataset) -> None:
    line = ds.ac_line_segment("17086487-56ba-4979-b8de-064025a6b4da")
    # --8<-- [start:block]
    with ds.edit("New impedance of BE-Line_1"):
        line.set_r(2.5)
        line.set_x(70)
        assert line.r == 2.2  # not applied yet

    assert line.r == 2.5
    # --8<-- [end:block]


def test_refused(ds: cgmes3.Dataset) -> None:
    line = ds.ac_line_segment("17086487-56ba-4979-b8de-064025a6b4da")
    # --8<-- [start:refused]
    with pytest.raises(cimhare.EditError):
        with ds.edit():
            line.set_r(2.5)
            line["x"] = "much"  # not a number

    assert line.r == 2.2  # nothing of the block is applied
    # --8<-- [end:refused]


def test_many(ds: cgmes3.Dataset) -> None:
    # --8<-- [start:many]
    loads = ds.conform_loads()

    loads.set("p", loads.columns("p")["p"] * 2)  # one value each, one commit
    assert [load.p for load in loads] == [2, 400, 400]
    # --8<-- [end:many]


def test_create(ds: cgmes3.Dataset) -> None:
    # --8<-- [start:create]
    old = ds.ac_line_segment("17086487-56ba-4979-b8de-064025a6b4da")
    eq = ds.instance(cgmes3.Profiles.EQ)  # the EQ file of Belgium

    with ds.edit("Add BE-Line_8, parallel to BE-Line_1"):
        line = ds.create_ac_line_segment()
        line.set_name("BE-Line_8")
        line.set_r(2.2)
        line.set_x(68.2)
        line.set_base_voltage(old.base_voltage)
        for end in old.terminals:
            terminal = ds.create_terminal(instance=eq)
            terminal.set_connectivity_node(end.connectivity_node)
            terminal.set_conducting_equipment(line)

    assert len(line.terminals) == 2  # filled in from the other side
    assert line.m_rid == line.mrid  # and so is the mRID
    # --8<-- [end:create]


def test_delete(ds: cgmes3.Dataset) -> None:
    # --8<-- [start:delete]
    line = ds.ac_line_segment("17086487-56ba-4979-b8de-064025a6b4da")

    with pytest.raises(cimhare.DeleteRefused):
        ds.delete(line)  # its terminals need it

    preview = ds.delete(line, cascade=True, dry_run=True)  # changes nothing
    assert len(preview.objects) == 16

    ds.delete(line, cascade=True)
    assert len(ds.ac_line_segments()) == 6
    # --8<-- [end:delete]
