# SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
# SPDX-License-Identifier: Apache-2.0
"""Tutorial, chapter 10: docs/pages/tutorial/formats.md."""

from pathlib import Path

from cimhare_entsoe import cgmes3


def test_trig(ds: cgmes3.Dataset, out: Path) -> None:
    # --8<-- [start:trig]
    ds.write(out / "trig", format="trig")  # or "turtle"

    again = cgmes3.read(out / "trig")
    assert len(again.ac_line_segments()) == 7
    # --8<-- [end:trig]


def test_binary(ds: cgmes3.Dataset, out: Path) -> None:
    # --8<-- [start:binary]
    ds.write(out / "grid.chb")

    again = cgmes3.read(out / "grid.chb")
    assert len(again.ac_line_segments()) == 7
    # --8<-- [end:binary]
