# SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
# SPDX-License-Identifier: Apache-2.0
"""Tutorial, chapter 13: docs/pages/tutorial/network-codes.md."""

import cimhare
import pytest

# --8<-- [start:imports]
from cimhare_entsoe import nc25
# --8<-- [end:imports]
from conftest import data


def test_read() -> None:
    belgovia = data("models/relicapgrid/Instance/Belgovia")
    # --8<-- [start:read]
    ds = nc25.read(belgovia / "NetworkCode/cimxml/Belgovia_CO.xml")
    assert len(ds.contingencies()) == 16

    contingency = ds.contingencies()[0]
    assert contingency.name == "CO3"
    assert [e.name for e in contingency.contingency_element] == ["G1"]
    # --8<-- [end:read]


def test_two_datasets() -> None:
    belgovia = data("models/relicapgrid/Instance/Belgovia")
    # --8<-- [start:two-imports]
    from cimhare_entsoe import cgmes3, nc25
    # --8<-- [end:two-imports]

    # --8<-- [start:two]
    grid = cgmes3.read(belgovia / "Grid/cimxml")
    codes = nc25.read(belgovia / "NetworkCode/cimxml/Belgovia_CO.xml")

    lost = {}
    for element in codes.contingency_equipments():
        lost[element.contingency.name] = grid[element.equipment.iri]

    line = lost["CO4_BO_Line_2"]
    assert isinstance(line, cgmes3.ACLineSegment)
    assert line.name == "BO-Line_2"
    assert isinstance(lost["CO3"], cgmes3.SynchronousMachine)
    # --8<-- [end:two]
    assert len(codes.contingency_equipments()) == 16
    assert all(e.equipment.iri in grid for e in codes.contingency_equipments())

    # the limit that the page tells
    other = next(x for x in grid.objects("ConductingEquipment") if x.iri not in codes)
    element = codes.contingency_equipments()[0]
    with pytest.raises(ValueError, match="another dataset"):
        element["Equipment"] = other
    with pytest.raises(cimhare.EditError):
        codes.instances[0].describe(other.iri, "Equipment")
    known = codes.get(line.iri)
    element["Equipment"] = known
    assert element["Equipment"] == known


def test_with_grid() -> None:
    belgovia = data("models/relicapgrid/Instance/Belgovia")
    cgmes, codes = data("profiles/cgmes-3.0/CGMES"), data("profiles/ncp-2.5.0/NCP")
    # --8<-- [start:grid]
    profiles = cimhare.load_profiles(cgmes / "RDFS", codes / "RDFS", codes / "PROF")
    ds = cimhare.read(
        belgovia / "Grid/cimxml",
        belgovia / "NetworkCode/cimxml/Belgovia_CO.xml",
        profiles=profiles,
    )

    lost = {}
    for contingency in ds.objects("Contingency"):
        for element in contingency["ContingencyElement"]:
            lost[contingency["name"]] = element["Equipment"]["name"]
    assert lost["CO3"] == "BO-G2"
    assert lost["CO4_BO_Line_2"] == "BO-Line_2"
    # --8<-- [end:grid]

    # the limits that the page tells
    line = ds.objects("http://iec.ch/TC57/CIM100#ACLineSegment")[0]
    element = ds.objects("ContingencyEquipment")[0]
    links = sum(len(c["ContingencyElement"]) for c in ds.objects("Contingency"))
    assert sum("ContingencyEquipment.Equipment" in w.message for w in ds.warnings) == links
    with pytest.raises(cimhare.EditError):
        element["Equipment"] = line
    with pytest.raises(ValueError, match="not unique"):
        ds.objects("ACLineSegment")
