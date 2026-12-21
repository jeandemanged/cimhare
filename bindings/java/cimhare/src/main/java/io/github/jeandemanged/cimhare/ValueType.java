// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

/** Kind of the values of a property. */
public enum ValueType {
    /** {@code double}. */
    FLOAT,
    /** {@code long}. */
    INTEGER,
    /** {@code boolean}. */
    BOOLEAN,
    /** Text: also dates, durations and IRIs. */
    TEXT,
    /** A literal of an enumeration. */
    ENUMERATION,
    /** An object: the property is an association. */
    OBJECT,
    /** A value with parts. */
    COMPOUND;

    static ValueType of(int cType) {
        return switch (cType) {
            case Native.T_FLOAT -> FLOAT;
            case Native.T_INTEGER -> INTEGER;
            case Native.T_BOOLEAN -> BOOLEAN;
            case Native.T_ENUMERATION -> ENUMERATION;
            case Native.T_OBJECT -> OBJECT;
            case Native.T_COMPOUND -> COMPOUND;
            default -> TEXT;
        };
    }
}
