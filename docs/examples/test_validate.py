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

    violations = [r for r in report.results if r.severity == "Violation"]
    assert len(violations) == 17
    assert {r.shape_name for r in violations} == {"IdentifiedObject.mRID-cardinality"}
    assert {r.instance for r in violations} == {ds.instance("SSH")}

    # as a table, a pyarrow.Table: needs pip install "cimhare[arrow]"
    table = report.to_arrow()
    assert table.num_rows == len(report.results)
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
    assert [n.reason for n in report.not_run] == ["sh:length is not a constraint of SHACL"]
    # --8<-- [end:scope]


def test_choose(ds: cgmes3.Dataset) -> None:
    # --8<-- [start:choose]
    report = ds.validate(severity="Violation", limit=5)

    assert {r.severity for r in report.results} == {"Violation"}
    assert len(report.results) == 5  # of 17 for this rule
    assert "stopped at the limit of 5 results: there are more" in [n.reason for n in report.not_run]
    # --8<-- [end:choose]


def test_turtle(ds: cgmes3.Dataset, tmp_path: Path) -> None:
    folder = tmp_path
    # --8<-- [start:turtle]
    report = ds.validate()
    report.write_turtle(folder / "report.ttl")

    text = (folder / "report.ttl").read_text(encoding="utf-8")
    assert "a sh:ValidationReport" in text
    # --8<-- [end:turtle]


def test_own(ds: cgmes3.Dataset) -> None:
    folder = HERE
    # --8<-- [start:own]
    shapes = cimhare.load_shapes(folder / "line-length.ttl")
    report = ds.validate(shapes, scope="together")

    assert sorted(r.value for r in report.results) == [45, 100]
    assert not report.not_run  # every rule ran
    # --8<-- [end:own]


def test_sparql(ds: cgmes3.Dataset) -> None:
    folder = HERE
    # --8<-- [start:sparql]
    shapes = cimhare.load_shapes(folder / "resistance.ttl")
    report = ds.validate(shapes, scope="together", timeout=60)

    [result] = report.results
    assert result.message == "The resistance 0.24 is more than a tenth of the reactance 2."
    # --8<-- [end:sparql]
