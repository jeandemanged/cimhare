// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.lang.foreign.Arena;
import java.lang.foreign.MemorySegment;
import java.nio.charset.StandardCharsets;
import java.util.AbstractList;
import java.util.ArrayList;
import java.util.List;
import java.util.NoSuchElementException;
import java.util.Objects;
import java.util.RandomAccess;

import static java.lang.foreign.ValueLayout.*;

/**
 * What {@link Dataset#query} found: the rows of a {@code SELECT}, or the {@link #answer} of an {@code ASK}. It is
 * complete: later edits do not change it, and it needs no close.
 */
public final class QueryResult extends AbstractList<Row> implements RandomAccess {
    /** Values of one variable, as cimhare_result_values. */
    private record Column(byte[] kinds, long[] values, long[] offsets, byte[] text) {
        String text(int from, int to) {
            return new String(text, from, to - from, StandardCharsets.UTF_8);
        }
    }

    private final Dataset dataset;
    private final List<String> names, warnings;
    private final List<Column> columns = new ArrayList<>();
    private final int size;
    private final Boolean answer;

    QueryResult(Dataset dataset, MemorySegment pointer) {
        this.dataset = dataset;
        try (var arena = Arena.ofConfined()) {
            var info = arena.allocate(Native.RESULT_INFO, 8);
            Native.invoke(Native.result_describe, pointer, info);
            names = Native.textsAt(info, 0);
            warnings = Native.textsAt(info, 16);
            size = Math.toIntExact(info.get(JAVA_LONG, 32));
            answer = info.get(JAVA_BOOLEAN, 40) ? info.get(JAVA_BOOLEAN, 41) : null;
            var c = arena.allocate(Native.RESULT_COLUMN, 8);
            for (int i = 0; i < names.size(); i++) {
                Native.invoke(Native.result_column, pointer, (long) i, c);
                long[] offsets = c.get(ADDRESS, 16).reinterpret((size + 1L) * 8).toArray(JAVA_LONG);
                columns.add(new Column(c.get(ADDRESS, 0).reinterpret(size).toArray(JAVA_BYTE),
                        c.get(ADDRESS, 8).reinterpret(size * 8L).toArray(JAVA_LONG), offsets,
                        c.get(ADDRESS, 24).reinterpret(offsets[size]).toArray(JAVA_BYTE)));
            }
        }
    }

    /** Names of the variables, without {@code ?}. */
    public List<String> names() {
        return names;
    }
    /**
     * The answer of an {@code ASK}.
     *
     * @throws IllegalStateException for a {@code SELECT}
     */
    public boolean answer() {
        if (answer == null) throw new IllegalStateException("a SELECT has rows, not an answer");
        return answer;
    }
    /**
     * Parts of the query that are valid but probably do not mean what they should, such as a number compared with text,
     * or a class that the profiles do not have. Look here if rows are missing.
     */
    public List<String> warnings() {
        return warnings;
    }
    /** Number of rows. */
    @Override
    public int size() {
        return size;
    }
    /** A row. */
    @Override
    public Row get(int index) {
        return new Row(this, Objects.checkIndex(index, size));
    }

    int column(String name) {
        int i = names.indexOf(name.startsWith("?") ? name.substring(1) : name);
        if (i < 0) throw new NoSuchElementException("no variable " + name + ", only " + String.join(", ", names));
        return i;
    }
    Object value(int row, int column) {
        var c = columns.get(column);
        long v = c.values()[row];
        int from = (int) c.offsets()[row], to = (int) c.offsets()[row + 1];
        return switch (c.kinds()[row]) {
            case Native.T_NONE -> null;
            case Native.T_FLOAT -> Double.longBitsToDouble(v);
            case Native.T_INTEGER -> v;
            case Native.T_BOOLEAN -> v != 0;
            case Native.T_OBJECT -> dataset.object((int) v);
            case Native.T_TEXT -> {
                int end = from + (int) v;
                yield end == to ? c.text(from, to) : new LangString(c.text(from, end), c.text(end, to));
            }
            case Native.T_ENUMERATION -> new Literal(c.text(from, to), dataset.profiles().literalInfo((int) v).iri());
            default -> Iri.of(c.text(from, to));
        };
    }
    /** Whether the answers are the same, or the rows. */
    @Override
    public boolean equals(Object other) {
        return super.equals(other) && Objects.equals(answer, other instanceof QueryResult r ? r.answer : null);
    }
    @Override
    public int hashCode() {
        return answer == null ? super.hashCode() : answer.hashCode();
    }
    /** The answer, or the size and names. */
    @Override
    public String toString() {
        return answer != null ? answer.toString() : size + " rows, " + String.join(", ", names);
    }
}
