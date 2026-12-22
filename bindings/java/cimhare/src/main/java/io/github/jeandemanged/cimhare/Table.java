// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.lang.foreign.Arena;
import java.lang.foreign.MemorySegment;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.NoSuchElementException;

import static java.lang.foreign.ValueLayout.*;

/**
 * Values of objects as columns, copied into Java arrays: one row per object, one column per path. A value may be absent:
 * see {@link #isPresent}.
 */
public final class Table {
    private record Column(ValueType type, long[] present, Object data, long invalid) {}

    private final Dataset dataset;
    private final CimObjects<?> objects;
    private final List<String> paths;
    private final int rows;
    private final Map<String, Column> columns = new HashMap<>();

    Table(CimObjects<?> objects, MemorySegment pointer, String[] paths) {
        this.objects = objects;
        this.dataset = objects.dataset();
        this.paths = List.of(paths);
        this.rows = objects.size();
        try (var arena = Arena.ofConfined()) {
            var c = arena.allocate(Native.COLUMN);
            for (int i = 0; i < paths.length; i++) {
                Native.invoke(Native.table_column, pointer, (long) i, c);
                int n = (int) c.get(JAVA_LONG, 8);
                int type = c.get(JAVA_INT, 0);
                Object data = switch (type) {
                    case Native.T_FLOAT -> n == 0 ? new double[0] : c.get(ADDRESS, 24).reinterpret(n * 8L).toArray(JAVA_DOUBLE);
                    case Native.T_INTEGER -> n == 0 ? new long[0] : c.get(ADDRESS, 32).reinterpret(n * 8L).toArray(JAVA_LONG);
                    case Native.T_BOOLEAN -> booleans(c.get(ADDRESS, 40), n);
                    case Native.T_OBJECT -> n == 0 ? new int[0] : c.get(ADDRESS, 48).reinterpret(n * 4L).toArray(JAVA_INT);
                    case Native.T_NONE -> null;
                    default -> strings(c.get(ADDRESS, 56), c.get(ADDRESS, 64), n);
                };
                columns.put(paths[i], new Column(type == Native.T_NONE ? null : ValueType.of(type),
                        bitmap(c.get(ADDRESS, 16), n), data, c.get(JAVA_LONG, 72)));
            }
        } finally {
            Native.raw(Native.table_free, pointer);
        }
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
    /** The object of each row. */
    public CimObjects<?> objects() {
        return objects;
    }
    /** The IRI of each row. */
    public List<String> iris() {
        return objects.stream().map(CimObject::iri).toList();
    }
    /** Number of values that are not valid for their type, for the columns that have any. They count as absent. */
    public Map<String, Long> invalid() {
        var found = new LinkedHashMap<String, Long>();
        for (var p : paths) if (columns.get(p).invalid() > 0) found.put(p, columns.get(p).invalid());
        return found;
    }
    /** The paths, one per column. */
    public List<String> paths() {
        return paths;
    }
    private Column column(String path) {
        var c = columns.get(path);
        if (c == null) throw new NoSuchElementException("no column " + path + ": the table has " + paths);
        return c;
    }
    private <T> T data(String path, Class<T> array, ValueType... types) {
        var c = column(path);
        if (!List.of(types).contains(c.type())) throw new IllegalArgumentException("column " + path + " is " + c.type());
        return array.cast(c.data());
    }
    /** Kind of the values of a column; null if it has none to tell it from. */
    public ValueType type(String path) {
        return column(path).type();
    }
    /** Whether a row has a value in a column. */
    public boolean isPresent(String path, int row) {
        return (column(path).present()[java.util.Objects.checkIndex(row, rows) >>> 6] & (1L << row)) != 0;
    }
    /** A Float column; NaN where absent. */
    public double[] doubles(String path) {
        return data(path, double[].class, ValueType.FLOAT).clone();
    }
    /** An Integer column; 0 where absent. */
    public long[] longs(String path) {
        return data(path, long[].class, ValueType.INTEGER).clone();
    }
    /** A Boolean column; false where absent. */
    public boolean[] booleans(String path) {
        return data(path, boolean[].class, ValueType.BOOLEAN).clone();
    }
    /** A column of objects; null where absent. */
    public CimObject[] objects(String path) {
        return Arrays.stream(data(path, int[].class, ValueType.OBJECT))
                .mapToObj(i -> i == Native.NONE ? null : dataset.object(i)).toArray(CimObject[]::new);
    }
    /** A text or enumeration column; empty where absent. */
    public String[] strings(String path) {
        return data(path, String[].class, ValueType.TEXT, ValueType.ENUMERATION).clone();
    }
    /** The dataset. */
    public Dataset dataset() {
        return dataset;
    }
}
