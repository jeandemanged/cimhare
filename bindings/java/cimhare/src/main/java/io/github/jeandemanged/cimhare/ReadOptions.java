// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.lang.foreign.Arena;
import java.lang.foreign.MemorySegment;
import java.util.Map;
import java.util.TreeMap;

import static java.lang.foreign.ValueLayout.*;

/**
 * How to read.
 *
 * @param threads number of threads; 0 means one per core
 * @param strict stop at the first mistake in a file
 * @param record record the read in the journal, while a checkpoint is held
 * @param namespaceAliases wrong namespaces in the files, with the right ones to read instead
 */
public record ReadOptions(int threads, boolean strict, boolean record, Map<String, String> namespaceAliases) {
    /** Copies the map. */
    public ReadOptions {
        namespaceAliases = Map.copyOf(namespaceAliases);
    }
    /** One thread per core, tolerant, not recorded. */
    public static ReadOptions defaults() {
        return new ReadOptions(0, false, false, Map.of());
    }
    /** With another number of threads. */
    public ReadOptions withThreads(int n) {
        return new ReadOptions(n, strict, record, namespaceAliases);
    }
    /** Strict or tolerant. */
    public ReadOptions withStrict(boolean s) {
        return new ReadOptions(threads, s, record, namespaceAliases);
    }
    /** Recorded or not. */
    public ReadOptions withRecord(boolean r) {
        return new ReadOptions(threads, strict, r, namespaceAliases);
    }
    /** With corrections of namespaces: wrong ones to right ones. */
    public ReadOptions withNamespaceAliases(Map<String, String> aliases) {
        return new ReadOptions(threads, strict, record, aliases);
    }
    MemorySegment segment(Arena arena) {
        var s = arena.allocate(Native.READ_OPTIONS, 8);
        s.set(JAVA_INT, 0, threads);
        s.set(JAVA_BOOLEAN, 4, strict);
        s.set(JAVA_BOOLEAN, 5, record);
        var aliases = arena.allocate(Native.ALIAS * Math.max(namespaceAliases.size(), 1), 8);
        long at = 0;
        for (var a : new TreeMap<>(namespaceAliases).entrySet()) {
            aliases.asSlice(at, 16).copyFrom(Native.str(arena, a.getKey()));
            aliases.asSlice(at + 16, 16).copyFrom(Native.str(arena, a.getValue()));
            at += Native.ALIAS;
        }
        s.set(ADDRESS, 8, aliases);
        s.set(JAVA_LONG, 16, namespaceAliases.size());
        return s;
    }
}
