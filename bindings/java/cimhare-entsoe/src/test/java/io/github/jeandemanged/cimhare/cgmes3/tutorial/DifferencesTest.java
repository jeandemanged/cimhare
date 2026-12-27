// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare.cgmes3.tutorial;

import io.github.jeandemanged.cimhare.*;
import io.github.jeandemanged.cimhare.cgmes3.*;
import org.junit.jupiter.api.Test;

import java.util.List;

import static org.junit.jupiter.api.Assertions.*;

/** Tutorial, chapter 11: docs/pages/tutorial/differences.md. */
class DifferencesTest extends MicroGrid {
    @Test
    void read() {
        // --8<-- [start:read]
        try (var ds = Cgmes3Dataset.read(folder.resolve("MicroGrid-NL-MAS"),
                folder.resolve("MicroGrid-NL-MAS-EQ_diff"), folder.resolve("MicroGrid-BD-MAS"))) {
            assertEquals(11, ds.breakers().size()); // 0 without the difference
        }
        // --8<-- [end:read]
    }

    @Test
    void apply() {
        try (var ds = Cgmes3Dataset.read(folder.resolve("MicroGrid-NL-MAS"), folder.resolve("MicroGrid-BD-MAS"))) {
            // --8<-- [start:apply]
            Checkpoint before = ds.checkpoint("before");
            Instance eq = ds.instance(Profiles.EQ);
            assertEquals("urn:uuid:87da6373-3b6c-47a2-9493-1918a8d9df61", eq.header().id());

            var options = ReadOptions.defaults().withMessage("New Dutch grid");
            Applied applied = ds.apply(options, folder.resolve("MicroGrid-NL-MAS-EQ_diff"));

            assertEquals(List.of(eq), applied.instances()); // the file that changed, with the id of the difference
            assertEquals("urn:uuid:9adc1c2c-deb0-4e3b-ac80-1d131f9cb8b8", eq.header().id());
            var created = before.changes().created();
            assertEquals(11, created.stream().filter(o -> o.className().equals("Breaker")).count());

            ds.undo(); // as any other change
            assertEquals("urn:uuid:87da6373-3b6c-47a2-9493-1918a8d9df61", eq.header().id());
            // --8<-- [end:apply]
            ds.redo();

            // --8<-- [start:conflict]
            var error = assertThrows(DifferenceException.class,
                    () -> ds.apply(folder.resolve("MicroGrid-NL-MAS-EQ_diff"))); // a second time

            assertEquals(387, error.conflicts().size());
            DifferenceConflict first = error.conflicts().get(0);
            assertEquals(DifferenceConflict.Kind.MISSING, first.kind());
            assertEquals("TapChangerTablePoint.x", first.property());
            assertEquals("5.68125", first.value()); // what the difference removes
            assertEquals("5.650056", first.found()); // what the model has
            // --8<-- [end:conflict]

            // --8<-- [start:ignore]
            var ignore = ReadOptions.defaults().withTo(eq.name()).withIgnoreConflicts(true);
            applied = ds.apply(ignore, folder.resolve("MicroGrid-NL-MAS-EQ_diff"));

            assertEquals(387, applied.conflicts().size()); // applied in spite of these
            // --8<-- [end:ignore]
            before.close();
        }
    }

    @Test
    void writeSince() {
        // --8<-- [start:write-since]
        try (var ds = Cgmes3Dataset.read(folder.resolve("MicroGrid-NL-MAS"), folder.resolve("MicroGrid-BD-MAS"));
                Checkpoint before = ds.checkpoint("before")) {
            ACLineSegment line = ds.acLineSegments().get(0);
            line.setR(0.5);

            WriteReport report = ds.writeDifferences(out, before);

            assertEquals(1, report.files().size()); // only EQ changed
            var file = report.files().get(0);
            assertEquals("20210325T1530Z_1D_NL_EQ_001_diff.xml", file.name());
            assertEquals("urn:uuid:87da6373-3b6c-47a2-9493-1918a8d9df61", file.supersedes());
            assertEquals(ds.instance(Profiles.EQ).header().id(), file.id()); // a new one

            try (var other = Cgmes3Dataset.read(folder.resolve("MicroGrid-NL-MAS"),
                    folder.resolve("MicroGrid-BD-MAS"), out)) {
                assertEquals(0.5, other.acLineSegment(line.iri()).r());
                // --8<-- [end:write-since]

                // --8<-- [start:inverse]
                Checkpoint after = ds.checkpoint("after");
                ds.undoTo(before);

                ds.writeDifferences(out.resolve("back"), after);

                other.apply(out.resolve("back"));
                assertEquals(line.r(), other.acLineSegment(line.iri()).r());
                // --8<-- [end:inverse]
                assertNotEquals(0.5, line.r());
                after.close();
            }
        }
    }

    @Test
    void writeBase() {
        // --8<-- [start:write-base]
        var day = folder.resolveSibling("MicroGrid-Type3").resolve("IGMs");
        try (var old = Cgmes3Dataset.read(day.resolve("20210423T0830Z_1D_BE_SSH_001.xml"));
                var ds = Cgmes3Dataset.read(day.resolve("20210423T0930Z_1D_BE_SSH_001.xml"))) {
            var options = WriteOptions.defaults().withCheck(WriteOptions.Check.OFF); // SSH alone refers to EQ
            WriteReport report = ds.writeDifferences(out, old, options);

            Instance ssh = ds.instance(Profiles.SSH);
            assertEquals(ssh.header().id(), report.files().get(0).id()); // it leads to exactly this file

            old.apply(out);
            assertEquals(ssh.header().id(), old.instance(Profiles.SSH).header().id());
            assertEquals(195, old.conformLoad("cb459405-cc14-4215-a45c-416789205904").p()); // was 200
        }
        // --8<-- [end:write-base]
    }
}
