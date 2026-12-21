// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.lang.foreign.Arena;
import java.lang.foreign.MemorySegment;

import static java.lang.foreign.ValueLayout.*;

/**
 * How to read.
 *
 * @param threads number of threads; 0 means one per core
 * @param strict stop at the first mistake in a file
 * @param record record the read in the journal, while a checkpoint is held
 */
public record ReadOptions(int threads, boolean strict, boolean record) {
    /** One thread per core, tolerant, not recorded. */
    public static ReadOptions defaults() {
        return new ReadOptions(0, false, false);
    }
    /** With another number of threads. */
    public ReadOptions withThreads(int n) {
        return new ReadOptions(n, strict, record);
    }
    /** Strict or tolerant. */
    public ReadOptions withStrict(boolean s) {
        return new ReadOptions(threads, s, record);
    }
    /** Recorded or not. */
    public ReadOptions withRecord(boolean r) {
        return new ReadOptions(threads, strict, r);
    }
    MemorySegment segment(Arena arena) {
        var s = arena.allocate(Native.READ_OPTIONS, 4);
        s.set(JAVA_INT, 0, threads);
        s.set(JAVA_BOOLEAN, 4, strict);
        s.set(JAVA_BOOLEAN, 5, record);
        return s;
    }
}
