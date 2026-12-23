# SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
# SPDX-License-Identifier: Apache-2.0
"""Tutorial, chapter 11: docs/pages/tutorial/profiles.md."""

import cimhare
from cimhare_entsoe import cgmes3
from conftest import data


def test_classes() -> None:
    # --8<-- [start:class]
    line = cgmes3.ACLineSegment.info()

    assert (line.documentation or "").startswith("A wire or combination of wires")
    assert [c.name for c in line.superclasses] == [
        "Conductor",
        "ConductingEquipment",
        "Equipment",
        "PowerSystemResource",
        "IdentifiedObject",
    ]
    # --8<-- [end:class]

    # --8<-- [start:property]
    assert "name" in [p.name for p in line.properties]
    assert "name" not in [p.name for p in line.own_properties]  # inherited from IdentifiedObject

    profiles = cgmes3.profile_set()
    voltage = profiles.class_info("BaseVoltage").property("nominalVoltage")

    assert (voltage.type, voltage.unit) == ("Float", "kV")
    # --8<-- [end:property]

    # --8<-- [start:multiplicity]
    in_eq = voltage.multiplicity(profiles.profile("EQ"))
    assert in_eq is not None and in_eq.is_mandatory

    in_ssh = voltage.multiplicity(profiles.profile("SSH"))
    assert in_ssh is None  # SSH files do not have it
    # --8<-- [end:multiplicity]

    # --8<-- [start:enumeration]
    kinds = profiles.enumeration("WindingConnection").literals

    assert [kind.name for kind in kinds] == ["D", "Y", "Z", "Yn", "Zn", "A", "I"]
    # --8<-- [end:enumeration]

    # --8<-- [start:usage]
    load = profiles.class_info("ConformLoad")

    assert profiles.profile("EQ").usage(load) == cimhare.ClassUsage.CONCRETE
    assert profiles.profile("SSH").usage(load) == cimhare.ClassUsage.EXTENDED
    # --8<-- [end:usage]


def test_prof() -> None:
    folder = data("profiles/ncp-2.5.0/NCP")
    # --8<-- [start:prof]
    profiles = cimhare.load_profiles(folder / "RDFS", folder / "PROF")
    contingency = profiles.profile("CO")
    assert contingency.iri == "https://ap.cim4.eu/Contingency/2.3"

    rules = contingency.resources_with(cimhare.Role.CONSTRAINTS)
    assert rules[0].label == "Contingency Simple Constraints"
    # --8<-- [end:prof]
