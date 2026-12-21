// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.lang.foreign.Arena;
import java.lang.foreign.MemorySegment;

import static java.lang.foreign.ValueLayout.*;

/** cimhare_value to Java and back. */
final class Values {
    private Values() {}

    /** A value copied out of C memory, so that later calls cannot free what it points to. */
    record Raw(int type, boolean bool, int object, double number, long integer, String text) {}

    static Raw raw(MemorySegment v) {
        int type = v.get(JAVA_INT, 0);
        String text = type == Native.T_TEXT || type == Native.T_ENUMERATION || type == Native.T_INVALID
                ? Native.textAt(v, 32) : null;
        return new Raw(type, v.get(JAVA_BOOLEAN, 4), v.get(JAVA_INT, 8), v.get(JAVA_DOUBLE, 16), v.get(JAVA_LONG, 24), text);
    }
    static Object value(Dataset ds, Raw v, CimObject owner, PropertyInfo property) {
        return switch (v.type()) {
            case Native.T_NONE -> null;
            case Native.T_FLOAT -> v.number();
            case Native.T_INTEGER -> v.integer();
            case Native.T_BOOLEAN -> v.bool();
            case Native.T_TEXT -> v.text();
            case Native.T_ENUMERATION -> new Literal(v.text());
            case Native.T_OBJECT -> ds.object(v.object());
            case Native.T_COMPOUND -> new CimObject.Compound(owner, property);
            default -> new CimObject.Invalid(v.text());
        };
    }

    static Object read(Dataset ds, MemorySegment v, CimObject owner, PropertyInfo property) {
        return value(ds, raw(v), owner, property);
    }

    static MemorySegment write(Arena arena, Object value) {
        var v = arena.allocate(Native.VALUE);
        switch (value) {
            case null -> v.set(JAVA_INT, 0, Native.T_NONE);
            case Double d -> number(v, d);
            case Float f -> number(v, f);
            case Long l -> integer(v, l);
            case Integer i -> integer(v, i);
            case Short i -> integer(v, i);
            case Byte i -> integer(v, i);
            case Boolean b -> {
                v.set(JAVA_INT, 0, Native.T_BOOLEAN);
                v.set(JAVA_BOOLEAN, 4, b);
            }
            case CimEnum e -> {
                v.set(JAVA_INT, 0, Native.T_ENUMERATION);
                v.asSlice(32, 16).copyFrom(Native.str(arena, e.literal()));
            }
            case CharSequence s -> {
                v.set(JAVA_INT, 0, Native.T_TEXT);
                v.asSlice(32, 16).copyFrom(Native.str(arena, s.toString()));
            }
            case CimObject o -> {
                v.set(JAVA_INT, 0, Native.T_OBJECT);
                v.set(JAVA_INT, 8, o.id());
            }
            default -> throw new IllegalArgumentException("cimhare cannot set a " + value.getClass().getName());
        }
        return v;
    }
    private static void number(MemorySegment v, double d) {
        v.set(JAVA_INT, 0, Native.T_FLOAT);
        v.set(JAVA_DOUBLE, 16, d);
    }
    private static void integer(MemorySegment v, long l) {
        v.set(JAVA_INT, 0, Native.T_INTEGER);
        v.set(JAVA_LONG, 24, l);
    }
}
