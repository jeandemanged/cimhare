// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare.cgmes3.tutorial;

import io.github.jeandemanged.cimhare.*;
import io.github.jeandemanged.cimhare.cgmes3.*;
import org.junit.jupiter.api.Test;

import static org.junit.jupiter.api.Assertions.*;

/** Tutorial, chapter 9: docs/pages/tutorial/differences.md. */
class DifferencesTest extends MicroGrid {
    @Test
    void differences() {
        int changed;
        // --8<-- [start:read]
        try (var ds = Cgmes3Dataset.read(folder.resolve("MicroGrid-NL-MAS"),
                folder.resolve("MicroGrid-NL-MAS-EQ_diff"), folder.resolve("MicroGrid-BD-MAS"))) {
            // --8<-- [end:read]
            changed = ds.objects().size();
        }
        // --8<-- [start:apply]
        try (var ds = Cgmes3Dataset.read(folder.resolve("MicroGrid-NL-MAS"), folder.resolve("MicroGrid-BD-MAS"));
                var before = ds.checkpoint("before")) {
            var options = ReadOptions.defaults().withMessage("New Dutch grid");
            Applied applied = ds.apply(options, folder.resolve("MicroGrid-NL-MAS-EQ_diff"));

            for (Instance file : applied.instances())
                System.out.println(file.name() + " is now " + file.header().id());
            Changes changes = before.changes();
            System.out.println(changes.created().size() + " objects created, " + changes.deleted().size() + " deleted");

            ds.undo(); // as any other change
            // --8<-- [end:apply]
            assertEquals(1, applied.instances().size());
            assertTrue(changes.size() > 0);
            ds.redo();
            assertEquals(changed, ds.objects().size());

            // --8<-- [start:conflict]
            try {
                ds.apply(folder.resolve("MicroGrid-NL-MAS-EQ_diff")); // a second time
            } catch (DifferenceException e) {
                for (DifferenceConflict c : e.conflicts())
                    System.out.println(c.kind() + " " + c.object() + " " + c.property() + " " + c.value() + " " + c.found());
            }
            // --8<-- [end:conflict]
            assertThrows(DifferenceException.class, () -> ds.apply(folder.resolve("MicroGrid-NL-MAS-EQ_diff")));

            String eq = applied.instances().get(0).name();
            // --8<-- [start:ignore]
            ds.apply(ReadOptions.defaults().withTo(eq).withIgnoreConflicts(true),
                    folder.resolve("MicroGrid-NL-MAS-EQ_diff"));
            // --8<-- [end:ignore]
        }
    }
}
