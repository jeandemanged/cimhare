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
 * @param severity the least serious shapes that run
 * @param limit after how many results each shape stops; 0 for no limit
 */
public record ValidateOptions(List<Instance> files, Scope scope, int threads, Duration timeout, Severity severity,
        long limit) {
    /** On what shapes run. */
    public enum Scope {
        /** Each shape file on what it is for, by its name and the headers of the files. */
        AUTO,
        /** All shapes on each file by itself. */
        INSTANCE,
        /** All shapes on all files together. */
        TOGETHER
    }
    /** The least serious shapes that run. */
    public enum Severity {
        /** All. */
        INFO,
        /** Those of {@code sh:Warning} and more serious ones. */
        WARNING,
        /** Those of {@code sh:Violation}, and of severities that are not SHACL's own. */
        VIOLATION
    }
    /** Copies the files. */
    public ValidateOptions {
        if (files != null) files = List.copyOf(files);
        if (threads < 0) throw new IllegalArgumentException("a negative number of threads");
        if (limit < 0) throw new IllegalArgumentException("a negative limit");
        Objects.requireNonNull(scope);
        Objects.requireNonNull(severity);
        if (timeout != null && !timeout.isPositive()) throw new IllegalArgumentException("the timeout is not positive");
    }
    /** All files, each shape file on what it is for, one thread per core. */
    public static ValidateOptions defaults() {
        return new ValidateOptions(null, Scope.AUTO, 0, null, Severity.INFO, 0);
    }
    /** Only these files. */
    public ValidateOptions withFiles(Instance... files) {
        return new ValidateOptions(Arrays.asList(files), scope, threads, timeout, severity, limit);
    }
    /** On what the shapes run. */
    public ValidateOptions withScope(Scope scope) {
        return new ValidateOptions(files, scope, threads, timeout, severity, limit);
    }
    /** Number of threads; 0 means one per core. */
    public ValidateOptions withThreads(int threads) {
        return new ValidateOptions(files, scope, threads, timeout, severity, limit);
    }
    /** A query in a shape that takes longer, on what it runs on, is in {@link Report#notRun}. */
    public ValidateOptions withTimeout(Duration timeout) {
        return new ValidateOptions(files, scope, threads, timeout, severity, limit);
    }
    /**
     * Leaves out shapes that are less serious: they do not run, are not in the report, and do not matter for
     * {@link Report#conforms}.
     */
    public ValidateOptions withSeverity(Severity severity) {
        return new ValidateOptions(files, scope, threads, timeout, severity, limit);
    }
    /**
     * Stops each shape after that many results, on all files together; 0 for no limit. {@link Report#notRun} has the
     * shapes with more.
     */
    public ValidateOptions withLimit(long limit) {
        return new ValidateOptions(files, scope, threads, timeout, severity, limit);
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
        s.set(JAVA_LONG, 32, limit);
        s.set(JAVA_INT, 40, severity.ordinal());
        return s;
    }
}
