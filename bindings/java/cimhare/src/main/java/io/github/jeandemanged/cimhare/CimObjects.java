// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.lang.foreign.Arena;
import java.util.AbstractList;
import java.util.Arrays;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.RandomAccess;
import java.util.function.Function;

import static java.lang.foreign.ValueLayout.*;

/**
 * Objects of a dataset, in order: a read-only list that also reads and follows them all at once. The list does not
 * change with the dataset. An object that is not of the element class, such as one no file describes, is seen as one
 * anyway: the profiles say what it should be.
 *
 * @param <T> class of the elements: {@link CimObject}, or a generated class
 */
public final class CimObjects<T extends CimObject> extends AbstractList<T> implements RandomAccess {
    private final Dataset dataset;
    private final int[] ids;
    private final Class<T> type;
    private final Function<CimObject, T> make;

    CimObjects(Dataset dataset, int[] ids, Class<T> type, Function<CimObject, T> make) {
        this.dataset = dataset;
        this.ids = ids;
        this.type = type;
        this.make = make;
    }
    static CimObjects<CimObject> of(Dataset dataset, int[] ids) {
        return new CimObjects<>(dataset, ids, CimObject.class, o -> o);
    }
    static int[] idsOf(List<? extends CimObject> objects) {
        if (objects instanceof CimObjects<?> o) return o.ids;
        return objects.stream().mapToInt(CimObject::id).toArray();
    }
    /** As a generated class: the object itself if it is one. */
    static <T extends CimObject> T as(CimObject o, Class<T> type, Function<CimObject, T> make) {
        if (o == null) return null;
        return type.isInstance(o) ? type.cast(o) : make.apply(o);
    }

    /** The dataset. */
    public Dataset dataset() {
        return dataset;
    }
    @Override
    public int size() {
        return ids.length;
    }
    @Override
    public T get(int index) {
        return as(dataset.object(ids[index]), type, make);
    }

    /** Targets of an association end, or a path of them ({@code Terminals/ConnectivityNode}), each once, in order. */
    public CimObjects<CimObject> follow(String path) {
        var current = ids;
        for (String step : path.split("/")) {
            current = followOne(current, step);
        }
        return of(dataset, current);
    }
    /**
     * The links of an association from the objects of a list.
     *
     * @param sources position in this list of the object each link starts from, ascending
     * @param targets the target of each link
     */
    public record Pairs(int[] sources, CimObjects<CimObject> targets) {}
    /** Like {@link #follow} for one association, with one entry per link, and the object it starts from. */
    public Pairs followPairs(String property) {
        try (var arena = Arena.ofConfined()) {
            var sources = arena.allocate(Native.IDS);
            var targets = arena.allocate(Native.IDS);
            Native.invoke(Native.follow, dataset.pointer(), Native.ints(arena, ids), (long) ids.length,
                    Native.str(arena, property), sources, targets);
            return new Pairs(Native.ids(sources), of(dataset, Native.ids(targets)));
        }
    }
    private int[] followOne(int[] from, String property) {
        try (var arena = Arena.ofConfined()) {
            var sources = arena.allocate(Native.IDS);
            var targets = arena.allocate(Native.IDS);
            Native.invoke(Native.follow, dataset.pointer(), Native.ints(arena, from), (long) from.length,
                    Native.str(arena, property), sources, targets);
            var seen = new LinkedHashSet<Integer>();
            for (int t : Native.ids(targets)) seen.add(t);
            return seen.stream().mapToInt(Integer::intValue).toArray();
        }
    }

    /**
     * Sets an attribute of all the objects to one value, in one call. Part of the open {@link Dataset#edit edit} of this
     * thread, or one commit.
     */
    public void set(String property, Object value) {
        if (value == null) throw new IllegalArgumentException("cimhare: use CimObject.unset to remove a value");
        setMany(property, List.of(value));
    }
    /** Sets an attribute of the objects, one value each; null or NaN leaves an object as it is. */
    public void setEach(String property, List<?> values) {
        checkSize(values.size());
        setMany(property, values.stream().map(v -> v instanceof Double d && d.isNaN() || v instanceof Float f && f.isNaN()
                ? null : v).toList());
    }
    /** Sets a Float attribute of the objects, one value each; NaN leaves an object as it is. */
    public void setEach(String property, double[] values) {
        checkSize(values.length);
        try (var arena = Arena.ofConfined()) {
            var numbers = arena.allocateFrom(JAVA_DOUBLE, values);
            dataset.change(e -> {
                Native.invoke(Native.edit_set_numbers, e.pointer(), Native.ints(arena, ids), numbers, (long) ids.length,
                        Native.str(arena, property));
                return e;
            });
        }
    }
    private void checkSize(int n) {
        if (n != ids.length) throw new IllegalArgumentException("cimhare: " + n + " values for " + ids.length + " objects");
    }
    private void setMany(String property, List<?> values) {
        try (var arena = Arena.ofConfined()) {
            long size = Native.VALUE.byteSize();
            var all = arena.allocate(Native.VALUE, Math.max(values.size(), 1));
            long at = 0;
            for (var v : values) {
                all.asSlice(at, size).copyFrom(Values.write(arena, v));
                at += size;
            }
            dataset.change(e -> {
                Native.invoke(Native.edit_set_many, e.pointer(), Native.ints(arena, ids), (long) ids.length,
                        Native.str(arena, property), all, (long) values.size());
                return e;
            });
        }
    }

    /** Values of the objects as columns: one per path, such as {@code r} or {@code BaseVoltage/nominalVoltage}. */
    public Table columns(String... paths) {
        return table(paths, paths);
    }
    /** Values of the objects as columns: one per property, under its {@link PropertyInfo#name}. */
    public Table columns(PropertyInfo... properties) {
        return table(Arrays.stream(properties).map(PropertyInfo::iri).toArray(String[]::new),
                Arrays.stream(properties).map(PropertyInfo::name).toArray(String[]::new));
    }
    private Table table(String[] paths, String[] names) {
        try (var arena = Arena.ofConfined()) {
            var out = arena.allocate(ADDRESS);
            Native.invoke(Native.table_new, dataset.pointer(), Native.ints(arena, ids), (long) ids.length,
                    Native.strs(arena, paths), (long) paths.length, out);
            return new Table(this, out.get(ADDRESS, 0), names);
        }
    }
}
