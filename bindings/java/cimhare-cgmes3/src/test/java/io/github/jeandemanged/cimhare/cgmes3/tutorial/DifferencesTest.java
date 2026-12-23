// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare.cgmes3.tutorial;

import io.github.jeandemanged.cimhare.*;
import io.github.jeandemanged.cimhare.cgmes3.*;
import org.junit.jupiter.api.Test;

import java.util.List;

import static org.junit.jupiter.api.Assertions.*;

/** Tutorial, chapter 9: docs/pages/tutorial/differences.md. */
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
}
