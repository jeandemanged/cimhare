# SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
# SPDX-License-Identifier: Apache-2.0
"""Tutorial, chapter 3: docs/pages/tutorial/text.md."""

import cimhare
from cimhare_entsoe import cgmes3
import pytest


def test_text(ds: cgmes3.Dataset) -> None:
    # --8<-- [start:text]
    lines = ds.objects("ACLineSegment")
    line = next(x for x in lines if x["name"] == "BE-Line_1")

    assert line["r"] == 2.2
    assert line["ACLineSegment.r"] == 2.2  # the full name, the same value
    assert line.r == 2.2  # as an attribute, also without a typed package
    assert line["BaseVoltage"]["nominalVoltage"] == 220
    assert len(line["Terminals"]) == 2
    # --8<-- [end:text]


def test_constants(ds: cgmes3.Dataset) -> None:
    # --8<-- [start:constants]
    C = ds.profiles.classes  # a constant for each name, which editors complete
    line = ds.objects(C.ACLineSegment)[1]

    assert line[C.ACLineSegment.r] == 2.2
    # --8<-- [end:constants]


def test_mistake(ds: cgmes3.Dataset) -> None:
    # --8<-- [start:mistake]
    with pytest.raises(KeyError, match="ACLineSegment"):
        ds.objects("AcLineSegment")  # the error suggests ACLineSegment
    # --8<-- [end:mistake]


def test_class(ds: cgmes3.Dataset) -> None:
    # --8<-- [start:class]
    line = ds["17086487-56ba-4979-b8de-064025a6b4da"]

    assert line.class_name == "ACLineSegment"
    assert line.is_a("ConductingEquipment")
    # --8<-- [end:class]

    # --8<-- [start:all]
    values = line.to_dict()

    assert values["length"] == 22
    assert values["inService"] is True  # from the SSH file
    # --8<-- [end:all]


def test_wrap(ds: cgmes3.Dataset) -> None:
    core: cimhare.Dataset = ds
    # --8<-- [start:wrap]
    typed = cgmes3.wrap(core)  # core: read with cimhare.read

    assert len(typed.ac_line_segments()) == 7
    # --8<-- [end:wrap]
