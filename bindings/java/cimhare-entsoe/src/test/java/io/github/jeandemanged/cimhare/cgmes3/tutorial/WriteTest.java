// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare.cgmes3.tutorial;

import io.github.jeandemanged.cimhare.*;
import io.github.jeandemanged.cimhare.cgmes3.*;
import org.junit.jupiter.api.Test;

import java.io.IOException;
import java.nio.file.Files;
import java.util.List;

import static org.junit.jupiter.api.Assertions.*;

/** Tutorial, chapter 10: docs/pages/tutorial/write.md. */
class WriteTest extends MicroGrid {
    @Test
    void write() {
        try (var ds = belgium()) {
            // --8<-- [start:write]
            WriteReport report = ds.write(out.resolve("all")); // a folder, or a zip: out.resolve("all.zip")

            assertEquals(8, report.files().size());
            assertTrue(Files.exists(out.resolve("all/20210325T1530Z_1D_BE_EQ_001.xml")));
            // --8<-- [end:write]
        }
    }

    @Test
    void changed() {
        try (var ds = belgium()) {
            // --8<-- [start:headers]
            ds.conformLoads().get(0).setP(5);

            WriteReport report = ds.write(out, WriteOptions.defaults().withProfiles(Profiles.SSH));

            WriteReport.Written file = report.files().get(0);
            assertTrue(file.newHeader());
            assertEquals("urn:uuid:1b092ff0-f8a0-49da-82d3-75eff5f1e820", file.supersedes());
            // --8<-- [end:headers]

            // --8<-- [start:stale]
            Instance stale = report.stale().get(0);
            assertEquals(List.of("TP"), stale.profiles().stream().map(Profile::keyword).toList());
            // --8<-- [end:stale]

            // --8<-- [start:keep]
            var keep = WriteOptions.defaults().withHeaders(WriteOptions.Headers.KEEP); // or NEW, for all files
            report = ds.write(out.resolve("same"), keep);
            assertTrue(report.files().stream().noneMatch(WriteReport.Written::newHeader));
            // --8<-- [end:keep]
        }
    }

    @Test
    void missing() {
        try (var ds = belgium()) {
            // --8<-- [start:missing]
            Instance eq = ds.instance(Profiles.EQ);
            eq.header().setDependentOn(List.of()); // forgets the boundary
            var options = WriteOptions.defaults().withFiles(eq);

            WriteReport report = ds.write(out.resolve("eq"), options);
            WriteReport.Missing missing = report.missing().get(0);
            assertEquals("ACLineSegment", missing.object().className());
            assertEquals("BaseVoltage", missing.property().name());

            assertThrows(WriteException.class,
                    () -> ds.write(out.resolve("strict"), options.withCheck(WriteOptions.Check.FAIL)));
            // --8<-- [end:missing]
        }
    }

    @Test
    void notLoaded() {
        // --8<-- [start:not-loaded]
        try (var ds = Cgmes3Dataset.read(folder.resolve("MicroGrid-BE-MAS"))) { // without the boundary
            WriteReport report = ds.write(out);
            assertEquals(List.of("urn:uuid:536f9bf1-3f8f-a546-87e3-7af2272f29b7"), report.notLoaded());
        }
        // --8<-- [end:not-loaded]
    }

    @Test
    void canonical() throws IOException {
        try (var ds = belgium()) {
            // --8<-- [start:canonical]
            var canonical = WriteOptions.defaults().withCanonical(true);
            ds.write(out.resolve("first"), canonical);
            try (var again = Cgmes3Dataset.read(out.resolve("first"))) {
                again.write(out.resolve("second"), canonical);
            }

            var name = "20210325T1530Z_1D_BE_EQ_001.xml";
            assertEquals(-1, Files.mismatch(out.resolve("first").resolve(name), out.resolve("second").resolve(name)));
            // --8<-- [end:canonical]
        }
    }
}
