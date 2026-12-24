# SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
# SPDX-License-Identifier: Apache-2.0
"""Tutorial, chapter 2: docs/pages/tutorial/objects.md."""

from pathlib import Path

from cimhare_entsoe import cgmes3


def test_find(ds: cgmes3.Dataset) -> None:
    # --8<-- [start:find]
    line = ds.ac_line_segment("17086487-56ba-4979-b8de-064025a6b4da")

    assert line.name == "BE-Line_1"
    assert line.iri == "urn:uuid:17086487-56ba-4979-b8de-064025a6b4da"
    assert line.mrid == "17086487-56ba-4979-b8de-064025a6b4da"

    assert ds.ac_line_segment("unknown") is None  # no file mentions it
    # --8<-- [end:find]

    # --8<-- [start:files]
    keywords = [p.keyword for file in line.instances for p in file.profiles]
    assert keywords == ["EQ", "SC", "SSH"]
    # --8<-- [end:files]

    # --8<-- [start:referrers]
    referrers = {obj.class_name for _, obj in line.referrers()}
    assert referrers == {"Terminal", "SvStatus", "DiagramObject", "Location"}
    # --8<-- [end:referrers]


def test_values(folder: Path) -> None:
    # --8<-- [start:values]
    eq_only = cgmes3.read(folder / "MicroGrid-BE-MAS/20210325T1530Z_1D_BE_EQ_001.xml")
    load = eq_only.conform_loads()[0]

    assert load.has_name()
    assert not load.has_p()  # the power of a load is in the SSH file
    assert load.p is None  # an absent value
    # --8<-- [end:values]


def test_enumerations(ds: cgmes3.Dataset) -> None:
    # --8<-- [start:enum]
    end = ds.power_transformer_ends()[0]

    assert end.connection_kind == cgmes3.WindingConnection.Y
    # --8<-- [end:enum]


def test_links(ds: cgmes3.Dataset) -> None:
    # --8<-- [start:links]
    station = next(s for s in ds.substations() if s.name == "PP_Brussels")
    region = station.region  # one object, or None
    assert region is not None and region.name == "ELIA-Brussels"

    levels = {level.name for level in station.voltage_levels}  # several
    assert levels == {"225.0", "380.0", "21.0", "110.0", "10.5"}

    assert station in region.substations  # the same link, from the other end
    # --8<-- [end:links]


def test_classes(ds: cgmes3.Dataset) -> None:
    # --8<-- [start:classes]
    equipment = ds.conducting_equipments()
    assert len(equipment) == 30

    machines = [e for e in equipment if isinstance(e, cgmes3.SynchronousMachine)]
    assert {m.name for m in machines} == {"BE-G1", "BE-G2"}
    # --8<-- [end:classes]


def test_follow(ds: cgmes3.Dataset) -> None:
    # --8<-- [start:follow]
    levels = ds.substations().follow("VoltageLevels")
    assert len(levels) == 6
    # --8<-- [end:follow]


def test_unresolved(folder: Path) -> None:
    # --8<-- [start:unresolved]
    belgium = cgmes3.read(folder / "MicroGrid-BE-MAS")  # without the boundary

    missing = belgium.unresolved[0]
    assert not missing.is_resolved
    # --8<-- [end:unresolved]
