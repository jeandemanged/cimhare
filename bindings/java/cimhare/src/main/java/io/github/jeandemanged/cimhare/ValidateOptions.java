// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.lang.foreign.Arena;
import java.lang.foreign.MemorySegment;
import java.time.Duration;
import java.util.Arrays;
import java.util.List;
import java.util.Objects;

import static java.lang.foreign.ValueLayout.*;

/**
 * How to validate: {@code ValidateOptions.defaults().withScope(Scope.INSTANCE)}.
 *
 * @param files only these files, as if the others were not loaded; null for all
 * @param scope on what the shapes run
 * @param threads number of threads; 0 means one per core
 * @param timeout longest time for each query in a shape; null for no limit
 */
public record ValidateOptions(List<Instance> files, Scope scope, int threads, Duration timeout) {
    /** On what shapes run. */
    public enum Scope {
        /** Each shape file on what it is for, by its name and the headers of the files. */
        AUTO,
        /** All shapes on each file by itself. */
        INSTANCE,
        /** All shapes on all files together. */
        TOGETHER
    }
    /** Copies the files. */
    public ValidateOptions {
        if (files != null) files = List.copyOf(files);
        if (threads < 0) throw new IllegalArgumentException("a negative number of threads");
        Objects.requireNonNull(scope);
        if (timeout != null && !timeout.isPositive()) throw new IllegalArgumentException("the timeout is not positive");
    }
    /** All files, each shape file on what it is for, one thread per core. */
    public static ValidateOptions defaults() {
        return new ValidateOptions(null, Scope.AUTO, 0, null);
    }
    /** Only these files. */
    public ValidateOptions withFiles(Instance... files) {
        return new ValidateOptions(Arrays.asList(files), scope, threads, timeout);
    }
    /** On what the shapes run. */
    public ValidateOptions withScope(Scope scope) {
        return new ValidateOptions(files, scope, threads, timeout);
    }
    /** Number of threads; 0 means one per core. */
    public ValidateOptions withThreads(int threads) {
        return new ValidateOptions(files, scope, threads, timeout);
    }
    /** A query in a shape that takes longer, on what it runs on, is in {@link Report#notRun}. */
    public ValidateOptions withTimeout(Duration timeout) {
        return new ValidateOptions(files, scope, threads, timeout);
    }

    MemorySegment segment(Arena arena, Dataset ds) {
        var s = arena.allocate(Native.VALIDATE_OPTIONS, 8);
        if (files != null) {
            for (var f : files) if (!f.dataset().equals(ds)) throw new IllegalArgumentException(f.name() + " is of another dataset");
            s.set(ADDRESS, 0, Native.ints(arena, files.stream().mapToInt(Instance::id).toArray()));
            s.set(JAVA_LONG, 8, files.size());
        }
        s.set(JAVA_INT, 16, scope.ordinal());
        s.set(JAVA_INT, 20, threads);
        if (timeout != null) s.set(JAVA_DOUBLE, 24, timeout.toNanos() / 1e9);
        return s;
    }
}
