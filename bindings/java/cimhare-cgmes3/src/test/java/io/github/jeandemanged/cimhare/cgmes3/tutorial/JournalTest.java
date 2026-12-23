// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare.cgmes3.tutorial;

import io.github.jeandemanged.cimhare.*;
import io.github.jeandemanged.cimhare.cgmes3.*;
import org.junit.jupiter.api.Test;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

import static org.junit.jupiter.api.Assertions.*;

/** Tutorial, chapter 6: docs/pages/tutorial/journal.md. */
class JournalTest extends MicroGrid {
    @Test
    void journal() {
        try (var ds = belgium()) {
            // --8<-- [start:checkpoint]
            ACLineSegment line = ds.acLineSegment("17086487-56ba-4979-b8de-064025a6b4da");
            Checkpoint start = ds.checkpoint("as received");

            try (var edit = ds.edit("First try")) {
                line.setR(2.5);
                edit.commit();
            }
            try (var edit = ds.edit("Second try")) {
                line.setR(3);
                line.setX(70);
                edit.commit();
            }

            assertEquals(List.of("First try", "Second try"), ds.history().stream().map(Commit::message).toList());
            // --8<-- [end:checkpoint]

            // --8<-- [start:changes]
            Changes changes = ds.changes(start);
            var values = new HashMap<String, List<Object>>();
            for (Change change : changes)
                values.put(change.property().name(), List.of(change.before(), change.after()));

            assertEquals(Map.of("r", List.of(2.2, 3.0), "x", List.of(68.2, 70.0)), values);
            // --8<-- [end:changes]

            // --8<-- [start:undo]
            ds.undo();
            assertEquals(2.5, line.r());

            ds.redo();
            assertEquals(3, line.r());

            ds.undoTo(start);
            assertEquals(2.2, line.r());
            // --8<-- [end:undo]

            // --8<-- [start:release]
            start.close(); // or open it in a try
            // --8<-- [end:release]
            assertTrue(ds.checkpoints().isEmpty());
        }
    }

    @Test
    void listener() {
        try (var ds = belgium()) {
            var line = ds.acLineSegment("17086487-56ba-4979-b8de-064025a6b4da");
            // --8<-- [start:listener]
            var messages = new ArrayList<String>();

            try (var _ = ds.subscribe(event -> {
                if (event.changes().touches("ACLineSegment")) messages.add(event.message());
            })) {
                try (var edit = ds.edit("New impedance")) {
                    line.setR(2.5);
                    edit.commit();
                }
                try (var edit = ds.edit("New load")) {
                    ds.conformLoads().get(0).setP(5);
                    edit.commit();
                }
            }

            assertEquals(List.of("New impedance"), messages);
            // --8<-- [end:listener]
        }
    }

    @Test
    void record() {
        try (var ds = Cgmes3Dataset.read(folder.resolve("MicroGrid-BE-MAS"))) {
            // --8<-- [start:record]
            Checkpoint before = ds.checkpoint("before the boundary");
            ds.add(ReadOptions.defaults().withRecord(true), folder.resolve("MicroGrid-BD-MAS"));
            assertEquals(8, ds.instances().size());

            ds.undo();
            assertEquals(7, ds.instances().size());
            // --8<-- [end:record]
            before.close();
        }
    }
}
