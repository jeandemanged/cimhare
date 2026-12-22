// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.lang.foreign.Arena;
import java.time.Instant;

import static java.lang.foreign.ValueLayout.*;

/** One commit of the journal: an edit, or a recorded load. */
public final class Commit {
    private final Checkpoint since;
    private final long number;
    private final Instant time;
    private final String message;
    private final boolean isLoad;
    private volatile Changes changes;

    Commit(Checkpoint since, long number, Instant time, String message, boolean isLoad) {
        this.since = since;
        this.number = number;
        this.time = time;
        this.message = message;
        this.isLoad = isLoad;
    }
    /** 1, 2, … for the life of the dataset; never used twice, so history can show 1, 2, 5. */
    public long number() {
        return number;
    }
    /** When it was committed. */
    public Instant time() {
        return time;
    }
    /** The commit message; null if none. */
    public String message() {
        return message;
    }
    /** Whether it read files ({@link ReadOptions#record}); otherwise it is an edit. */
    public boolean isLoad() {
        return isLoad;
    }
    /**
     * What it changed. Read when first asked for, which needs the checkpoint of the history still open, and the commit
     * not undone.
     */
    public Changes changes() {
        var c = changes;
        if (c != null) return c;
        try (var arena = Arena.ofConfined()) {
            var out = arena.allocate(16, 8);
            Native.invoke(Native.commit_changes, since.pointer(), number, out, out.asSlice(8, 8));
            changes = c = Changes.read(since.dataset(), out.get(ADDRESS, 0), out.get(JAVA_LONG, 8));
            return c;
        }
    }
    @Override
    public String toString() {
        return "<Commit " + number + (message == null ? "" : " \"" + message + "\"") + ">";
    }
}
