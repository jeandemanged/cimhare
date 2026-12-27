# SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
# SPDX-License-Identifier: Apache-2.0
"""How cimhare differs from other SHACL tools: docs/pages/howto/shacl-tools.md."""

from pathlib import Path

import cimhare
from cimhare_entsoe import cgmes24
import pytest

FOLDER = Path(__file__).parent / "other-tools"


@pytest.mark.parametrize(
    ("files", "results", "not_run"),
    [
        (["subclass"], [], []),
        (["text"], [], []),
        (["simple"], ["must be a Terminal"], []),
        (["simple", "validation"], [], []),
        (["empty-list"], [], ["sh:in allows no class at all, so it is left out"]),
        (["whole-model"], ["The model has only 1 substation."], []),
    ],
)
def test_other_tools(files: list[str], results: list[str], not_run: list[str]) -> None:
    ds = cgmes24.read(FOLDER / "model.xml")
    shapes = cimhare.load_shapes(*(FOLDER / f"{name}.ttl" for name in files))
    assert shapes.problems == [] or not_run
    report = ds.validate(shapes)
    assert [r.message for r in report.results] == results
    assert [n.reason for n in report.not_run] == not_run


def test_rules_work() -> None:
    """The rules without results do find mistakes."""
    text = (FOLDER / "model.xml").read_text(encoding="utf-8")
    more = "<cim:GeneratingUnit.minOperatingP>1</cim:GeneratingUnit.minOperatingP>"
    text = text.replace(">120<", ">a lot<").replace("</cim:HydroGen", f"{more}</cim:HydroGen")
    ds = cgmes24.read(text.encode())
    shapes = cimhare.load_shapes(FOLDER / "subclass.ttl", FOLDER / "text.ttl")
    assert sorted(r.constraint for r in ds.validate(shapes).results) == ["Closed", "Datatype"]
