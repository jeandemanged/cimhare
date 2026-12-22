// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.lang.foreign.Arena;
import java.lang.foreign.MemorySegment;
import java.util.Arrays;
import java.util.List;

import static java.lang.foreign.ValueLayout.*;

/**
 * How to write: which files, their headers and the reference check. See the user guide, "Writing".
 *
 * @param canonical the same bytes for the same content
 * @param headers which files get a new header
 * @param check what to do with references that reach no object
 * @param profiles only files with these profile keywords, such as {@code SSH}; null for all
 * @param files only these files, by name; null for all
 * @param format the file format
 */
public record WriteOptions(boolean canonical, Headers headers, Check check, List<String> profiles, List<String> files,
        Format format) {
    /** A file format. */
    public enum Format {
        /** CIM/XML, {@code .xml}. */
        CIM_XML,
        /** Turtle, {@code .ttl}. */
        TURTLE,
        /** TriG, {@code .trig}: one named graph per file. */
        TRIG,
        /**
         * The binary format of cimhare, {@code .chb}: the whole dataset in one file, for caching. Only cimhare
         * reads it, with the same profiles. Headers stay as they are, the other options do not apply, and the
         * report lists no files. A path ending in {@code .chb} gives it whatever the format.
         */
        BINARY
    }
    /** Which files get a new header. */
    public enum Headers {
        /** Changed files. */
        AUTO,
        /** All files written. */
        NEW,
        /** None. */
        KEEP
    }
    /** References that reach no object. */
    public enum Check {
        /** Listed in the report. */
        WARN,
        /** Nothing is written: {@link WriteException}. */
        FAIL,
        /** Not checked. */
        OFF
    }
    /** Not canonical, new headers for changed files, check as a warning, all files. */
    public static WriteOptions defaults() {
        return new WriteOptions(false, Headers.AUTO, Check.WARN, null, null, Format.CIM_XML);
    }
    /** Only files with these profiles. */
    public WriteOptions withProfiles(String... keywords) {
        return new WriteOptions(canonical, headers, check, List.of(keywords), files, format);
    }
    /** Only these files. */
    public WriteOptions withFiles(String... names) {
        return new WriteOptions(canonical, headers, check, profiles, List.of(names), format);
    }
    /** Only these files. */
    public WriteOptions withFiles(Instance... instances) {
        return withFiles(Arrays.stream(instances).map(Instance::name).toArray(String[]::new));
    }
    /** Header handling. */
    public WriteOptions withHeaders(Headers h) {
        return new WriteOptions(canonical, h, check, profiles, files, format);
    }
    /** Reference check. */
    public WriteOptions withCheck(Check c) {
        return new WriteOptions(canonical, headers, c, profiles, files, format);
    }
    /** Canonical or not. */
    public WriteOptions withCanonical(boolean c) {
        return new WriteOptions(c, headers, check, profiles, files, format);
    }
    /** File format. */
    public WriteOptions withFormat(Format f) {
        return new WriteOptions(canonical, headers, check, profiles, files, f);
    }

    MemorySegment segment(Arena arena, Dataset ds) {
        var s = arena.allocate(Native.WRITE_OPTIONS, 8);
        s.set(JAVA_BOOLEAN, 0, canonical);
        s.set(JAVA_INT, 4, headers.ordinal());
        s.set(JAVA_INT, 8, check.ordinal());
        if (files != null) {
            var ids = files.stream().mapToInt(f -> ds.instance(f).id()).toArray();
            s.set(ADDRESS, 16, Native.ints(arena, ids));
            s.set(JAVA_LONG, 24, ids.length);
        }
        if (profiles != null) {
            s.set(ADDRESS, 32, Native.strs(arena, profiles.toArray(String[]::new)));
            s.set(JAVA_LONG, 40, profiles.size());
        }
        s.set(JAVA_INT, 48, format.ordinal());
        return s;
    }
}
