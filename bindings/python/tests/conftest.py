# SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
# SPDX-License-Identifier: Apache-2.0

from pathlib import Path

import cimhare
import pytest

RDFS = Path(__file__).parents[3] / "tests/data/rdfs"
NS = "http://example.org/cim#"


def model(name: str, body: str) -> bytes:
    return f"""<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:c="{NS}"
    xmlns:x="http://example.org/ext#" xmlns:md="http://iec.ch/TC57/61970-552/ModelDescription/1#">
    <md:FullModel rdf:about="urn:uuid:{name}"><md:Model.version>001</md:Model.version>
    <md:Model.profile>http://example.org/EQ/1.2</md:Model.profile></md:FullModel>{body}</rdf:RDF>""".encode()


A = model("a", """
    <c:Line rdf:ID="_1"><c:Line.r>1.5</c:Line.r><c:Thing.name>één</c:Thing.name>
      <x:Thing.color rdf:resource="http://example.org/cim#Color.red"/><x:Thing.odd>1</x:Thing.odd></c:Line>
    <c:Line rdf:ID="_2"><c:Line.r>abc</c:Line.r>
      <c:Line.address><c:Address><c:Thing.name>street</c:Thing.name></c:Address></c:Line.address></c:Line>
    <c:Pin rdf:ID="_p"><c:Pin.Line rdf:resource="#_1"/></c:Pin>
    <c:Strange rdf:ID="_x"/>""")
B = model("b", """
    <c:Pin rdf:ID="_q"><c:Pin.Line rdf:resource="#_2"/></c:Pin>
    <c:Pin rdf:ID="_r"><c:Pin.Line rdf:resource="#_1"/><c:Thing.name>pin</c:Thing.name></c:Pin>
    <c:Pin rdf:ID="_s"><c:Pin.Line rdf:resource="#_gone"/></c:Pin>
    <c:Line rdf:about="#_1"><c:Thing.name>other</c:Thing.name></c:Line>""")


@pytest.fixture(autouse=True, scope="session")
def cache(tmp_path_factory: pytest.TempPathFactory):
    with pytest.MonkeyPatch.context() as m:
        for name in ("XDG_CACHE_HOME", "HOME", "LOCALAPPDATA"):
            m.setenv(name, str(tmp_path_factory.mktemp("cache")))
        yield


@pytest.fixture(scope="session")
def profiles(tmp_path_factory: pytest.TempPathFactory) -> cimhare.ProfileSet:
    # gives the compound a part: `Address.name`, inherited
    text = (RDFS / "new-eq.rdf").read_text(encoding="utf-8")
    text = text.replace(
        'rdf:about="#Address">', 'rdf:about="#Address"><rdfs:subClassOf rdf:resource="#Thing"/>'
    )
    eq = tmp_path_factory.mktemp("rdfs") / "eq.rdf"
    eq.write_text(text, encoding="utf-8")
    return cimhare.load_profiles(eq, RDFS / "old-ssh.rdf", name="test")


@pytest.fixture
def ds(profiles: cimhare.ProfileSet) -> cimhare.Dataset:
    return cimhare.read(A, B, profiles=profiles)
