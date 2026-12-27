// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.lang.foreign.Arena;
import java.lang.foreign.MemorySegment;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;

import static java.lang.foreign.ValueLayout.*;

/** What {@link Dataset#validate} found. It is complete: later edits do not change it, and it needs no close. */
public final class Report {
    private final Dataset ds;
    private final Handle handle;
    private final boolean conforms;
    private final List<ValidationResult> results;
    private final List<ShapeRun> runs;
    private final List<NotRun> notRun;

    Report(Dataset ds, Handle handle) {
        this.ds = ds;
        this.handle = handle;
        var pointer = handle.get();
        var results = new ArrayList<ValidationResult>();
        var runs = new ArrayList<ShapeRun>();
        var notRun = new ArrayList<NotRun>();
        try (var arena = Arena.ofConfined()) {
            var info = arena.allocate(Native.REPORT_INFO, 8);
            Native.invoke(Native.report_describe, pointer, info);
            conforms = info.get(JAVA_BOOLEAN, 0);
            var r = arena.allocate(Native.VALIDATION_RESULT, 8);
            for (long i = 0; i < info.get(JAVA_LONG, 8); i++) {
                Native.invoke(Native.report_result, ds.pointer(), pointer, i, r);
                results.add(result(ds, r));
            }
            for (long i = 0; i < info.get(JAVA_LONG, 16); i++) {
                Native.invoke(Native.report_run, pointer, i, r);
                String file = Native.textAt(r, 0), scope = Native.textAt(r, 16);
                long count = r.get(JAVA_LONG, 48);
                var instances = Arrays.stream(Native.idsAt(r, 32)).mapToObj(ds::instance).toList();
                runs.add(new ShapeRun(file, scope, instances, count));
            }
            for (long i = 0; i < info.get(JAVA_LONG, 24); i++) {
                Native.invoke(Native.report_not_run, pointer, i, r);
                String file = Native.textAt(r, 0), shape = Native.textAt(r, 16), reason = Native.textAt(r, 40);
                notRun.add(new NotRun(file, shape, instance(ds, r.get(JAVA_INT, 32)), reason));
            }
        }
        this.results = List.copyOf(results);
        this.runs = List.copyOf(runs);
        this.notRun = List.copyOf(notRun);
    }
    private static ValidationResult result(Dataset ds, MemorySegment r) {
        // copied before the calls that make the objects, which free it
        var object = Values.raw(r.asSlice(0, Native.VALUE.byteSize()));
        var value = Values.raw(r.asSlice(136, Native.VALUE.byteSize()));
        String className = Native.textAt(r, 88), property = Native.textAt(r, 104), propertyIri = Native.textAt(r, 120),
                severity = Native.textAt(r, 224), message = Native.textAt(r, 240), expected = Native.textAt(r, 256),
                constraint = Native.textAt(r, 272), shape = Native.textAt(r, 288), shapeName = Native.textAt(r, 304),
                shapeFile = Native.textAt(r, 320);
        int instance = r.get(JAVA_INT, 336);
        return new ValidationResult(object.type() == Native.T_OBJECT ? ds.object(object.object()) : null, object.text(),
                className, property, propertyIri, value(ds, value), severity, message, expected, constraint, shape,
                shapeName, shapeFile, instance(ds, instance));
    }
    private static Object value(Dataset ds, Values.Raw v) {
        return switch (v.type()) {
            case Native.T_ENUMERATION, Native.T_IRI -> v.text();
            default -> Values.value(ds, v);
        };
    }
    private static Instance instance(Dataset ds, int id) {
        return id == Native.NONE ? null : ds.instance(id);
    }

    /**
     * Whether there are no results, and nothing that could not be checked: see {@link #notRun}. As in the standard,
     * results of any severity matter, unless {@link ValidateOptions#withSeverity} was used.
     */
    public boolean conforms() {
        return conforms;
    }
    /** What does not conform, in the order of the shape files. */
    public List<ValidationResult> results() {
        return results;
    }
    /** The shape files that ran, and on what. */
    public List<ShapeRun> runs() {
        return runs;
    }
    /** What could not be checked: unsupported parts of shapes, and files that no shapes are for. */
    public List<NotRun> notRun() {
        return notRun;
    }
    /**
     * Writes it as an {@code sh:ValidationReport} in Turtle, the format of the standard, for other tools. The file must
     * not exist, and the dataset must still be open. {@code sh:conforms} is {@link #conforms}, so also false if something
     * could not be checked: comments at the start of the file say what.
     */
    public void writeTurtle(Path path) {
        try (var arena = Arena.ofConfined()) {
            Native.invoke(Native.report_write_turtle, ds.pointer(), handle.get(), Native.str(arena, path.toString()));
        }
    }
    /** Number of results, and of what could not be checked. */
    @Override
    public String toString() {
        return results.size() + " results, " + notRun.size() + " not run";
    }
}
