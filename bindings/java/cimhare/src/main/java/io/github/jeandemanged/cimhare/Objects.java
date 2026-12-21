// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.lang.foreign.Arena;
import java.util.AbstractList;
import java.util.Arrays;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.RandomAccess;
import java.util.function.IntConsumer;

import static java.lang.foreign.ValueLayout.*;

/** Objects of a dataset, in order. A list of ids: {@link #get} makes one small handle each time. */
public class Objects extends AbstractList<CimObject> implements RandomAccess {
    private final Dataset dataset;
    private final int[] ids;

    Objects(Dataset dataset, int[] ids) {
        this.dataset = dataset;
        this.ids = ids;
    }
    /** The same objects, for generated collections. */
    protected Objects(Objects other) {
        this(other.dataset, other.ids);
    }

    static int[] idsOf(List<? extends CimObject> objects) {
        if (objects instanceof Objects o) return o.ids;
        return objects.stream().mapToInt(CimObject::id).toArray();
    }

    /** The dataset. */
    public final Dataset dataset() {
        return dataset;
    }
    @Override
    public final int size() {
        return ids.length;
    }
    @Override
    public CimObject get(int index) {
        return dataset.object(ids[index]);
    }
    /** The ids, copied. */
    public final int[] ids() {
        return ids.clone();
    }
    /** Calls the consumer with each id: no allocation. */
    public final void forEachId(IntConsumer consumer) {
        for (int id : ids) consumer.accept(id);
    }

    /** Targets of an association end, or a path of them ({@code Terminals/ConnectivityNode}), each once, in order. */
    public final Objects follow(String path) {
        var current = ids;
        for (String step : path.split("/")) {
            current = followOne(current, step);
        }
        return new Objects(dataset, current);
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
    public final Table columns(String... paths) {
        try (var arena = Arena.ofConfined()) {
            var out = arena.allocate(ADDRESS);
            Native.invoke(Native.table_new, dataset.pointer(), Native.ints(arena, ids), (long) ids.length,
                    Native.strs(arena, paths), (long) paths.length, out);
            return new Table(dataset, out.get(ADDRESS, 0), paths);
        }
    }
    /** Columns of properties. */
    public final Table columns(PropertyInfo... properties) {
        return columns(Arrays.stream(properties).map(PropertyInfo::iri).toArray(String[]::new));
    }
}
