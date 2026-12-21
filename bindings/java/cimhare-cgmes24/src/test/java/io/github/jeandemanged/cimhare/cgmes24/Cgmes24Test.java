// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare.cgmes24;

import org.junit.jupiter.api.Assumptions;
import org.junit.jupiter.api.Test;

import java.nio.file.Files;
import java.nio.file.Path;

import static org.junit.jupiter.api.Assertions.*;

/** Generated classes for CGMES 2.4.15 on MicroGrid, read with the profiles that come with them. */
class Cgmes24Test {
    static final Path MICRO = Path.of(System.getProperty("entsoe"), "conformity/2.4.15/casv2/MicroGrid/BaseCase_BC/"
            + "CGMES_v2.4.15_MicroGridTestConfiguration_BC_Assembled_v2.zip");

    @Test
    void readsMicroGrid() {
        Assumptions.assumeTrue(Files.exists(MICRO), "no test data: run ENTSOE/fetch");
        try (var ds = Cgmes24Dataset.read(MICRO)) {
            assertFalse(ds.acLineSegments().isEmpty());
            for (ACLineSegment line : ds.acLineSegments()) {
                assertTrue(line.hasR());
                assertFalse(line.terminals().isEmpty());
                // 2.4.15 gives the mRID only in rdf:ID: _ and the mRID
                assertFalse(line.hasMRID());
                assertEquals(line.iri().replaceFirst("^(urn:uuid:|_)", ""), line.mrid());
            }
            assertEquals("ACLineSegment", ACLineSegment.info().name());
        }
    }
}
