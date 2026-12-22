// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.lang.foreign.Arena;
import java.lang.foreign.MemorySegment;
import java.util.List;

/**
 * Where a difference model does not fit the model it changes.
 *
 * @param kind what does not fit
 * @param file name of the file with the difference
 * @param object IRI of the object, which the dataset may not have
 * @param property qualified name of the property; null if it is about the object itself
 * @param value what the difference removes or adds, as text, links as IRIs; null if nothing
 * @param found what the model has instead, as text; null if nothing
 */
public record DifferenceConflict(Kind kind, String file, String object, String property, String value, String found) {
    /** What does not fit. */
    public enum Kind {
        /** The difference removes something, or changes an object, that is not there. */
        MISSING,
        /** The difference adds a value where another one stays. */
        OCCUPIED,
        /** The difference removes an object, but not all that the model says about it. */
        LEFT
    }

    /** The conflicts of an array with its length after it. */
    static List<DifferenceConflict> all(MemorySegment struct, long offset) {
        return List.copyOf(Native.structsAt(struct, offset, Native.DIFFERENCE_CONFLICT,
                c -> new DifferenceConflict(Kind.valueOf(Native.textAt(c, 0).toUpperCase(java.util.Locale.ROOT)),
                        Native.textAt(c, 16), Native.textAt(c, 32), Native.textAt(c, 48), Native.textAt(c, 64),
                        Native.textAt(c, 80))));
    }
    /** Throws for a failed read, with the conflicts if there are any. */
    static void check(int status) {
        if (status == Native.FORMAT) {
            String message = Native.lastError(); // before the next call
            try (var arena = Arena.ofConfined()) {
                var out = arena.allocate(16, 8);
                Native.invoke(Native.difference_conflicts, out, out.asSlice(8, 8));
                var all = all(out, 0);
                throw all.isEmpty() ? new FormatException(message) : new DifferenceException(message, all);
            }
        }
        Native.check(status);
    }
}
