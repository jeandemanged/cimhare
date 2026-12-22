# SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
# SPDX-License-Identifier: Apache-2.0
"""What the examples of the documentation share. Run with pytest, once the typed packages are installed."""

from pathlib import Path

import pytest

ENTSOE = Path(__file__).resolve().parents[2] / "ENTSOE"


@pytest.fixture
def folder() -> Path:
    """The MicroGrid base case of the CGMES 3.0 conformity models."""
    path = ENTSOE / (
        "conformity/3.0/casv3/CGMES_ConformityAssessmentScheme_TestConfigurations_v3-0-3/v3.0/"
        "MicroGrid/MicroGid-BaseCase"
    )
    if not path.exists():
        pytest.skip("no test data: run ENTSOE/fetch")
    return path


@pytest.fixture
def rdfs() -> Path:
    path = ENTSOE / "profiles/cgmes-3.0/CGMES/RDFS"
    if not path.exists():
        pytest.skip("no test data: run ENTSOE/fetch")
    return path
