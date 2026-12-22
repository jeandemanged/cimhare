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

import static java.lang.foreign.ValueLayout.ADDRESS;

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
            return new Table(dataset, out.get(ADDRESS, 0), names, ids.length);
        }
    }
}
