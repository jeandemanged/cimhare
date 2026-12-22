// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare.cgmes3.tutorial;

import io.github.jeandemanged.cimhare.*;
import io.github.jeandemanged.cimhare.cgmes3.*;
import org.junit.jupiter.api.Test;

import java.nio.file.Path;
import java.util.Arrays;
import java.util.List;

import static org.junit.jupiter.api.Assertions.*;

/** Tutorial, chapter 4: docs/pages/tutorial/columns.md. */
class ColumnsTest extends MicroGrid {
    @Test
    void columns() {
        try (var ds = belgium()) {
            // --8<-- [start:columns]
            CimObjects<ACLineSegment> lines = ds.acLineSegments();
            Table table = lines.columns("name", "r", "BaseVoltage/nominalVoltage");

            double[] r = table.doubles("r");
            assertEquals(15.648, Arrays.stream(r).sum(), 1e-9);
            assertEquals("BE-Line_1", table.strings("name")[1]);
            assertEquals(220, table.doubles("BaseVoltage/nominalVoltage")[1]);
            // --8<-- [end:columns]
        }
    }

    @Test
    void pairs() {
        try (var ds = belgium()) {
            // --8<-- [start:pairs]
            CimObjects<Substation> stations = ds.substations();
            CimObjects.Pairs pairs = stations.followPairs("VoltageLevels");

            assertEquals(6, pairs.targets().size());
            assertEquals(stations.get(pairs.sources()[0]), pairs.targets().get(0).target("Substation"));
            // --8<-- [end:pairs]
        }
    }

    @Test
    void arrow() {
        try (var ds = belgium()) {
            // --8<-- [start:arrow-files]
            List<Path> paths = ds.toArrow(out.resolve("tables")); // a file for each class

            assertTrue(paths.contains(out.resolve("tables/ACLineSegment.arrow")));
            // --8<-- [end:arrow-files]
        }
    }
}
