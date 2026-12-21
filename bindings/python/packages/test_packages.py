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


PACKAGES = ["cimhare_cgmes24", "cimhare_cgmes3", "cimhare_nc25"]

USE = '''
from typing import assert_type

import cimhare
import cimhare_cgmes3 as cg


def use(ds: cg.Dataset) -> None:
    lines = ds.ac_line_segments()
    assert_type(lines, cimhare.Objects[cg.ACLineSegment])
    assert_type(lines[0], cg.ACLineSegment)
    assert_type(lines[0].r, float | None)
    assert_type(lines[0].terminals, cimhare.Targets[cg.Terminal])
    assert_type(ds.ac_line_segment("_x"), cg.ACLineSegment | None)
    assert_type(cg.ACLineSegment.R, str)
    assert_type(cg.UnitSymbol.IRI, str)
'''


def test_types(tmp_path: Path) -> None:
    """The packages pass mypy --strict, and give the types of their classes."""
    import subprocess
    import sys

    pytest.importorskip("mypy")
    (tmp_path / "use.py").write_text(USE)
    mypy = [sys.executable, "-m", "mypy", "--strict", "--cache-dir", str(tmp_path / "cache")]
    for args in ([a for p in PACKAGES for a in ("-p", p)], [str(tmp_path / "use.py")]):
        done = subprocess.run([*mypy, *args], capture_output=True, text=True)
        assert done.returncode == 0, done.stdout + done.stderr


def test_docstrings() -> None:
    """Every class, method and property has a docstring; an enumeration's IRI is not a literal."""
    import enum
    import importlib
    import inspect

    for name in PACKAGES:
        p = importlib.import_module(name)
        missing = []
        for cname, c in vars(p).items():
            if not inspect.isclass(c) or c.__module__ != name:
                continue
            if not (c.__doc__ or "").strip():
                missing.append(cname)
            if issubclass(c, enum.Enum):
                assert "IRI" not in c.__members__, cname
                continue
            for mname, m in vars(c).items():
                if mname.startswith("_") or not (inspect.isfunction(m) or isinstance(m, (property, classmethod))):
                    continue
                f = m.__func__ if isinstance(m, classmethod) else m
                if not (f.__doc__ or "").strip():
                    missing.append(f"{cname}.{mname}")
        for fname in ("read", "wrap", "check", "profile_set"):
            if not (getattr(p, fname).__doc__ or "").strip():
                missing.append(fname)
        assert not missing, f"{name}: {missing[:20]}"
