// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.lang.foreign.Arena;
import java.lang.foreign.MemorySegment;
import java.time.Instant;
import java.util.ArrayList;
import java.util.List;

import static java.lang.foreign.ValueLayout.*;

/** A position in the journal. Commits are recorded from the oldest checkpoint held on; close it to release it. */
public final class Checkpoint implements AutoCloseable {
    private final Dataset dataset;
    private final Handle handle;
    private final String label;

    Checkpoint(Dataset dataset, MemorySegment pointer, String label) {
        this.dataset = dataset;
        this.handle = Handle.of(this, pointer, Native.checkpoint_free);
        this.label = label;
    }
    MemorySegment pointer() {
        return handle.get();
    }
    /** The label given; null if none. */
    public String label() {
        return label;
    }

    /** Commits since the checkpoint, oldest first. */
    public List<Commit> history() {
        try (var arena = Arena.ofConfined()) {
            var out = arena.allocate(ADDRESS);
            var count = arena.allocate(JAVA_LONG);
            Native.invoke(Native.history, pointer(), out, count);
            long n = count.get(JAVA_LONG, 0);
            var list = new ArrayList<Commit>();
            if (n == 0) return list;
            var all = out.get(ADDRESS, 0).reinterpret(n * Native.COMMIT);
            for (long i = 0; i < n; i++) {
                var c = all.asSlice(i * Native.COMMIT, Native.COMMIT);
                list.add(new Commit(c.get(JAVA_LONG, 0), Instant.ofEpochSecond(c.get(JAVA_LONG, 8)), Native.textAt(c, 16),
                        c.get(JAVA_BOOLEAN, 32), c.get(JAVA_LONG, 40)));
            }
            return list;
        }
    }
    /** Net changes since the checkpoint. */
    public List<Change> changes() {
        try (var arena = Arena.ofConfined()) {
            var out = arena.allocate(ADDRESS);
            var count = arena.allocate(JAVA_LONG);
            Native.invoke(Native.changes, pointer(), out, count);
            return Change.list(dataset, out.get(ADDRESS, 0), count.get(JAVA_LONG, 0));
        }
    }
    /** Releases it: what only it needed is freed. */
    @Override
    public void close() {
        handle.close();
    }
}
