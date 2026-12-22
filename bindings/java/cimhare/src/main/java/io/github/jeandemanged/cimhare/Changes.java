// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.lang.foreign.MemorySegment;
import java.util.AbstractList;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.function.Predicate;

import static java.lang.foreign.ValueLayout.*;

/** The changes of one commit, undo or redo, or the net effect since a checkpoint: a read-only list. */
public final class Changes extends AbstractList<Change> {
    private final Dataset dataset;
    private final List<Change> all;
    /** Classes of the created and deleted objects, as the latter no longer have one. */
    private final Map<CimObject, ClassInfo> classes;

    private Changes(Dataset dataset, List<Change> all, Map<CimObject, ClassInfo> classes) {
        this.dataset = dataset;
        this.all = all;
        this.classes = classes;
    }
    static Changes none(Dataset dataset) {
        return new Changes(dataset, List.of(), Map.of());
    }

    private record Row(int kind, int object, int property, int file, int type, List<Values.Raw> before,
            List<Values.Raw> after) {}

    /** Copies every row first: resolving objects and properties calls C, which frees the array. */
    static Changes read(Dataset ds, MemorySegment pointer, long n) {
        var rows = Native.structs(pointer, n, Native.CHANGE, c -> new Row(c.get(JAVA_INT, 0), c.get(JAVA_INT, 4),
                c.get(JAVA_INT, 8), c.get(JAVA_INT, 12), c.get(JAVA_INT, 16),
                Native.structsAt(c, 24, Native.VALUE.byteSize(), Values::raw),
                Native.structsAt(c, 40, Native.VALUE.byteSize(), Values::raw)));
        var kinds = Change.Kind.values();
        var all = new ArrayList<Change>(rows.size());
        var classes = new HashMap<CimObject, ClassInfo>();
        for (var r : rows) {
            var object = r.object() == Native.NONE ? null : ds.object(r.object());
            var property = r.property() == Native.NONE ? null : ds.profiles().property(r.property());
            if (r.type() != Native.NONE) classes.put(object, ds.profiles().classInfo(r.type()));
            all.add(new Change(kinds[r.kind()], object, property, ds.instance(r.file()), value(ds, r.before()), value(ds, r.after())));
        }
        return new Changes(ds, all, classes);
    }

    /** Null for none, the value for one, a list for several. */
    private static Object value(Dataset ds, List<Values.Raw> all) {
        return switch (all.size()) {
            case 0 -> null;
            case 1 -> Values.value(ds, all.get(0));
            default -> all.stream().map(v -> Values.value(ds, v)).toList();
        };
    }

    @Override
    public Change get(int index) {
        return all.get(index);
    }
    @Override
    public int size() {
        return all.size();
    }

    private List<CimObject> objects(Predicate<Change.Kind> kinds) {
        return all.stream().filter(c -> kinds.test(c.kind())).map(Change::object).distinct().toList();
    }
    private CimObjects<CimObject> list(Predicate<Change.Kind> kinds) {
        return CimObjects.of(dataset, CimObjects.idsOf(objects(kinds)));
    }
    /** Objects created. */
    public CimObjects<CimObject> created() {
        return list(k -> k == Change.Kind.CREATE);
    }
    /** IRIs of the deleted objects. */
    public List<String> deleted() {
        return objects(k -> k == Change.Kind.DELETE).stream().map(CimObject::iri).toList();
    }
    /** Objects with a value or a link that changed. */
    public CimObjects<CimObject> changed() {
        return list(k -> k == Change.Kind.SET || k == Change.Kind.LINK || k == Change.Kind.UNLINK);
    }
    /**
     * Whether a change is about objects of the class or its subclasses. A link is about the objects at both ends.
     *
     * @param className local name or IRI
     */
    public boolean touches(String className) {
        var c = dataset.profiles().classInfo(className);
        return all.stream().anyMatch(x -> is(x.object(), c) || is(target(x), c));
    }
    /**
     * Whether a change is about a property of objects of the class or its subclasses. A link is about both its ends, so
     * {@code touches("ACLineSegment", "Terminals")} sees terminals linked to a line.
     */
    public boolean touches(String className, String property) {
        var c = dataset.profiles().classInfo(className);
        var p = c.property(property);
        return all.stream().anyMatch(x -> p.equals(x.property()) && is(x.object(), c)
                || target(x) != null && p.equals(x.property().inverse()) && is(target(x), c));
    }
    private static CimObject target(Change c) {
        return switch (c.kind()) {
            case LINK -> (CimObject) c.after();
            case UNLINK -> (CimObject) c.before();
            default -> null;
        };
    }
    private boolean is(CimObject o, ClassInfo c) {
        if (o == null) return false;
        var own = classes.get(o);
        if (own == null) own = o.classInfo();
        return own != null && own.isA(c);
    }
}
