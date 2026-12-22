// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare.cgmes3.tutorial;

import io.github.jeandemanged.cimhare.*;
import io.github.jeandemanged.cimhare.cgmes3.*;
import org.junit.jupiter.api.Test;

import java.util.ArrayList;
import java.util.List;
import java.util.Map;

import static org.junit.jupiter.api.Assertions.*;

/** The how-to pages: docs/pages/howto. */
class HowtoTest extends MicroGrid {
    @Test
    void split() {
        // --8<-- [start:split]
        try (var ds = Cgmes3Dataset.read(folder.resolve("MicroGrid-BE-MAS"), folder.resolve("MicroGrid-NL-MAS"),
                folder.resolve("MicroGrid-BD-MAS"))) {
            assertEquals(12, ds.acLineSegments().size());

            var authorities = Map.of("BE", "http://elia.be/CGMES", "NL", "http://tennet.nl/CGMES");
            authorities.forEach((name, authority) -> {
                Instance[] files = ds.instances().stream()
                        .filter(f -> f.header() != null && authority.equals(f.header().modelingAuthoritySet()))
                        .toArray(Instance[]::new);
                ds.write(out.resolve(name + ".zip"),
                        WriteOptions.defaults().withFiles(files).withCheck(WriteOptions.Check.FAIL));
            });
        }
        try (var nl = Cgmes3Dataset.read(out.resolve("NL.zip"))) {
            assertEquals(5, nl.acLineSegments().size());
        }
        // --8<-- [end:split]
    }

    @Test
    void compare() {
        var before = folder.resolve("MicroGrid-BE-MAS");
        var after = out;
        try (var changed = Cgmes3Dataset.read(before)) {
            changed.acLineSegment("17086487-56ba-4979-b8de-064025a6b4da").setR(2.5);
            changed.write(after);
        }
        // --8<-- [start:compare]
        try (var old = Cgmes3Dataset.read(before); var changed = Cgmes3Dataset.read(after)) {
            var differences = new ArrayList<String>();
            for (ACLineSegment line : changed.acLineSegments()) {
                CimObject previous = old.get(line.iri());
                if (previous == null || !previous.isResolved())
                    differences.add(line.name() + " is new");
                else if (previous.getDouble("r", Double.NaN) != line.r())
                    differences.add(line.name() + ": r was " + previous.get("r") + ", is " + line.r());
            }
            for (ACLineSegment line : old.acLineSegments())
                if (changed.get(line.iri()) == null) differences.add(line.name() + " is gone");

            assertEquals(List.of("BE-Line_1: r was 2.2, is 2.5"), differences);
        }
        // --8<-- [end:compare]
    }

    @Test
    void check() {
        // --8<-- [start:check]
        try (var ds = Cgmes3Dataset.read(folder.resolve("MicroGrid-BE-MAS"))) {
            for (Warning w : ds.warnings())
                System.out.println(w.file() + ":" + w.line() + ": " + w.message());
            for (CimObject target : ds.unresolved())
                for (Link link : target.referrers())
                    System.out.println(link.object().className() + " " + link.object().mrid() + ": "
                            + link.property().name() + " refers to " + target.mrid() + ", in no file");
            for (Conflict c : ds.conflicts())
                System.out.println(c.object().mrid() + ": files disagree on " + c.property().name());
        }
        // --8<-- [end:check]
    }

    @Test
    void differences() {
        int changed;
        // --8<-- [start:diff-read]
        try (var ds = Cgmes3Dataset.read(folder.resolve("MicroGrid-NL-MAS"),
                folder.resolve("MicroGrid-NL-MAS-EQ_diff"), folder.resolve("MicroGrid-BD-MAS"))) {
            // --8<-- [end:diff-read]
            changed = ds.objects().size();
        }
        // --8<-- [start:diff-apply]
        try (var ds = Cgmes3Dataset.read(folder.resolve("MicroGrid-NL-MAS"), folder.resolve("MicroGrid-BD-MAS"));
                var before = ds.checkpoint("before")) {
            var options = ReadOptions.defaults().withMessage("New Dutch grid");
            Applied applied = ds.apply(options, folder.resolve("MicroGrid-NL-MAS-EQ_diff"));

            for (Instance file : applied.instances())
                System.out.println(file.name() + " is now " + file.header().id());
            Changes changes = before.changes();
            System.out.println(changes.created().size() + " objects created, " + changes.deleted().size() + " deleted");

            ds.undo(); // as any other change
            // --8<-- [end:diff-apply]
            assertEquals(1, applied.instances().size());
            assertTrue(changes.size() > 0);
            ds.redo();
            assertEquals(changed, ds.objects().size());

            // --8<-- [start:diff-conflict]
            try {
                ds.apply(folder.resolve("MicroGrid-NL-MAS-EQ_diff")); // a second time
            } catch (DifferenceException e) {
                for (DifferenceConflict c : e.conflicts())
                    System.out.println(c.kind() + " " + c.object() + " " + c.property() + " " + c.value() + " " + c.found());
            }
            // --8<-- [end:diff-conflict]
            assertThrows(DifferenceException.class, () -> ds.apply(folder.resolve("MicroGrid-NL-MAS-EQ_diff")));

            String eq = applied.instances().get(0).name();
            // --8<-- [start:diff-ignore]
            ds.apply(ReadOptions.defaults().withTo(eq).withIgnoreConflicts(true),
                    folder.resolve("MicroGrid-NL-MAS-EQ_diff"));
            // --8<-- [end:diff-ignore]
        }
    }
}
