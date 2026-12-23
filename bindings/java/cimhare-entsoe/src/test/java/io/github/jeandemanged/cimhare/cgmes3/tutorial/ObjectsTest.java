// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare.cgmes3.tutorial;

import io.github.jeandemanged.cimhare.*;
import io.github.jeandemanged.cimhare.cgmes3.*;
import io.github.jeandemanged.cimhare.cgmes3.enums.WindingConnection;
import org.junit.jupiter.api.Test;

import java.util.HashSet;
import java.util.List;
import java.util.Set;

import static org.junit.jupiter.api.Assertions.*;

/** Tutorial, chapter 2: docs/pages/tutorial/objects.md. */
class ObjectsTest extends MicroGrid {
    @Test
    void find() {
        try (var ds = belgium()) {
            // --8<-- [start:find]
            ACLineSegment line = ds.acLineSegment("17086487-56ba-4979-b8de-064025a6b4da");

            assertEquals("BE-Line_1", line.name());
            assertEquals("urn:uuid:17086487-56ba-4979-b8de-064025a6b4da", line.iri());
            assertEquals("17086487-56ba-4979-b8de-064025a6b4da", line.mrid());

            assertNull(ds.acLineSegment("unknown")); // no file mentions it
            // --8<-- [end:find]

            // --8<-- [start:files]
            var keywords = line.instances().stream()
                    .flatMap(file -> file.profiles().stream()).map(Profile::keyword).toList();
            assertEquals(List.of("EQ", "SC", "SSH"), keywords);
            // --8<-- [end:files]

            // --8<-- [start:referrers]
            var referrers = new HashSet<String>();
            for (Link link : line.referrers()) referrers.add(link.object().className());
            assertEquals(Set.of("Terminal", "SvStatus", "DiagramObject", "Location"), referrers);
            // --8<-- [end:referrers]
        }
    }

    @Test
    void values() {
        // --8<-- [start:values]
        try (var eqOnly = Cgmes3Dataset.read(folder.resolve("MicroGrid-BE-MAS/20210325T1530Z_1D_BE_EQ_001.xml"))) {
            ConformLoad load = eqOnly.conformLoads().get(0);

            assertTrue(load.hasName());
            assertFalse(load.hasP()); // the power of a load is in the SSH file
            assertEquals(0, load.pOr(0)); // with a default, as p() throws: a double cannot be null
        }
        // --8<-- [end:values]
    }

    @Test
    void enumerations() {
        try (var ds = belgium()) {
            // --8<-- [start:enum]
            PowerTransformerEnd end = ds.powerTransformerEnds().get(0);

            assertEquals(WindingConnection.Y, end.connectionKind());
            // --8<-- [end:enum]
        }
    }

    @Test
    void links() {
        try (var ds = belgium()) {
            // --8<-- [start:links]
            Substation station = ds.substations().stream()
                    .filter(s -> s.name().equals("PP_Brussels")).findFirst().orElseThrow();
            SubGeographicalRegion region = station.region(); // one object, or null
            assertEquals("ELIA-Brussels", region.name());

            var levels = new HashSet<String>();
            for (VoltageLevel level : station.voltageLevels()) levels.add(level.name()); // several
            assertEquals(Set.of("225.0", "380.0", "21.0", "110.0", "10.5"), levels);

            assertTrue(region.substations().contains(station)); // the same link, from the other end
            // --8<-- [end:links]
        }
    }

    @Test
    void classes() {
        try (var ds = belgium()) {
            // --8<-- [start:classes]
            CimObjects<ConductingEquipment> equipment = ds.conductingEquipments();
            assertEquals(30, equipment.size());

            var machines = new HashSet<String>();
            for (var e : equipment)
                if (e instanceof SynchronousMachine machine) machines.add(machine.name());
            assertEquals(Set.of("BE-G1", "BE-G2"), machines);
            // --8<-- [end:classes]
        }
    }

    @Test
    void follow() {
        try (var ds = belgium()) {
            // --8<-- [start:follow]
            CimObjects<CimObject> levels = ds.substations().follow("VoltageLevels");
            assertEquals(6, levels.size());
            // --8<-- [end:follow]
        }
    }

    @Test
    void unresolved() {
        // --8<-- [start:unresolved]
        try (var belgium = Cgmes3Dataset.read(folder.resolve("MicroGrid-BE-MAS"))) { // without the boundary
            CimObject missing = belgium.unresolved().get(0);
            assertFalse(missing.isResolved());
        }
        // --8<-- [end:unresolved]
    }
}
