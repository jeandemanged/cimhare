# SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
# SPDX-License-Identifier: Apache-2.0
"""Tutorial, chapter 12: docs/pages/tutorial/cgmes24.md."""

# --8<-- [start:imports]
from cimhare_entsoe import cgmes24
# --8<-- [end:imports]
from conftest import data


def test_read() -> None:
    folder = data("conformity/2.4.15/casv2/MicroGrid/BaseCase_BC")
    # --8<-- [start:read]
    ds = cgmes24.read(folder / "CGMES_v2.4.15_MicroGridTestConfiguration_BC_Assembled_v2.zip")

    assert len(ds.instances) == 14
    assert len(ds.ac_line_segments()) == 12
    # --8<-- [end:read]

    # --8<-- [start:mrid]
    line = ds.ac_line_segments()[0]

    assert not line.has_m_rid()  # the files do not have this attribute
    assert line.mrid == "17086487-56ba-4979-b8de-064025a6b4da"
    # --8<-- [end:mrid]
