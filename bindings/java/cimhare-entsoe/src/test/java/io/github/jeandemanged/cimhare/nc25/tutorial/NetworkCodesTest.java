// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare.nc25.tutorial;

// --8<-- [start:core]
import io.github.jeandemanged.cimhare.*;
import io.github.jeandemanged.cimhare.Dataset; // not the class Dataset of the Network Codes
// --8<-- [end:core]
// --8<-- [start:imports]
import io.github.jeandemanged.cimhare.nc25.*;
// --8<-- [end:imports]
// --8<-- [start:two-imports]
import io.github.jeandemanged.cimhare.cgmes3.ACLineSegment; // the Network Codes have a class with this name too
import io.github.jeandemanged.cimhare.cgmes3.Cgmes3Dataset;
import io.github.jeandemanged.cimhare.cgmes3.SynchronousMachine;
import io.github.jeandemanged.cimhare.nc25.ContingencyEquipment;
import io.github.jeandemanged.cimhare.nc25.Nc25Dataset;
// --8<-- [end:two-imports]
import org.junit.jupiter.api.BeforeAll;
import org.junit.jupiter.api.Test;

import java.nio.file.Files;
import java.nio.file.Path;
import java.util.HashMap;
import java.util.List;

import static org.junit.jupiter.api.Assertions.*;
import static org.junit.jupiter.api.Assumptions.assumeTrue;

/** Tutorial, chapter 13: docs/pages/tutorial/network-codes.md. */
class NetworkCodesTest {
    static final Path ENTSOE = Path.of(System.getProperty("entsoe"));
    static final Path belgovia = ENTSOE.resolve("models/relicapgrid/Instance/Belgovia");

    @BeforeAll
    static void data() {
        assumeTrue(Files.exists(belgovia), "no test data: run ENTSOE/fetch");
    }

    @Test
    void read() {
        // --8<-- [start:read]
        try (var ds = Nc25Dataset.read(belgovia.resolve("NetworkCode/cimxml/Belgovia_CO.xml"))) {
            assertEquals(16, ds.contingencies().size());

            Contingency contingency = ds.contingencies().get(0);
            assertEquals("CO3", contingency.name());
            assertEquals(List.of("G1"),
                    contingency.contingencyElement().stream().map(ContingencyElement::name).toList());
        }
        // --8<-- [end:read]
    }

    @Test
    void twoDatasets() {
        // --8<-- [start:two]
        try (var grid = Cgmes3Dataset.read(belgovia.resolve("Grid/cimxml"));
             var codes = Nc25Dataset.read(belgovia.resolve("NetworkCode/cimxml/Belgovia_CO.xml"))) {
            var lost = new HashMap<String, CimObject>();
            for (ContingencyEquipment element : codes.contingencyEquipments())
                lost.put(element.contingency().name(), grid.get(element.equipment().iri()));

            ACLineSegment line = assertInstanceOf(ACLineSegment.class, lost.get("CO4_BO_Line_2"));
            assertEquals("BO-Line_2", line.name());
            assertInstanceOf(SynchronousMachine.class, lost.get("CO3"));
        }
        // --8<-- [end:two]
    }

    @Test
    void withGrid() {
        Path cgmes = ENTSOE.resolve("profiles/cgmes-3.0/CGMES"), codes = ENTSOE.resolve("profiles/ncp-2.5.0/NCP");
        // --8<-- [start:grid]
        try (var profiles = ProfileSet.load(cgmes.resolve("RDFS"), codes.resolve("RDFS"), codes.resolve("PROF"));
             var ds = Dataset.read(profiles, belgovia.resolve("Grid/cimxml"),
                     belgovia.resolve("NetworkCode/cimxml/Belgovia_CO.xml"))) {
            var lost = new HashMap<Object, Object>();
            for (CimObject contingency : ds.objects("Contingency"))
                for (CimObject element : contingency.targets("ContingencyElement"))
                    lost.put(contingency.get("name"), element.target("Equipment").get("name"));

            assertEquals("BO-G2", lost.get("CO3"));
            assertEquals("BO-Line_2", lost.get("CO4_BO_Line_2"));
        }
        // --8<-- [end:grid]
    }
}
