// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.lang.foreign.Arena;
import java.lang.foreign.MemorySegment;
import java.time.Duration;
import java.util.Arrays;
import java.util.List;

import static java.lang.foreign.ValueLayout.*;

/**
 * How to run a query: {@code QueryOptions.defaults().withTimeout(Duration.ofSeconds(30))}.
 *
 * @param files only what these files say; null for all
 * @param timeout longest time; null for no limit
 * @param values how the query sees values
 * @param graphs what the named graphs are
 */
public record QueryOptions(List<Instance> files, Duration timeout, Values values, Graphs graphs) {
    /** How a query sees values. */
    public enum Values {
        /** With the types of the profiles: {@code ?r = 1} works, and {@code ?r = "1"} is never true. */
        TYPED,
        /** All as text, for queries written for stores that do not know the profiles. */
        TEXT
    }
    /** What {@code GRAPH} takes. */
    public enum Graphs {
        /** One model, by its IRI. A file without a header has the name that {@link #FILES} gives. */
        MODELS,
        /** One file, by its name as an IRI, such as {@code file:EQ.xml}. */
        FILES
    }
    /** Copies the files. */
    public QueryOptions {
        if (files != null) files = List.copyOf(files);
        if (timeout != null && !timeout.isPositive()) throw new IllegalArgumentException("the timeout is not positive");
        java.util.Objects.requireNonNull(values);
        java.util.Objects.requireNonNull(graphs);
    }
    /** All files, no limit, typed values, graphs of models. */
    public static QueryOptions defaults() {
        return new QueryOptions(null, null, Values.TYPED, Graphs.MODELS);
    }
    /** Only what these files say. */
    public QueryOptions withFiles(Instance... files) {
        return new QueryOptions(Arrays.asList(files), timeout, values, graphs);
    }
    /** The query fails with a {@link QueryTimeoutException} after this time. */
    public QueryOptions withTimeout(Duration timeout) {
        return new QueryOptions(files, timeout, values, graphs);
    }
    /** How the query sees values. */
    public QueryOptions withValues(Values values) {
        return new QueryOptions(files, timeout, values, graphs);
    }

    /** What the named graphs are: see {@link Instance#graphName(Graphs)}. */
    public QueryOptions withGraphs(Graphs graphs) {
        return new QueryOptions(files, timeout, values, graphs);
    }

    MemorySegment segment(Arena arena, Dataset ds) {
        var s = arena.allocate(Native.QUERY_OPTIONS, 8);
        if (files != null) {
            for (var f : files) if (!f.dataset().equals(ds)) throw new IllegalArgumentException(f.name() + " is of another dataset");
            s.set(ADDRESS, 0, Native.ints(arena, files.stream().mapToInt(Instance::id).toArray()));
            s.set(JAVA_LONG, 8, files.size());
        }
        if (timeout != null) s.set(JAVA_DOUBLE, 16, timeout.toNanos() / 1e9);
        s.set(JAVA_BOOLEAN, 24, values == Values.TEXT);
        s.set(JAVA_BOOLEAN, 25, graphs == Graphs.FILES);
        return s;
    }
}
