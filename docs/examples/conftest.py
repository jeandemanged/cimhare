# SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
# SPDX-License-Identifier: Apache-2.0
"""What the examples of the documentation share. Run with pytest, once the typed packages are installed."""

from pathlib import Path

import cimhare_cgmes3 as cgmes3
import pytest

ENTSOE = Path(__file__).resolve().parents[2] / "ENTSOE"


def data(path: str) -> Path:
    if not (ENTSOE / path).exists():
        pytest.skip("no test data: run ENTSOE/fetch")
    return ENTSOE / path


@pytest.fixture
def folder() -> Path:
    """The MicroGrid base case of the CGMES 3.0 conformity models."""
    return data(
        "conformity/3.0/casv3/CGMES_ConformityAssessmentScheme_TestConfigurations_v3-0-3/v3.0/"
        "MicroGrid/MicroGid-BaseCase"
    )


@pytest.fixture
def ds(folder: Path) -> cgmes3.Dataset:
    """Belgium and the boundary, as chapter 1 reads them."""
    return cgmes3.read(folder / "MicroGrid-BE-MAS", folder / "MicroGrid-BD-MAS")


@pytest.fixture
def rdfs() -> Path:
    return data("profiles/cgmes-3.0/CGMES/RDFS")


@pytest.fixture
def out(tmp_path: Path) -> Path:
    """An empty folder to write to."""
    return tmp_path
