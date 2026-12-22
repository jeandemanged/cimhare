// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare.cgmes24.tutorial;

// --8<-- [start:imports]
import io.github.jeandemanged.cimhare.cgmes24.*;
// --8<-- [end:imports]
import org.junit.jupiter.api.Test;

import java.nio.file.Files;
import java.nio.file.Path;

import static org.junit.jupiter.api.Assertions.*;
import static org.junit.jupiter.api.Assumptions.assumeTrue;

/** Tutorial, chapter 11: docs/pages/tutorial/cgmes24.md. */
class Cgmes24ChapterTest {
    static final Path folder =
            Path.of(System.getProperty("entsoe"), "conformity/2.4.15/casv2/MicroGrid/BaseCase_BC");

    @Test
    void read() {
        assumeTrue(Files.exists(folder), "no test data: run ENTSOE/fetch");
        // --8<-- [start:read]
        var zip = folder.resolve("CGMES_v2.4.15_MicroGridTestConfiguration_BC_Assembled_v2.zip");
        try (var ds = Cgmes24Dataset.read(zip)) {
            assertEquals(14, ds.instances().size());
            assertEquals(12, ds.acLineSegments().size());
        }
        // --8<-- [end:read]
        try (var ds = Cgmes24Dataset.read(zip)) {
            // --8<-- [start:mrid]
            ACLineSegment line = ds.acLineSegments().get(0);

            assertFalse(line.hasMRID()); // the files do not have this attribute
            assertEquals("17086487-56ba-4979-b8de-064025a6b4da", line.mrid());
            // --8<-- [end:mrid]
        }
    }
}
