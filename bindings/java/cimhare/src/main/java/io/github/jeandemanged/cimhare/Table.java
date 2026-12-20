// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.lang.foreign.Arena;
import java.lang.foreign.MemorySegment;
import java.nio.charset.StandardCharsets;
import java.util.List;

import static java.lang.foreign.ValueLayout.*;

/**
 * Values of objects as columns, copied into Java arrays. Absent values are marked in a bitmap: bit {@code i % 64} of
 * {@code present(c)[i / 64]} is set if row {@code i} has a value.
 */
public final class Table {
    private final Dataset dataset;
    private final List<String> paths;
    private final int rows;
    private final String[] types;
    private final long[][] present;
    private final Object[] data;

    Table(Dataset dataset, MemorySegment pointer, String[] paths) {
        this.dataset = dataset;
        this.paths = List.of(paths);
        this.types = new String[paths.length];
        this.present = new long[paths.length][];
        this.data = new Object[paths.length];
        int n = 0;
        try (var arena = Arena.ofConfined()) {
            var c = arena.allocate(Native.COLUMN);
            for (int i = 0; i < paths.length; i++) {
                Native.invoke(Native.table_column, pointer, (long) i, c);
                n = (int) c.get(JAVA_LONG, 8);
                present[i] = bitmap(c.get(ADDRESS, 16), n);
                int type = c.get(JAVA_INT, 0);
                types[i] = switch (type) {
                    case Native.T_FLOAT -> "float";
                    case Native.T_INTEGER -> "integer";
                    case Native.T_BOOLEAN -> "boolean";
                    case Native.T_OBJECT -> "object";
                    case Native.T_ENUMERATION -> "enumeration";
                    case Native.T_NONE -> "none";
                    default -> "text";
                };
                data[i] = switch (type) {
                    case Native.T_FLOAT -> n == 0 ? new double[0] : c.get(ADDRESS, 24).reinterpret(n * 8L).toArray(JAVA_DOUBLE);
                    case Native.T_INTEGER -> n == 0 ? new long[0] : c.get(ADDRESS, 32).reinterpret(n * 8L).toArray(JAVA_LONG);
                    case Native.T_BOOLEAN -> booleans(c.get(ADDRESS, 40), n);
                    case Native.T_OBJECT -> n == 0 ? new int[0] : c.get(ADDRESS, 48).reinterpret(n * 4L).toArray(JAVA_INT);
                    case Native.T_NONE -> null;
                    default -> strings(c.get(ADDRESS, 56), c.get(ADDRESS, 64), n);
                };
            }
        } finally {
            Native.raw(Native.table_free, pointer);
        }
        this.rows = n;
    }
    private static long[] bitmap(MemorySegment validity, int n) {
        var out = new long[(n + 63) / 64];
        if (n == 0 || validity.equals(MemorySegment.NULL)) return out;
        byte[] bytes = validity.reinterpret((n + 7) / 8).toArray(JAVA_BYTE);
        for (int i = 0; i < bytes.length; i++) out[i / 8] |= (bytes[i] & 0xFFL) << (8 * (i % 8));
        return out;
    }
    private static boolean[] booleans(MemorySegment p, int n) {
        var out = new boolean[n];
        if (n == 0) return out;
        byte[] b = p.reinterpret(n).toArray(JAVA_BYTE);
        for (int i = 0; i < n; i++) out[i] = b[i] != 0;
        return out;
    }
    private static String[] strings(MemorySegment offsets, MemorySegment text, int n) {
        var out = new String[n];
        if (n == 0) return out;
        long[] o = offsets.reinterpret((n + 1) * 8L).toArray(JAVA_LONG);
        byte[] t = o[n] == 0 ? new byte[0] : text.reinterpret(o[n]).toArray(JAVA_BYTE);
        for (int i = 0; i < n; i++) out[i] = new String(t, (int) o[i], (int) (o[i + 1] - o[i]), StandardCharsets.UTF_8);
        return out;
    }

    /** Number of rows: one per object. */
    public int rows() {
        return rows;
    }
    /** The paths, one per column. */
    public List<String> paths() {
        return paths;
    }
    /** Type of a column: float, integer, boolean, object, enumeration, text or none. */
    public String type(int column) {
        return types[column];
    }
    /** The presence bitmap of a column. */
    public long[] present(int column) {
        return present[column].clone();
    }
    /** Whether a row has a value in a column. */
    public boolean isPresent(int column, int row) {
        return (present[column][row >>> 6] & (1L << row)) != 0;
    }
    private <T> T column(int column, String type, Class<T> cls) {
        if (!types[column].equals(type)) throw new IllegalArgumentException("column " + column + " is " + types[column]);
        return cls.cast(data[column]);
    }
    /** A float column; NaN where absent, but see {@link #present}. */
    public double[] doubles(int column) {
        return column(column, "float", double[].class).clone();
    }
    /** An integer column; 0 where absent. */
    public long[] longs(int column) {
        return column(column, "integer", long[].class).clone();
    }
    /** A boolean column; false where absent. */
    public boolean[] booleans(int column) {
        return column(column, "boolean", boolean[].class).clone();
    }
    /** Object ids; -1 where absent. */
    public int[] objectIds(int column) {
        return column(column, "object", int[].class).clone();
    }
    /** A text or enumeration column; empty where absent. */
    public String[] strings(int column) {
        if (types[column].equals("enumeration")) return ((String[]) data[column]).clone();
        return column(column, "text", String[].class).clone();
    }
    /** The dataset. */
    public Dataset dataset() {
        return dataset;
    }
}
