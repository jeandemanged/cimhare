// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.lang.foreign.Arena;
import java.lang.foreign.MemorySegment;
import java.time.Instant;
import java.util.List;

import static java.lang.foreign.ValueLayout.*;

/** A position in the journal. Commits are recorded from the oldest checkpoint held on; close it to release it. */
public final class Checkpoint implements AutoCloseable {
    private final Dataset dataset;
    private final Handle handle;
    private final String label;
    final long number;

    Checkpoint(Dataset dataset, MemorySegment pointer, String label) {
        this.dataset = dataset;
        this.handle = Handle.of(this, pointer, Native.checkpoint_free);
        this.label = label;
        this.number = (long) Native.raw(Native.checkpoint_number, pointer);
    }
    MemorySegment pointer() {
        return handle.get();
    }
    Dataset dataset() {
        return dataset;
    }
    /** The label given; null if none. */
    public String label() {
        return label;
    }

    /** Commits since the checkpoint, oldest first. */
    public List<Commit> history() {
        try (var arena = Arena.ofConfined()) {
            var out = arena.allocate(16, 8);
            Native.invoke(Native.history, pointer(), out, out.asSlice(8, 8));
            return List.copyOf(Native.structsAt(out, 0, Native.COMMIT, c -> new Commit(this, c.get(JAVA_LONG, 0),
                    Instant.ofEpochSecond(c.get(JAVA_LONG, 8)), Native.textAt(c, 16), c.get(JAVA_BOOLEAN, 32))));
        }
    }
    /** Net changes since the checkpoint. */
    public Changes changes() {
        try (var arena = Arena.ofConfined()) {
            var out = arena.allocate(16, 8);
            Native.invoke(Native.changes, pointer(), out, out.asSlice(8, 8));
            return Changes.read(dataset, out.get(ADDRESS, 0), out.get(JAVA_LONG, 8));
        }
    }
    /** False once closed, or once a change after an undo dropped the commits it needs; using it then fails. */
    public boolean isValid() {
        return handle.isOpen() && dataset.held().stream().anyMatch(h -> h.number() == number && h.isValid());
    }
    /** Releases it: what only it needed is freed. */
    @Override
    public void close() {
        dataset.released(this);
        handle.close();
    }
}
