# SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
# SPDX-License-Identifier: Apache-2.0
"""Tutorial, chapter 9: docs/pages/tutorial/validate.md."""

from pathlib import Path

import cimhare
from cimhare_entsoe import cgmes3

HERE = Path(__file__).parent


def test_validate(ds: cgmes3.Dataset) -> None:
    # --8<-- [start:validate]
    report = ds.validate()

    assert len(report.results) == 17
    assert {r.shape_name for r in report.results} == {"IdentifiedObject.mRID-cardinality"}
    assert {r.instance for r in report.results} == {ds.instance("SSH")}

    # as a table, a pyarrow.Table: needs pip install "cimhare[arrow]"
    table = report.to_arrow()
    assert table.num_rows == 17
    # --8<-- [end:validate]


def test_mistake(ds: cgmes3.Dataset) -> None:
    # --8<-- [start:mistake]
    line = ds.ac_line_segments()[0]
    line.set_r(-1)

    [result] = [r for r in ds.validate().results if r.property == "ACLineSegment.r"]

    assert result.object == line
    assert result.value == -1
    assert result.severity == "Violation"
    assert result.message == "The value is negative."
    assert result.expected == "must be at least 0.0"
    assert result.shape_name == "C:452:EQ:ACLineSegment.r:valueRange"
    assert result.instance == ds.instance("EQ")
    # --8<-- [end:mistake]


def test_scope(ds: cgmes3.Dataset) -> None:
    # --8<-- [start:scope]
    report = ds.validate()

    # Belgium and the boundary: no merged model
    assert {run.scope for run in report.runs} == {"instance", "model"}

    # what could not be checked
    assert not report.conforms
    assert any(n.reason == "sh:sparql is not supported yet" for n in report.not_run)
    # --8<-- [end:scope]


def test_own(ds: cgmes3.Dataset) -> None:
    folder = HERE
    # --8<-- [start:own]
    shapes = cimhare.load_shapes(folder / "line-length.ttl")
    report = ds.validate(shapes, scope="together")

    assert sorted(r.value for r in report.results) == [45, 100]
    assert not report.not_run  # every rule ran
    # --8<-- [end:own]
