# SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
# SPDX-License-Identifier: Apache-2.0
"""Tutorial, chapter 4: docs/pages/tutorial/columns.md."""

from pathlib import Path

from cimhare_entsoe import cgmes3
# --8<-- [start:numpy]
import numpy as np
import pandas as pd
# --8<-- [end:numpy]
import pyarrow as pa


def test_columns(ds: cgmes3.Dataset) -> None:
    # --8<-- [start:columns]
    lines = ds.ac_line_segments()
    table = lines.columns("name", "r", "BaseVoltage/nominalVoltage")

    assert np.isclose(table["r"].sum(), 15.648)
    assert table["name"][1] == "BE-Line_1"
    assert table["BaseVoltage/nominalVoltage"][1] == 220
    # --8<-- [end:columns]

    # --8<-- [start:pandas]
    # a table goes into a pandas data frame as it is
    frame = pd.DataFrame(dict(table), index=table.iris)

    highest = frame.groupby("BaseVoltage/nominalVoltage")["r"].max()
    assert highest[380] == 1.05
    # --8<-- [end:pandas]


def test_pairs(ds: cgmes3.Dataset) -> None:
    # --8<-- [start:pairs]
    stations = ds.substations()
    sources, levels = stations.follow_pairs("VoltageLevels")

    assert len(levels) == 6
    assert levels[0]["Substation"] == stations[sources[0]]
    # --8<-- [end:pairs]


def test_arrow(ds: cgmes3.Dataset, out: Path) -> None:
    # --8<-- [start:arrow]
    # one table in memory: needs pyarrow, from pip install "cimhare[arrow]"
    table = ds.ac_line_segments().to_arrow()  # a pyarrow.Table

    assert table.num_rows == 7
    assert table.schema.field("r").type == pa.float64()
    # --8<-- [end:arrow]

    # --8<-- [start:arrow-files]
    paths = ds.to_arrow(out / "tables")  # a file for each class

    assert out / "tables/ACLineSegment.arrow" in paths
    # --8<-- [end:arrow-files]
