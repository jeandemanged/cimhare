# SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
# SPDX-License-Identifier: Apache-2.0
"""Tutorial, chapter 13: docs/pages/tutorial/network-codes.md."""

import cimhare

# --8<-- [start:imports]
import cimhare_nc25 as nc25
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
