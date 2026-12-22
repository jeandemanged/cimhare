// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

/**
 * One change.
 *
 * @param kind what changed
 * @param object the object; null for a file
 * @param property the property; null if none
 * @param file the file it is in; null if none
 * @param before the old value or target; null if there was none, a list if the attribute had several values
 * @param after the new value or target; null if there is none, a list if the attribute has several values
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
}
