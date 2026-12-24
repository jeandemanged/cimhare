# SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
# SPDX-License-Identifier: Apache-2.0
"""The how-to pages: docs/pages/howto."""

from pathlib import Path

from cimhare_entsoe import cgmes3


def test_split(folder: Path, out: Path) -> None:
    # --8<-- [start:split]
    ds = cgmes3.read(
        folder / "MicroGrid-BE-MAS", folder / "MicroGrid-NL-MAS", folder / "MicroGrid-BD-MAS"
    )
    assert len(ds.ac_line_segments()) == 12

    for name, authority in [("BE", "http://elia.be/CGMES"), ("NL", "http://tennet.nl/CGMES")]:
        files = [
            file
            for file in ds.instances
            if file.header and file.header.modeling_authority_set == authority
        ]
        ds.write(out / f"{name}.zip", instances=files, check="error")

    assert len(cgmes3.read(out / "NL.zip").ac_line_segments()) == 5
    # --8<-- [end:split]


def test_compare(folder: Path, out: Path) -> None:
    changed = cgmes3.read(folder / "MicroGrid-BE-MAS")
    changed.ac_line_segment("17086487-56ba-4979-b8de-064025a6b4da").set_r(2.5)
    changed.write(out)
    before, after = folder / "MicroGrid-BE-MAS", out
    # --8<-- [start:compare]
    old, new = cgmes3.read(before), cgmes3.read(after)

    differences = []
    for line in new.ac_line_segments():
        previous = old.get(line.iri)
        if previous is None or not previous.is_resolved:
            differences.append((line.name, "is new"))
        elif previous["r"] != line.r:
            differences.append((line.name, f"r was {previous['r']}, is {line.r}"))
    for line in old.ac_line_segments():
        if line.iri not in new:
            differences.append((line.name, "is gone"))

    assert differences == [("BE-Line_1", "r was 2.2, is 2.5")]
    # --8<-- [end:compare]


def test_check(folder: Path) -> None:
    # --8<-- [start:check]
    ds = cgmes3.read(folder / "MicroGrid-BE-MAS")

    for warning in ds.warnings:
        print(f"{warning.file}:{warning.line}: {warning.message}")
    for target in ds.unresolved:
        for name, obj in target.referrers():
            print(f"{obj.class_name} {obj.mrid}: {name} refers to {target.mrid}, in no file")
    for conflict in ds.conflicts():
        print(f"{conflict.object.mrid}: files disagree on {conflict.name}")
    # --8<-- [end:check]
    assert len(ds.unresolved) == 14
