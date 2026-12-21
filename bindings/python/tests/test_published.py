# SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
# SPDX-License-Identifier: Apache-2.0

"""Published profiles and models, if ENTSOE/fetch has fetched them."""

import keyword
import math
from pathlib import Path

import cimhare
import pytest
from numpy.ma import masked

DATA = Path(__file__).resolve().parents[3] / "ENTSOE"
pytestmark = pytest.mark.skipif(not (DATA / "profiles").is_dir(), reason="no test data: run ENTSOE/fetch")
RDFS = DATA / "profiles/cgmes-2.4.15/CGMES/Original/RDFS"


@pytest.fixture(scope="module")
def grid() -> cimhare.Dataset:
    profiles = cimhare.load_profiles(RDFS)
    return cimhare.read(DATA / "conformity/2.4.15/casv2/MicroGrid/BaseCase_BC/CGMES_v2.4.15_MicroGridTestConfiguration_BC_Assembled_v2.zip", profiles=profiles)


@pytest.mark.parametrize("folder", ["cgmes-2.4.15/CGMES/Original/RDFS", "cgmes-3.0", "ncp-2.5.0"])
def test_names(folder):
    """No property is hidden by a member of `Object`, and all work after a dot."""
    folder = DATA / "profiles" / folder
    if not list(folder.glob("*.rdf")):
        folder = next(p.parent for p in sorted(folder.rglob("*.rdf")) if "RDFS" in str(p.parent))
    profiles = cimhare.load_profiles(folder)
    own = set(dir(cimhare.Object))
    for c in profiles.classes:
        for name in dir(c):
            assert name not in own and name.isidentifier() and not keyword.iskeyword(name), name
            assert str(getattr(c, name)).split(".")[-1] == name


def test_columns_equal_objects(grid):
    """Every attribute and single association of every class, both ways."""
    count = 0
    for c in grid.profiles.classes:
        objects = grid.objects(c)
        if not objects:
            continue
        info = {p.name: p for p in grid.profiles.class_info(c).properties}
        for name, p in info.items():
            if p.is_many:
                assert list(objects.follow(name)) == list(dict.fromkeys(t for o in objects for t in o[name]))
                continue
            try:
                column = objects.columns(name)[name]
            except ValueError:
                assert isinstance(next(o[name] for o in objects), cimhare.Compound | None)
                continue
            for o, x in zip(objects, column, strict=True):
                y = o[name]
                if isinstance(y, cimhare.Object):
                    y = y.iri
                if isinstance(x, float) and math.isnan(x) or x is masked:
                    x = None
                assert x == y, (o, name)
                count += x is not None
    assert count > 10_000


def test_round_trip(grid, tmp_path):
    grid.write(tmp_path / "out.zip")
    again = cimhare.read(tmp_path / "out.zip", profiles=grid.profiles)

    def content(ds):
        return {
            o.iri: {k: repr(v) for k, v in o.to_dict().items()} | {"class": o.class_name}
            for o in ds.objects()
        }

    assert content(again) == content(grid)


def test_prof() -> None:
    """NC with its PROF files: profiles named as data names them, with their resources."""
    nc = DATA / "profiles/ncp-2.5.0/NCP"
    if not (nc / "PROF").is_dir():
        pytest.skip("no NC profiles")
    ps = cimhare.load_profiles(nc / "RDFS", nc / "PROF", name="nc-prof")
    co = ps.profile("https://ap.cim4.eu/Contingency/2.3")
    assert co.iri == "https://ap.cim4.eu/Contingency/2.3" and co.keyword == "CO"
    assert co.identifier and co.description and co.prior_version and co.version
    assert any(p == "http://purl.org/dc/terms/publisher" for p, _ in co.fields)
    assert len(co.vocabularies) == 1
    voc = co.vocabularies[0]
    assert voc.role == cimhare.Role.VOCABULARY
    assert voc.iri == "https://ap-voc.cim4.eu/Contingency/2.3"
    assert voc.role_iri == "http://www.w3.org/ns/dx/prof/role/vocabulary"
    assert voc.artifacts[0].endswith("Contingency-AP-Voc-RDFS2020.rdf") and voc.format
    assert voc.label is not None or voc.description is not None or voc.conforms_to == []
    assert co in voc.profiles
    shacl = co.resources_with(cimhare.Role.CONSTRAINTS)[0]
    assert shacl.conforms_to == ["http://www.w3.org/ns/shacl"] and shacl.label
    assert {r.role for r in co.resources} >= {
        cimhare.Role.VOCABULARY,
        cimhare.Role.CONSTRAINTS,
        cimhare.Role.VALIDATION,
        cimhare.Role.SPECIFICATION,
    }
    assert co.classes
    # PROF alone: profiles without their classes
    alone = cimhare.load_profiles(nc / "PROF", name="prof-alone")
    assert all(not p.vocabularies and not p.classes for p in alone.profiles)
