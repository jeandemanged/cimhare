# SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
# SPDX-License-Identifier: Apache-2.0

"""The typed packages, once built and installed: their profiles come with them. Run with pytest."""

from pathlib import Path

import pytest

ENTSOE = Path(__file__).resolve().parents[3] / "ENTSOE"
MICRO24 = ENTSOE / "conformity/2.4.15/casv2/MicroGrid/BaseCase_BC/CGMES_v2.4.15_MicroGridTestConfiguration_BC_Assembled_v2.zip"
BE30 = ENTSOE / (
    "conformity/3.0/casv3/CGMES_ConformityAssessmentScheme_TestConfigurations_v3-0-3/v3.0/"
    "MicroGrid/MicroGid-BaseCase/MicroGrid-BE-MAS"
)
CO = ENTSOE / "models/relicapgrid/Instance/Belgovia/NetworkCode/cimxml/Belgovia_CO.xml"


def test_cgmes24() -> None:
    import cimhare_cgmes24 as p

    assert p.ACLineSegment.info().name == "ACLineSegment"
    if MICRO24.exists():
        lines = p.read(MICRO24).ac_line_segments()
        assert len(lines) > 0 and all(line.has_r() for line in lines)
        # 2.4.15 gives the mRID only in rdf:ID: _ and the mRID
        assert all(not line.has_m_rid() and line.mrid == line.iri.removeprefix("urn:uuid:") for line in lines)


def test_cgmes3() -> None:
    import cimhare_cgmes3 as p

    assert p.ACLineSegment.info().name == "ACLineSegment"
    if BE30.exists():
        lines = p.read(BE30).ac_line_segments()
        assert len(lines) > 0 and all(line.mrid == line.m_rid for line in lines)


def test_nc25() -> None:
    import cimhare_nc25 as p

    assert p.Contingency.info().name == "Contingency"
    if CO.exists():
        assert len(p.read(CO).contingencies()) > 0
    else:
        pytest.skip("no test data: run ENTSOE/fetch")
