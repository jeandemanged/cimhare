// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare.cgmes3.tutorial;

import io.github.jeandemanged.cimhare.*;
import io.github.jeandemanged.cimhare.cgmes3.*;
import org.junit.jupiter.api.Test;

import static org.junit.jupiter.api.Assertions.*;

/** Tutorial, chapter 5: docs/pages/tutorial/query.md. */
class QueryTest extends MicroGrid {
    @Test
    void select() {
        try (var ds = belgium()) {
            // --8<-- [start:select]
            QueryResult rows = ds.query("""
                    SELECT ?line ?r {
                        ?line a cim:ACLineSegment ; cim:ACLineSegment.r ?r
                        FILTER(?r > 2)
                    }
                    ORDER BY DESC(?r)
                    """);

            assertEquals(3, rows.size());
            assertEquals(5.203, rows.get(0).getDouble("r", 0));

            for (Row row : rows) {
                var line = (ACLineSegment) row.object("line");
                assertEquals(line.r(), row.getDouble("r", 0));
            }
            // --8<-- [end:select]
        }
    }

    @Test
    void group() {
        try (var ds = belgium()) {
            // --8<-- [start:group]
            QueryResult rows = ds.query("""
                    SELECT ?station (COUNT(?load) AS ?loads) (SUM(?p) AS ?total) {
                        ?load a/rdfs:subClassOf* cim:EnergyConsumer ;
                            cim:EnergyConsumer.p ?p ;
                            cim:Equipment.EquipmentContainer/cim:VoltageLevel.Substation/cim:IdentifiedObject.name ?station
                    }
                    GROUP BY ?station
                    ORDER BY ?station
                    """);

            assertEquals(2, rows.size());
            assertEquals("PP_Brussels", rows.get(1).getString("station"));
            assertEquals(2, rows.get(1).getLong("loads", 0));
            assertEquals(400, rows.get(1).getDouble("total", 0));

            // without the subclasses
            assertFalse(ds.query("ASK { ?load a cim:EnergyConsumer }").answer());
            // --8<-- [end:group]
        }
    }

    @Test
    void ask() {
        try (var ds = belgium()) {
            // --8<-- [start:ask]
            // is there a line without terminals?
            QueryResult found = ds.query("""
                    ASK {
                        ?line a cim:ACLineSegment
                        FILTER NOT EXISTS { ?line ^cim:Terminal.ConductingEquipment ?terminal }
                    }
                    """);

            assertFalse(found.answer());
            // --8<-- [end:ask]
        }
    }

    @Test
    void files() {
        try (var ds = belgium()) {
            // --8<-- [start:files]
            QueryResult rows = ds.query("""
                    SELECT DISTINCT ?file ?time {
                        GRAPH ?file { ?machine cim:RotatingMachine.p ?p }
                        ?file md:Model.scenarioTime ?time
                    }
                    """);

            Instance ssh = ds.instance("SSH");
            assertEquals(1, rows.size());
            assertEquals(ssh.header().id(), rows.get(0).getString("file"));
            assertEquals("2021-03-25T15:30:00Z", rows.get(0).getString("time"));

            // or query some files only
            String machines = "SELECT ?machine { ?machine cim:RotatingMachine.p ?p }";
            var options = QueryOptions.defaults();
            assertEquals(2, ds.query(machines, options.withFiles(ssh)).size());
            assertEquals(0, ds.query(machines, options.withFiles(ds.instance("EQ"))).size());
            // --8<-- [end:files]
        }
    }

    @Test
    void graphs() {
        try (var ds = belgium()) {
            // --8<-- [start:graphs]
            String query = "SELECT DISTINCT ?file { GRAPH ?file { ?machine cim:RotatingMachine.p ?p } }";
            var files = QueryOptions.Graphs.FILES;
            QueryResult rows = ds.query(query, QueryOptions.defaults().withGraphs(files));

            // the graph of a file, to find it in the result or to use it in a query
            Instance ssh = ds.instance("SSH");
            assertTrue(ssh.graphName(files).value().endsWith("20210325T1530Z_1D_BE_SSH_001.xml"));
            assertEquals(1, rows.size());
            assertEquals(ssh.graphName(files), rows.get(0).get("file"));
            // --8<-- [end:graphs]
        }
    }

    @Test
    void types() {
        try (var ds = belgium()) {
            // --8<-- [start:types]
            Row row = ds.query("""
                    SELECT ?name ?kind ?class {
                        ?machine cim:SynchronousMachine.operatingMode ?kind ; cim:IdentifiedObject.name ?name ; a ?class
                    }
                    """).get(0);

            assertInstanceOf(String.class, row.get("name"));
            Literal kind = assertInstanceOf(Literal.class, row.get("kind"));
            assertEquals("SynchronousMachineOperatingMode.generator", kind.literal());
            assertEquals("http://iec.ch/TC57/CIM100#SynchronousMachineOperatingMode.generator", kind.iri());
            assertEquals(new Iri("http://iec.ch/TC57/CIM100#SynchronousMachine"), row.get("class"));

            // or each of them as text
            assertEquals("SynchronousMachineOperatingMode.generator", row.getString("kind"));
            // --8<-- [end:types]
        }
    }

    @Test
    void warnings() {
        try (var ds = belgium()) {
            // --8<-- [start:warnings]
            // the sequence number is a number, and "1" is text
            String query = "SELECT ?terminal { ?terminal cim:ACDCTerminal.sequenceNumber '1' }";
            QueryResult rows = ds.query(query);

            assertEquals(0, rows.size());
            assertTrue(rows.warnings().get(0).contains("use a variable and FILTER(?x = 1)"));

            // numbers as numbers, or everything as text
            String better = "SELECT ?terminal { ?terminal cim:ACDCTerminal.sequenceNumber ?n FILTER(?n = 1) }";
            assertEquals(30, ds.query(better).size());
            var text = QueryOptions.defaults().withValues(QueryOptions.Values.TEXT);
            assertEquals(30, ds.query(query, text).size());
            // --8<-- [end:warnings]
        }
    }
}
