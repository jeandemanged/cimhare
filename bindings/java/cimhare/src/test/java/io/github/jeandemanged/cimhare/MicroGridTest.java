// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import org.junit.jupiter.api.Assumptions;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import java.nio.file.Files;
import java.nio.file.Path;
import java.util.stream.IntStream;

import static org.junit.jupiter.api.Assertions.*;

/** MicroGrid BE of the CGMES 3.0 conformity data, if it is there (fetched by {@code ENTSOE/fetch}). */
class MicroGridTest {
    static Path data() {
        String root = System.getProperty("entsoe");
        Assumptions.assumeTrue(root != null, "no test data: run ENTSOE/fetch");
        Path p = Path.of(root);
        Assumptions.assumeTrue(Files.isDirectory(p.resolve("profiles/cgmes-3.0")), "no test data");
        return p;
    }
    static final String BE = "conformity/3.0/casv3/CGMES_ConformityAssessmentScheme_TestConfigurations_v3-0-3/v3.0/"
            + "MicroGrid/MicroGid-BaseCase/MicroGrid-BE-MAS";

    @Test
    void readEditWrite(@TempDir Path dir) {
        var data = data();
        try (var profiles = ProfileSet.load(data.resolve("profiles/cgmes-3.0/CGMES/RDFS"));
             var ds = Dataset.read(profiles, data.resolve(BE))) {
            var lines = ds.objects("ACLineSegment");
            assertEquals(7, lines.size());
            var r = profiles.property("ACLineSegment", "r");
            var line = lines.get(0);
            assertEquals("ACLineSegment", line.className());
            assertEquals(line.get(r), line.getDouble(r, Double.NaN));
            var bv = line.target("BaseVoltage");
            assertNotNull(bv);
            assertFalse(bv.isResolved()); // defined in the boundary set, not read here
            var terminals = line.targets("Terminals");
            assertEquals(2, terminals.size());
            var node = terminals.get(0).target("ConnectivityNode");
            assertEquals("ConnectivityNode", node.className());
            assertTrue(node.targets("Terminals").contains(terminals.get(0)));
            var t = lines.columns("r", "x", "BaseVoltage/nominalVoltage");
            assertEquals(7, t.rows());
            assertEquals(line.getDouble(r, 0), t.doubles("r")[0]);
            assertEquals(ValueType.FLOAT, t.type("BaseVoltage/nominalVoltage"));
            assertArrayEquals(t.doubles("r"), lines.columns(r).doubles("r"));
            assertEquals(bv, lines.columns("BaseVoltage").objects("BaseVoltage")[0]);

            // many threads read at once
            double sum = lines.stream().mapToDouble(l -> l.getDouble(r, 0)).sum();
            double parallel = IntStream.range(0, 64).parallel()
                    .mapToDouble(i -> lines.stream().mapToDouble(l -> l.getDouble(r, 0)).sum()).sum();
            assertEquals(sum * 64, parallel, 1e-9);

            try (var e = ds.edit("raise r")) {
                for (var l : lines) e.setDouble(l, r, l.getDouble(r, 0) * 1.1);
                e.commit();
            }
            var report = ds.write(dir, WriteOptions.defaults().withProfiles("SSH").withCheck(WriteOptions.Check.OFF));
            assertEquals(1, report.files().size()); // r is EQ: SSH is unchanged, written as it was
            report = ds.write(dir.resolve("eq"), WriteOptions.defaults().withProfiles("EQ").withCheck(WriteOptions.Check.OFF));
            assertEquals(1, report.files().size());
            assertFalse(report.stale().isEmpty()); // the other files name the old EQ
        }
    }
}
