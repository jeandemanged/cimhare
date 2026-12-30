# SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
# SPDX-License-Identifier: Apache-2.0
"""Tutorial, chapter 5: docs/pages/tutorial/query.md."""

import cimhare
from cimhare_entsoe import cgmes3


def test_select(ds: cgmes3.Dataset) -> None:
    # --8<-- [start:select]
    rows = ds.query("""
        SELECT ?line ?r {
            ?line a cim:ACLineSegment ; cim:ACLineSegment.r ?r
            FILTER(?r > 2)
        }
        ORDER BY DESC(?r)
    """)

    assert len(rows) == 3
    assert rows[0]["r"] == 5.203
    assert isinstance(rows[0]["line"], cgmes3.ACLineSegment)

    # a row can be unpacked
    for line, r in rows:
        assert line.r == r

    # as a table, a pyarrow.Table: needs pip install "cimhare[arrow]"
    table = rows.to_arrow()
    assert table.column_names == ["line", "r"]
    # --8<-- [end:select]


def test_group(ds: cgmes3.Dataset) -> None:
    # --8<-- [start:group]
    rows = ds.query("""
        SELECT ?station (COUNT(?load) AS ?loads) (SUM(?p) AS ?total) {
            ?load a/rdfs:subClassOf* cim:EnergyConsumer ;
                cim:EnergyConsumer.p ?p ;
                cim:Equipment.EquipmentContainer/cim:VoltageLevel.Substation/cim:IdentifiedObject.name ?station
        }
        GROUP BY ?station
        ORDER BY ?station
    """)

    assert [tuple(row) for row in rows] == [("Anvers", 1, 1), ("PP_Brussels", 2, 400)]

    # without the subclasses
    assert not ds.query("ASK { ?load a cim:EnergyConsumer }")
    # --8<-- [end:group]


def test_ask(ds: cgmes3.Dataset) -> None:
    # --8<-- [start:ask]
    # is there a line without terminals?
    found = ds.query("""
        ASK {
            ?line a cim:ACLineSegment
            FILTER NOT EXISTS { ?line ^cim:Terminal.ConductingEquipment ?terminal }
        }
    """)

    assert found.answer is False
    # --8<-- [end:ask]


def test_files(ds: cgmes3.Dataset) -> None:
    # --8<-- [start:files]
    rows = ds.query("""
        SELECT DISTINCT ?file ?time {
            GRAPH ?file { ?machine cim:RotatingMachine.p ?p }
            ?file md:Model.scenarioTime ?time
        }
    """)

    ssh = ds.instance("SSH")
    assert [row["file"] for row in rows] == [ssh.header.id]
    assert rows[0]["time"] == "2021-03-25T15:30:00Z"

    # or query some files only
    machines = "SELECT ?machine { ?machine cim:RotatingMachine.p ?p }"
    assert len(ds.query(machines, instances=[ssh])) == 2
    assert len(ds.query(machines, instances=[ds.instance("EQ")])) == 0
    # --8<-- [end:files]


def test_graphs(ds: cgmes3.Dataset) -> None:
    # --8<-- [start:graphs]
    query = "SELECT DISTINCT ?file { GRAPH ?file { ?machine cim:RotatingMachine.p ?p } }"
    rows = ds.query(query, graphs="files")

    # the graph of a file, to find it in the result or to use it in a query
    ssh = ds.instance("SSH")
    assert ssh.graph_name("files").endswith("20210325T1530Z_1D_BE_SSH_001.xml")
    assert [row["file"] for row in rows] == [ssh.graph_name("files")]
    # --8<-- [end:graphs]


def test_types(ds: cgmes3.Dataset) -> None:
    # --8<-- [start:types]
    row = ds.query("""
        SELECT ?name ?kind ?class {
            ?machine cim:SynchronousMachine.operatingMode ?kind ; cim:IdentifiedObject.name ?name ; a ?class
        }
    """)[0]

    # an enumeration value and an IRI are also a str
    assert type(row["name"]) is str
    assert isinstance(row["kind"], cimhare.EnumValue)
    assert isinstance(row["class"], cimhare.Iri)

    assert row["kind"] == "SynchronousMachineOperatingMode.generator"
    assert row["kind"].iri == "http://iec.ch/TC57/CIM100#SynchronousMachineOperatingMode.generator"
    assert row["class"] == "http://iec.ch/TC57/CIM100#SynchronousMachine"
    # --8<-- [end:types]


def test_warnings(ds: cgmes3.Dataset) -> None:
    # --8<-- [start:warnings]
    # the sequence number is a number, and "1" is text
    query = """SELECT ?terminal { ?terminal cim:ACDCTerminal.sequenceNumber "1" }"""
    rows = ds.query(query)

    assert len(rows) == 0
    assert "use a variable and FILTER(?x = 1)" in rows.warnings[0]

    # numbers as numbers, or everything as text
    better = "SELECT ?terminal { ?terminal cim:ACDCTerminal.sequenceNumber ?n FILTER(?n = 1) }"
    assert len(ds.query(better)) == 30
    assert len(ds.query(query, values="text")) == 30
    # --8<-- [end:warnings]
