// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.lang.foreign.Arena;
import java.lang.foreign.MemorySegment;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;

import static java.lang.foreign.ValueLayout.*;

/** SHACL shapes. They can check any number of datasets, see {@link Dataset#validate}. */
public final class Shapes implements AutoCloseable {
    private final Handle handle;
    private final List<ShapeFile> files;
    private final List<ShapeProblem> problems;
    private boolean shared;

    private Shapes(Handle handle) {
        this.handle = handle;
        var files = new ArrayList<ShapeFile>();
        var problems = new ArrayList<ShapeProblem>();
        try (var arena = Arena.ofConfined()) {
            var info = arena.allocate(Native.SHAPES_INFO, 8);
            Native.invoke(Native.shapes_describe, pointer(), info);
            var s = arena.allocate(Native.SHAPE_FILE, 8);
            for (long i = 0; i < info.get(JAVA_LONG, 0); i++) {
                Native.invoke(Native.shapes_file, pointer(), i, s);
                files.add(new ShapeFile(Native.textAt(s, 0), Native.textAt(s, 16), Native.textAt(s, 32)));
            }
            for (long i = 0; i < info.get(JAVA_LONG, 8); i++) {
                Native.invoke(Native.shapes_problem, pointer(), i, s);
                problems.add(new ShapeProblem(Native.textAt(s, 0), Native.textAt(s, 16), Native.textAt(s, 32)));
            }
        }
        this.files = List.copyOf(files);
        this.problems = List.copyOf(problems);
    }

    /** Reads Turtle files, or directories and zips with them. */
    public static Shapes load(Path... paths) {
        return load(Input.of(paths));
    }
    /**
     * Reads files, also from memory. Files that {@code owl:imports} refers to are found among the inputs.
     *
     * <p>What cannot be read or checked is in {@link #problems}, and in {@link Report#notRun}.
     *
     * @throws FormatException if an input has no Turtle file
     */
    public static Shapes load(List<Input> inputs) {
        try (var arena = Arena.ofConfined()) {
            var out = arena.allocate(ADDRESS);
            Native.invoke(Native.shapes_load, Input.segment(arena, inputs), (long) inputs.size(), out);
            return new Shapes(new Handle(out.get(ADDRESS, 0), Native.shapes_free));
        }
    }

    /** The files with shapes to run. */
    public List<ShapeFile> files() {
        return files;
    }
    /** What cannot be checked, such as files that are not valid and constraints that are not supported. */
    public List<ShapeProblem> problems() {
        return problems;
    }
    /**
     * Frees the memory now, instead of when the garbage collector finds it. Reports stay valid. The shapes that come
     * with generated classes stay open, as all their datasets share them.
     */
    @Override
    public void close() {
        if (!shared) handle.close();
    }
    /** Number of files and problems. */
    @Override
    public String toString() {
        return files.size() + " shape files, " + problems.size() + " problems";
    }

    /** Makes {@link #close} do nothing. */
    Shapes share() {
        shared = true;
        return this;
    }
    MemorySegment pointer() {
        return handle.get();
    }
}
