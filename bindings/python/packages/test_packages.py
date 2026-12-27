# SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
# SPDX-License-Identifier: Apache-2.0

"""The package cimhare-entsoe, once built and installed: the profiles come with it. Run with pytest."""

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
    from cimhare_entsoe import cgmes24 as p

    assert p.ACLineSegment.info().name == "ACLineSegment"
    if MICRO24.exists():
        lines = p.read(MICRO24).ac_line_segments()
        assert len(lines) > 0 and all(line.has_r() for line in lines)
        # 2.4.15 gives the mRID only in rdf:ID: _ and the mRID
        assert all(not line.has_m_rid() and line.mrid == line.iri.removeprefix("urn:uuid:") for line in lines)


def test_cgmes3() -> None:
    from cimhare_entsoe import cgmes3 as p

    assert p.ACLineSegment.info().name == "ACLineSegment"
    if BE30.exists():
        lines = p.read(BE30).ac_line_segments()
        assert len(lines) > 0 and all(line.mrid == line.m_rid for line in lines)


def test_cgmes3_profiles() -> None:
    """The RDFS folder of CGMES 3.0 also has constraints, drafts and an older header profile."""
    from cimhare_entsoe import cgmes3 as p

    keywords = [x.keyword for x in p.profile_set().profiles]
    assert keywords == ["DL", "DY", "EQ", "EQBD", "GL", "FH", "OP", "SC", "SV", "SSH", "TP"]
    assert len(list((Path(p.__file__).parent / "profiles").iterdir())) == 11


def test_create() -> None:
    from cimhare_entsoe import cgmes3 as p
    from cimhare_entsoe import cgmes24 as p24

    if not BE30.exists():
        pytest.skip("no test data: run ENTSOE/fetch")
    ds = p.read(BE30)
    old = ds.ac_line_segments()[0]
    with ds.edit("Add line L9"):
        line = ds.create_ac_line_segment()
        line.set_name("L9")
        line.set_r(0.12)
        one = ds.create_terminal("_t9")
        one.set_conducting_equipment(line)  # from one end
        two = ds.create_terminal()
        line.terminals.add(two)  # and from the other
    assert (line.name, line.r, line.m_rid, one.m_rid) == ("L9", 0.12, line.mrid, "t9")
    assert set(line.terminals) == {one, two}
    assert one.conducting_equipment == line and two.conducting_equipment == line
    old.terminals.add(two)  # a terminal has one equipment: it leaves the old one
    assert list(line.terminals) == [one] and two.conducting_equipment == old
    assert not hasattr(ds, "create_equipment")  # no profile defines objects of an abstract class

    # 2.4.15 does not need the mRID
    if MICRO24.exists():
        ds24 = p24.read(MICRO24)
        file = next(i for i in ds24.instances if any("EquipmentCore" in u for u in i.header.profiles))
        assert not ds24.create_ac_line_segment(instance=file).has_m_rid()


def test_nc25() -> None:
    from cimhare_entsoe import nc25 as p

    assert p.Contingency.info().name == "Contingency"
    assert p.Profiles.OR == "OR" and p.Profiles.RA == "RA"
    if CO.exists():
        assert len(p.read(CO).contingencies()) > 0
    else:
        pytest.skip("no test data: run ENTSOE/fetch")


def test_nc25_mrid() -> None:
    """RA gives a PinContingency its mRID; SSI, which defines it too, has no mRID."""
    from cimhare_entsoe import nc25 as p

    ssi = ENTSOE / "models/relicapgrid/Instance/Espheim/NetworkCode/cimxml/Espheim_SSI.xml"
    if not ssi.exists():
        pytest.skip("no test data: run ENTSOE/fetch")
    ds = p.read(ssi)
    state = ds.instances[0]
    assert not ds.create_pin_contingency().has_m_rid()
    ra = ds.new_file("RA")
    assert ds.create_pin_contingency(instance=state).instances == [state]
    there = ds.create_pin_contingency(instance=ra)
    assert there.m_rid == there.mrid and there.instances == [ra]


def test_validate() -> None:
    """The shapes come with the package."""
    from cimhare_entsoe import cgmes3, cgmes24, nc25

    # one file of the Network Codes is not valid Turtle
    assert [len(p.shapes().files) for p in (cgmes24, cgmes3, nc25)] == [10, 74, 18]
    assert cgmes3.shapes() is cgmes3.shapes()
    if not (BE30.exists() and MICRO24.exists() and CO.exists()):
        pytest.skip("no test data: run ENTSOE/fetch")
    ds = cgmes3.read(BE30)
    before = len(ds.validate().results)
    line = ds.ac_line_segments()[0]
    line.set_r(-1)
    after = ds.validate().results
    assert len(after) == before + 1 and [r.object for r in after if r.value == -1] == [line]
    assert len(ds.validate(cgmes3.shapes(), instances=[]).results) == 0
    assert cgmes24.read(MICRO24).validate().runs and nc25.read(CO).validate().runs


MODULES = ["cimhare_entsoe.cgmes24", "cimhare_entsoe.cgmes3", "cimhare_entsoe.nc25"]

USE = '''
from typing import assert_type

import cimhare
from cimhare_entsoe import cgmes3 as cg


def use(ds: cg.Dataset) -> None:
    lines = ds.ac_line_segments()
    assert_type(lines, cimhare.Objects[cg.ACLineSegment])
    assert_type(lines[0], cg.ACLineSegment)
    assert_type(lines[0].r, float | None)
    assert_type(lines[0].terminals, cimhare.Targets[cg.Terminal])
    assert_type(ds.ac_line_segment("_x"), cg.ACLineSegment | None)
    assert_type(ds.create_ac_line_segment(), cg.ACLineSegment)
    assert_type(cg.ACLineSegment.R, str)
    assert_type(cg.UnitSymbol.IRI, str)
'''


def test_one_module_per_dataset() -> None:
    """A dataset has the classes of one module: a second one is refused, and changes nothing."""
    import cimhare
    from cimhare_entsoe import cgmes3, nc25

    grid = ENTSOE / "models/relicapgrid/Instance/Belgovia/Grid/cimxml"
    if not grid.exists():
        pytest.skip("no test data: run ENTSOE/fetch")
    profiles = ENTSOE / "profiles"
    both = cimhare.load_profiles(
        profiles / "cgmes-3.0/CGMES/RDFS", profiles / "ncp-2.5.0/NCP/RDFS", profiles / "ncp-2.5.0/NCP/PROF"
    )
    ds = cimhare.read(grid, CO, profiles=both)
    typed = cgmes3.wrap(ds)
    assert type(cgmes3.wrap(ds).ac_line_segments()[0]) is cgmes3.ACLineSegment  # the same one again
    with pytest.raises(ValueError, match="another typed package"):
        nc25.wrap(ds)
    assert type(typed.ac_line_segments()[0]) is cgmes3.ACLineSegment


def test_types(tmp_path: Path) -> None:
    """The modules pass mypy --strict, and give the types of their classes."""
    import subprocess
    import sys

    pytest.importorskip("mypy")
    (tmp_path / "use.py").write_text(USE)
    mypy = [sys.executable, "-m", "mypy", "--strict", "--cache-dir", str(tmp_path / "cache")]
    for args in (["-p", "cimhare_entsoe"], [str(tmp_path / "use.py")]):
        done = subprocess.run([*mypy, *args], capture_output=True, text=True)
        assert done.returncode == 0, done.stdout + done.stderr


def test_profile_constants() -> None:
    """A constant for each keyword, which finds its profile."""
    import importlib

    for name in MODULES:
        p = importlib.import_module(name)
        given = {n: v for n, v in vars(p.Profiles).items() if not n.startswith("_")}
        profiles = p.profile_set().profiles
        assert set(given.values()) == {x.keyword for x in profiles if x.keyword}
        assert all(p.profile_set().profile(v).keyword == v == n for n, v in given.items())
    from cimhare_entsoe import cgmes24 as p24

    assert p24.Profiles.EQ_BD == "EQ_BD" and not hasattr(p24.Profiles, "FH")


def test_docstrings() -> None:
    """Every class, method and property has a docstring; an enumeration's IRI is not a literal."""
    import enum
    import importlib
    import inspect

    for name in MODULES:
        p = importlib.import_module(name)
        missing = []
        for cname, c in vars(p).items():
            if not inspect.isclass(c) or not c.__module__.startswith(name + "."):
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
