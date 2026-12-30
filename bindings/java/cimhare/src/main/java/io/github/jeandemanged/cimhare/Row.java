// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.stream.IntStream;

/**
 * One row of a {@link QueryResult}. A value is a {@link CimObject}, {@code Double}, {@code Long}, {@code Boolean},
 * {@code String}, {@link LangString}, {@link Literal} for a value of an enumeration, or {@link Iri} for anything else with
 * one. It is null if the variable has no value. Rows are equal if their names and values are.
 */
public final class Row {
    private final QueryResult result;
    private final int index;

    Row(QueryResult result, int index) {
        this.result = result;
        this.index = index;
    }

    /** Names of the variables, without {@code ?}. */
    public List<String> names() {
        return result.names();
    }
    /** A value; null for none. */
    public Object get(String name) {
        return result.value(index, result.column(name));
    }
    /** A value by position; null for none. */
    public Object get(int column) {
        return result.value(index, java.util.Objects.checkIndex(column, names().size()));
    }
    /** Whether the variable has a value. */
    public boolean has(String name) {
        return get(name) != null;
    }
    /** An object, of its generated class if the dataset is typed; null for none. */
    public CimObject object(String name) {
        return as(name, CimObject.class);
    }
    /** A number, also an integer; {@code absent} for none. */
    public double getDouble(String name, double absent) {
        var v = as(name, Number.class);
        return v == null ? absent : v.doubleValue();
    }
    /** An integer; {@code absent} for none. */
    public long getLong(String name, long absent) {
        var v = as(name, Long.class);
        return v == null ? absent : v;
    }
    /** A Boolean; {@code absent} for none. */
    public boolean getBoolean(String name, boolean absent) {
        var v = as(name, Boolean.class);
        return v == null ? absent : v;
    }
    /** Any value as text: an IRI, the text without its language, the local name of an enumeration value; null for none. */
    public String getString(String name) {
        var v = get(name);
        return switch (v) {
            case null -> null;
            case CimObject o -> o.iri();
            case Literal l -> l.literal();
            default -> v.toString();
        };
    }
    /** The values by name, also those that are null. */
    public Map<String, Object> toMap() {
        var all = new LinkedHashMap<String, Object>();
        IntStream.range(0, names().size()).forEach(i -> all.put(names().get(i), get(i)));
        return all;
    }
    private <T> T as(String name, Class<T> type) {
        var v = get(name);
        if (v == null || type.isInstance(v)) return type.cast(v);
        throw new ClassCastException("?" + name + " is " + v + ", a " + v.getClass().getSimpleName());
    }
    @Override
    public boolean equals(Object other) {
        return other instanceof Row r && names().equals(r.names()) && toMap().equals(r.toMap());
    }
    @Override
    public int hashCode() {
        return toMap().hashCode();
    }
    /** The values by name. */
    @Override
    public String toString() {
        return toMap().toString();
    }
}
