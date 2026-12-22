// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.lang.foreign.MemorySegment;
import java.util.AbstractList;
import java.util.ArrayList;
import java.util.EnumSet;
import java.util.HashMap;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;

import static java.lang.foreign.ValueLayout.*;

/** The changes of one commit, undo or redo, or the net effect since a checkpoint: a read-only list. */
public final class Changes extends AbstractList<Change> {
    private final Dataset dataset;
    private final List<Change> all;
    /**
     * Classes that each object had around these changes: a file can know an object only roughly, and an object can be
     * deleted and created again with another class. Not the class it has now, which it can have got later.
     */
    private final Map<CimObject, Set<ClassInfo>> classes;
    /** Whether each created or deleted object was there before, and is after. */
    private final Map<CimObject, Existence> existence;

    private record Existence(boolean before, boolean after) {}

    private Changes(Dataset dataset, List<Change> all, Map<CimObject, Set<ClassInfo>> classes,
            Map<CimObject, Existence> existence) {
        this.dataset = dataset;
        this.all = all;
        this.classes = classes;
        this.existence = existence;
    }
    static Changes none(Dataset dataset) {
        return new Changes(dataset, List.of(), Map.of(), Map.of());
    }

    private record Row(int kind, int object, int property, int file, int type, boolean alone,
            int objectClass, int targetClass,
            List<Values.Raw> before, List<Values.Raw> after) {}

    /** Copies every row first: resolving objects and properties calls C, which frees the array. */
    static Changes read(Dataset ds, MemorySegment pointer, long n) {
        var rows = Native.structs(pointer, n, Native.CHANGE, c -> new Row(c.get(JAVA_INT, 0), c.get(JAVA_INT, 4),
                c.get(JAVA_INT, 8), c.get(JAVA_INT, 12), c.get(JAVA_INT, 16), c.get(JAVA_BOOLEAN, 20),
                c.get(JAVA_INT, 24), c.get(JAVA_INT, 28),
                Native.structsAt(c, 32, Native.VALUE.byteSize(), Values::raw),
                Native.structsAt(c, 48, Native.VALUE.byteSize(), Values::raw)));
        var kinds = Change.Kind.values();
        var all = new ArrayList<Change>(rows.size());
        var classes = new HashMap<CimObject, Set<ClassInfo>>();
        var existence = new LinkedHashMap<CimObject, Existence>();
        for (var r : rows) {
            var object = r.object() == Native.NONE ? null : ds.object(r.object());
            var property = r.property() == Native.NONE ? null : ds.profiles().property(r.property());
            add(classes, object, r.type());
            add(classes, object, r.objectClass());
            var kind = kinds[r.kind()];
            if (kind == Change.Kind.CREATE || kind == Change.Kind.DELETE) {
                boolean before = kind == Change.Kind.DELETE || !r.alone();
                boolean after = kind == Change.Kind.CREATE || !r.alone();
                existence.merge(object, new Existence(before, after), (a, b) -> new Existence(a.before(), b.after()));
            }
            var change = new Change(kind, object, property, ds.instance(r.file()), value(ds, r.before()), value(ds, r.after()));
            add(classes, target(change), r.targetClass());
            all.add(change);
        }
        return new Changes(ds, all, classes, existence);
    }

    private static void add(Map<CimObject, Set<ClassInfo>> classes, CimObject o, int classId) {
        if (classId == Native.NONE) return;
        classes.computeIfAbsent(o, _ -> new HashSet<>()).add(o.dataset().profiles().classInfo(classId));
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

    private List<CimObject> existing(boolean before, boolean after) {
        var wanted = new Existence(before, after);
        return existence.entrySet().stream().filter(e -> e.getValue().equals(wanted)).map(Map.Entry::getKey).toList();
    }
    /**
     * Objects created: no file described them before. A file that only adds to an object does not create it, although
     * its change is of kind {@link Change.Kind#CREATE}.
     */
    public CimObjects<CimObject> created() {
        return CimObjects.of(dataset, CimObjects.idsOf(existing(false, true)));
    }
    /** IRIs of the deleted objects: no file describes them after. */
    public List<String> deleted() {
        return existing(true, false).stream().map(CimObject::iri).toList();
    }
    /** Objects with a value or a link that changed. */
    public CimObjects<CimObject> changed() {
        var kinds = EnumSet.of(Change.Kind.SET, Change.Kind.LINK, Change.Kind.UNLINK);
        var objects = all.stream().filter(c -> kinds.contains(c.kind())).map(Change::object).distinct().toList();
        return CimObjects.of(dataset, CimObjects.idsOf(objects));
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
        return o != null && classes.getOrDefault(o, Set.of()).stream().anyMatch(x -> x.isA(c));
    }
}
