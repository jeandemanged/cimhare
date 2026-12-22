// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.lang.foreign.Arena;
import java.lang.foreign.MemorySegment;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;

import static java.lang.foreign.ValueLayout.*;

/**
 * How to read files with {@link Dataset#read} and {@link Dataset#add}, and difference models with {@link Dataset#apply}.
 *
 * @param threads number of threads; 0 means one per core
 * @param strict stop at the first mistake in a file
 * @param record record the read in the journal, while a checkpoint is held
 * @param namespaceAliases wrong namespaces in the files, with the right ones to read instead
 * @param to the files that difference models change: names, or model ids; empty for those of the models they supersede
 * @param ignoreConflicts apply difference models that do not fit as far as possible, instead of throwing
 *        {@link DifferenceException}
 * @param message message of the commit, for {@code add} and {@code apply}; null for none
 */
public record ReadOptions(int threads, boolean strict, boolean record, Map<String, String> namespaceAliases,
        List<String> to, boolean ignoreConflicts, String message) {
    /** Copies the map and the list. */
    public ReadOptions {
        namespaceAliases = Map.copyOf(namespaceAliases);
        to = List.copyOf(to);
    }
    /** One thread per core, tolerant, not recorded. */
    public static ReadOptions defaults() {
        return new ReadOptions(0, false, false, Map.of(), List.of(), false, null);
    }
    /** With another number of threads. */
    public ReadOptions withThreads(int n) {
        return new ReadOptions(n, strict, record, namespaceAliases, to, ignoreConflicts, message);
    }
    /** Strict or tolerant. */
    public ReadOptions withStrict(boolean s) {
        return new ReadOptions(threads, s, record, namespaceAliases, to, ignoreConflicts, message);
    }
    /** Recorded or not. */
    public ReadOptions withRecord(boolean r) {
        return new ReadOptions(threads, strict, r, namespaceAliases, to, ignoreConflicts, message);
    }
    /** With corrections of namespaces: wrong ones to right ones. */
    public ReadOptions withNamespaceAliases(Map<String, String> aliases) {
        return new ReadOptions(threads, strict, record, aliases, to, ignoreConflicts, message);
    }
    /** With the files that difference models change: names, or model ids. */
    public ReadOptions withTo(String... files) {
        return new ReadOptions(threads, strict, record, namespaceAliases, List.of(files), ignoreConflicts, message);
    }
    /** Difference models that do not fit are applied as far as possible, or refused. */
    public ReadOptions withIgnoreConflicts(boolean i) {
        return new ReadOptions(threads, strict, record, namespaceAliases, to, i, message);
    }
    /** With a message for the commit. */
    public ReadOptions withMessage(String m) {
        return new ReadOptions(threads, strict, record, namespaceAliases, to, ignoreConflicts, m);
    }
    MemorySegment segment(Arena arena) {
        var s = arena.allocate(Native.READ_OPTIONS, 8);
        s.set(JAVA_INT, 0, threads);
        s.set(JAVA_BOOLEAN, 4, strict);
        s.set(JAVA_BOOLEAN, 5, record);
        s.set(JAVA_BOOLEAN, 6, ignoreConflicts);
        var aliases = arena.allocate(Native.ALIAS * Math.max(namespaceAliases.size(), 1), 8);
        long at = 0;
        for (var a : new TreeMap<>(namespaceAliases).entrySet()) {
            aliases.asSlice(at, 16).copyFrom(Native.str(arena, a.getKey()));
            aliases.asSlice(at + 16, 16).copyFrom(Native.str(arena, a.getValue()));
            at += Native.ALIAS;
        }
        s.set(ADDRESS, 8, aliases);
        s.set(JAVA_LONG, 16, namespaceAliases.size());
        s.set(ADDRESS, 24, Native.strs(arena, to.toArray(String[]::new)));
        s.set(JAVA_LONG, 32, to.size());
        s.asSlice(40, 16).copyFrom(Native.str(arena, message));
        return s;
    }
}
