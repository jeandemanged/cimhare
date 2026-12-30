// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.lang.foreign.Arena;
import java.lang.foreign.MemorySegment;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

import static java.lang.foreign.ValueLayout.*;

/** cimhare_value to Java and back. */
final class Values {
    private Values() {}

    /** A value copied out of C memory, so that later calls cannot free what it points to. */
    record Raw(int type, boolean bool, int object, int classId, double number, long integer, String text, String language,
            List<String> partNames, List<Raw> parts) {}

    static Raw raw(MemorySegment v) {
        int type = v.get(JAVA_INT, 0);
        long parts = v.get(JAVA_LONG, 80);
        return new Raw(type, v.get(JAVA_BOOLEAN, 4), v.get(JAVA_INT, 8), v.get(JAVA_INT, 12), v.get(JAVA_DOUBLE, 16),
                v.get(JAVA_LONG, 24), Native.textAt(v, 32), Native.textAt(v, 48),
                parts == 0 ? List.of() : Native.structs(v.get(ADDRESS, 64), parts, Native.STR.byteSize(), Native::text),
                parts == 0 ? List.of() : Native.structs(v.get(ADDRESS, 72), parts, Native.VALUE.byteSize(), Values::raw));
    }
    static Object value(Dataset ds, Raw v) {
        return switch (v.type()) {
            case Native.T_NONE -> null;
            case Native.T_FLOAT -> v.number();
            case Native.T_INTEGER -> v.integer();
            case Native.T_BOOLEAN -> v.bool();
            case Native.T_TEXT -> v.language() == null ? v.text() : new LangString(v.text(), v.language());
            case Native.T_ENUMERATION -> new Literal(v.text(), ds.profiles().literalInfo(v.object()).iri());
            case Native.T_IRI -> Iri.of(v.text());
            case Native.T_OBJECT -> ds.object(v.object());
            case Native.T_COMPOUND -> {
                var parts = new LinkedHashMap<String, Object>();
                for (int i = 0; i < v.parts().size(); i++) put(parts, v.partNames().get(i), value(ds, v.parts().get(i)), false);
                yield new CimObject.Compound(v.classId() == Native.NONE ? null : ds.profiles().classInfo(v.classId()), parts);
            }
            default -> new CimObject.Invalid(v.text());
        };
    }
    /** Adds a value under a name; a second one, or {@code many}, makes a list. */
    @SuppressWarnings("unchecked")
    static void put(Map<String, Object> all, String name, Object value, boolean many) {
        var old = all.get(name);
        if (old instanceof List<?> list) {
            ((List<Object>) list).add(value);
        } else if (old != null || many) {
            var list = new ArrayList<Object>();
            if (old != null) list.add(old);
            list.add(value);
            all.put(name, list);
        } else {
            all.put(name, value);
        }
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
            case LangString s -> {
                v.set(JAVA_INT, 0, Native.T_TEXT);
                v.asSlice(32, 16).copyFrom(Native.str(arena, s.text()));
                v.asSlice(48, 16).copyFrom(Native.str(arena, s.language()));
            }
            case Iri i -> {
                v.set(JAVA_INT, 0, Native.T_TEXT);
                v.asSlice(32, 16).copyFrom(Native.str(arena, i.value()));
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
