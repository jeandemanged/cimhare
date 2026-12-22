// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.lang.foreign.MemorySegment;
import java.util.ArrayList;
import java.util.List;

import static java.lang.foreign.ValueLayout.*;

/**
 * One change.
 *
 * @param kind what changed
 * @param object the object; null for a file
 * @param property the property; null if none
 * @param file the file it is in; null if none
 * @param before the old value or target
 * @param after the new value or target
 */
public record Change(Kind kind, CimObject object, PropertyInfo property, Instance file, Object before, Object after) {
    /** What changed. */
    public enum Kind {
        /** An object was created. */
        CREATE,
        /** An object was deleted. */
        DELETE,
        /** A value was set or removed. */
        SET,
        /** A link was added. */
        LINK,
        /** A link was removed. */
        UNLINK,
        /** A file was added. */
        FILE,
        /** A file was removed. */
        REMOVE_FILE,
        /** A header field changed. */
        HEADER
    }

    private record Row(int kind, int object, int property, int file, Values.Raw before, Values.Raw after) {}

    /** Copies every row first: resolving objects and properties calls C, which frees the array. */
    static List<Change> list(Dataset ds, MemorySegment pointer, long n) {
        var rows = new ArrayList<Row>();
        if (n > 0) {
            var all = pointer.reinterpret(n * Native.CHANGE);
            for (long i = 0; i < n; i++) {
                var c = all.asSlice(i * Native.CHANGE, Native.CHANGE);
                rows.add(new Row(c.get(JAVA_INT, 0), c.get(JAVA_INT, 4), c.get(JAVA_INT, 8), c.get(JAVA_INT, 12),
                        Values.raw(c.asSlice(16, Native.VALUE.byteSize())), Values.raw(c.asSlice(80, Native.VALUE.byteSize()))));
            }
        }
        var kinds = Kind.values();
        var out = new ArrayList<Change>(rows.size());
        for (var r : rows) {
            var object = r.object() == Native.NONE ? null : ds.object(r.object());
            var property = r.property() == Native.NONE ? null : ds.profiles().property(r.property());
            out.add(new Change(r.kind() < kinds.length ? kinds[r.kind()] : Kind.HEADER, object, property, ds.instance(r.file()),
                    Values.value(ds, r.before(), object, property), Values.value(ds, r.after(), object, property)));
        }
        return out;
    }
}
