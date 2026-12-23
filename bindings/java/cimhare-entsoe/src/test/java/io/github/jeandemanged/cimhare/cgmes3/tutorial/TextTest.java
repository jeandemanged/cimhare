// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare.cgmes3.tutorial;

import io.github.jeandemanged.cimhare.*;
import io.github.jeandemanged.cimhare.cgmes3.*;
import org.junit.jupiter.api.Test;

import java.util.NoSuchElementException;

import static org.junit.jupiter.api.Assertions.*;

/** Tutorial, chapter 3: docs/pages/tutorial/text.md. */
class TextTest extends MicroGrid {
    @Test
    void text() {
        try (var ds = belgium()) {
            // --8<-- [start:text]
            CimObjects<CimObject> lines = ds.objects("ACLineSegment");
            CimObject line = lines.stream()
                    .filter(x -> x.get("name").equals("BE-Line_1")).findFirst().orElseThrow();

            assertEquals(2.2, line.get("r"));
            assertEquals(2.2, line.get("ACLineSegment.r")); // the full name, the same value
            assertEquals(220.0, line.target("BaseVoltage").get("nominalVoltage"));
            assertEquals(2, line.targets("Terminals").size());
            // --8<-- [end:text]
        }
    }

    @Test
    void constants() {
        try (var ds = belgium()) {
            // --8<-- [start:constants]
            // no lookup for each object, and numbers are not boxed
            PropertyInfo r = ds.profiles().property("ACLineSegment", "r");
            CimObject line = ds.objects("ACLineSegment").get(1);

            assertEquals(2.2, line.getDouble(r, Double.NaN)); // NaN if there is no value
            // --8<-- [end:constants]
        }
    }

    @Test
    void mistake() {
        try (var ds = belgium()) {
            // --8<-- [start:mistake]
            var error = assertThrows(NoSuchElementException.class, () -> ds.objects("AcLineSegment"));
            assertTrue(error.getMessage().contains("ACLineSegment")); // the error suggests it
            // --8<-- [end:mistake]
        }
    }

    @Test
    void classes() {
        try (var ds = belgium()) {
            // --8<-- [start:class]
            CimObject line = ds.get("17086487-56ba-4979-b8de-064025a6b4da");

            assertEquals("ACLineSegment", line.className());
            assertTrue(line.isA("ConductingEquipment"));
            // --8<-- [end:class]

            // --8<-- [start:all]
            var values = line.toMap();

            assertEquals(22.0, values.get("length"));
            assertEquals(true, values.get("inService")); // from the SSH file
            // --8<-- [end:all]
        }
    }

    @Test
    void wrap() {
        try (var core = Dataset.read(Cgmes3Dataset.profileSet(), folder.resolve("MicroGrid-BE-MAS"))) {
            // --8<-- [start:wrap]
            Cgmes3Dataset typed = Cgmes3Dataset.wrap(core); // core: read with Dataset.read

            assertEquals(7, typed.acLineSegments().size());
            // --8<-- [end:wrap]
        }
    }
}
