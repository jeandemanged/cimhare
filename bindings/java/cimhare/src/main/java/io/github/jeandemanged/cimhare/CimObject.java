// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.lang.foreign.Arena;
import java.lang.foreign.MemorySegment;
import java.lang.invoke.MethodHandle;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.LinkedHashMap;
import java.util.Collections;
import java.util.function.Function;

import static java.lang.foreign.ValueLayout.*;

/**
 * An object of a dataset. Light: it only knows its dataset, and caches nothing. Generated classes
 * extend it.
 */
public class CimObject {
    private final Dataset dataset;
    private final int id;

    CimObject(Dataset dataset, int id) {
        this.dataset = dataset;
        this.id = id;
    }
    /** The same object, as a generated class. */
    protected CimObject(CimObject other) {
        this(other.dataset, other.id);
    }

    /** The dataset. */
    public final Dataset dataset() {
        return dataset;
    }
    final int id() {
        return id;
    }

    private MemorySegment describe(Arena arena) {
        var out = arena.allocate(Native.OBJECT_INFO);
        Native.invoke(Native.object_describe, dataset.pointer(), id, out);
        return out;
    }
    /** IRI, or {@code _id} as written in the file. */
    public final String iri() {
        try (var arena = Arena.ofConfined()) {
            return Native.textAt(describe(arena), 0);
        }
    }
    /**
     * The CIM mRID: the {@code IdentifiedObject.mRID} value if a file gives one, otherwise the identifier
     * without {@code urn:uuid:} and a leading {@code _}. CGMES 2.4.15 files usually carry the mRID only in
     * {@code rdf:ID}, as {@code _} and the mRID.
     */
    public final String mrid() {
        try (var arena = Arena.ofConfined()) {
            return Native.textAt(describe(arena), 24);
        }
    }
    /** Id of its most specific class; -1 if unresolved. */
    final int classId() {
        try (var arena = Arena.ofConfined()) {
            return describe(arena).get(JAVA_INT, 16);
        }
    }
    /** Its most specific class; null if unresolved. */
    public final ClassInfo classInfo() {
        int c = classId();
        return c == Native.NONE ? null : dataset.profiles().classInfo(c);
    }
    /** Local name of its class; null if unresolved. */
    public final String className() {
        var c = classInfo();
        return c == null ? null : c.name();
    }
    /** Whether its class is this one or a subclass of it; false if unresolved. Takes a local name or an IRI. */
    public final boolean isA(String className) {
        return isA(dataset.profiles().classInfo(className));
    }
    /** Whether its class is this one or a subclass of it; false if unresolved. */
    public final boolean isA(ClassInfo c) {
        var own = classInfo();
        return own != null && own.isA(c);
    }
    /** Whether a file describes it with a class. */
    public final boolean isResolved() {
        try (var arena = Arena.ofConfined()) {
            return describe(arena).get(JAVA_BOOLEAN, 20);
        }
    }

    /** A property of its class by short name ({@code r}), local name or IRI. */
    public final PropertyInfo property(String name) {
        int c = classId();
        if (c == Native.NONE) {
            var open = dataset.openEdit();
            if (open != null) c = open.classOfCreated(this);
        }
        if (c == Native.NONE) throw new java.util.NoSuchElementException(iri() + " has no class: give a PropertyInfo");
        return dataset.profiles().property(c, name);
    }

    /** The value: Double, Long, Boolean, String, {@link LangString}, {@link Literal}, {@link CimObject}, {@link Compound}, {@link Invalid}; null if none. */
    public final Object get(PropertyInfo p) {
        try (var arena = Arena.ofConfined()) {
            var v = arena.allocate(Native.VALUE);
            Native.invoke(Native.get, dataset.pointer(), id, p.id(), v);
            return Values.value(dataset, Values.raw(v));
        }
    }
    /** The value of a property by name. */
    public final Object get(String name) {
        return get(property(name));
    }
    /** Whether a file gives a value or a target. */
    public final boolean has(PropertyInfo p) {
        if (p.isAssociation() && p.isMany()) return !targets(p).isEmpty();
        var h = switch (p.valueType()) {
            case FLOAT -> Native.get_float;
            case INTEGER -> Native.get_integer;
            case BOOLEAN -> Native.get_boolean;
            case OBJECT -> Native.get_object;
            default -> null;
        };
        return h == null ? get(p) != null : typed(h, p).present.get(JAVA_BOOLEAN, 0);
    }
    /** Whether a file gives a value or a target. */
    public final boolean has(String name) {
        return has(property(name));
    }

    private static final class Scratch {
        final MemorySegment value, present;

        Scratch() {
            var s = Arena.ofAuto().allocate(16, 8);
            value = s.asSlice(0, 8);
            present = s.asSlice(8, 1);
        }
    }
    private static final ThreadLocal<Scratch> SCRATCH = ThreadLocal.withInitial(Scratch::new);

    private Scratch typed(MethodHandle h, PropertyInfo p) {
        var s = SCRATCH.get();
        int status;
        try {
            status = (int) h.invokeExact(dataset.pointer(), id, p.id(), s.value, s.present);
        } catch (Throwable t) {
            throw new CimhareException(t.toString());
        }
        Native.check(status);
        return s;
    }
    /** A Float attribute, without boxing; {@code absent} if no file gives one. NaN is a value. */
    public final double getDouble(PropertyInfo p, double absent) {
        var s = typed(Native.get_float, p);
        return s.present.get(JAVA_BOOLEAN, 0) ? s.value.get(JAVA_DOUBLE, 0) : absent;
    }
    /** An Integer attribute; {@code absent} if no file gives one. */
    public final long getLong(PropertyInfo p, long absent) {
        var s = typed(Native.get_integer, p);
        return s.present.get(JAVA_BOOLEAN, 0) ? s.value.get(JAVA_LONG, 0) : absent;
    }
    /** A Boolean attribute; {@code absent} if no file gives one. */
    public final boolean getBoolean(PropertyInfo p, boolean absent) {
        var s = typed(Native.get_boolean, p);
        return s.present.get(JAVA_BOOLEAN, 0) ? s.value.get(JAVA_BOOLEAN, 0) : absent;
    }
    /** A Float attribute by name. */
    public final double getDouble(String name, double absent) {
        return getDouble(property(name), absent);
    }
    /** An Integer attribute by name. */
    public final long getLong(String name, long absent) {
        return getLong(property(name), absent);
    }
    /** A Boolean attribute by name. */
    public final boolean getBoolean(String name, boolean absent) {
        return getBoolean(property(name), absent);
    }
    /** The target of an association end with one target; null if none. */
    public final CimObject target(PropertyInfo p) {
        var s = typed(Native.get_object, p);
        return s.present.get(JAVA_BOOLEAN, 0) ? dataset.object(s.value.get(JAVA_INT, 0)) : null;
    }
    /** The target by name. */
    public final CimObject target(String name) {
        return target(property(name));
    }
    /** All targets of an association, in either direction, each once. */
    public final CimObjects<CimObject> targets(PropertyInfo p) {
        return CimObjects.of(dataset, targetIds(p));
    }
    private int[] targetIds(PropertyInfo p) {
        try (var arena = Arena.ofConfined()) {
            var out = arena.allocate(Native.IDS);
            Native.invoke(Native.targets, dataset.pointer(), id, p.id(), out);
            return Native.ids(out);
        }
    }
    /** All targets by name. */
    public final CimObjects<CimObject> targets(String name) {
        return targets(property(name));
    }
    /** For generated code: the target as a generated class. */
    protected final <T extends CimObject> T target(PropertyInfo p, Class<T> type, Function<CimObject, T> make) {
        return CimObjects.as(target(p), type, make);
    }
    /** For generated code: the targets as a generated class. */
    protected final <T extends CimObject> CimObjects<T> targets(PropertyInfo p, Class<T> type, Function<CimObject, T> make) {
        return new CimObjects<>(dataset, targetIds(p), type, make);
    }

    /**
     * Sets a value, or links to a CimObject; null removes. Part of the open {@link Dataset#edit edit} of this thread, or
     * a commit of its own.
     */
    public final void set(PropertyInfo p, Object value) {
        dataset.change(e -> e.set(this, p, value));
    }
    /** Sets by name. */
    public final void set(String name, Object value) {
        set(property(name), value);
    }
    /**
     * Sets a value in a given file, where {@link #set(PropertyInfo, Object)} cannot choose one. The file does not have to
     * describe the object yet. Null removes the value of an attribute from this file only.
     */
    public final void set(PropertyInfo p, Object value, Instance file) {
        dataset.change(e -> e.set(this, p, value, file));
    }
    /** Sets by name in a given file. */
    public final void set(String name, Object value, Instance file) {
        set(property(name), value, file);
    }
    /** Sets a Float attribute. */
    public final void setDouble(PropertyInfo p, double value) {
        dataset.change(e -> e.setDouble(this, p, value));
    }
    /** Removes the value, or all links. */
    public final void unset(PropertyInfo p) {
        set(p, null);
    }
    /** Removes by name. */
    public final void unset(String name) {
        set(property(name), null);
    }

    /** The files that describe the object, in load order. */
    public final List<Instance> instances() {
        try (var arena = Arena.ofConfined()) {
            var out = arena.allocate(Native.IDS);
            Native.invoke(Native.object_instances, dataset.pointer(), id, out);
            return Arrays.stream(Native.ids(out)).mapToObj(dataset::instance).toList();
        }
    }
    /**
     * Every value of an attribute, or target of an association in either direction, with the file that gives it;
     * {@link #get} gives the first. Also those that a file has too many of, such as a second {@code TieFlow.Terminal}.
     */
    public final List<Given> getAll(PropertyInfo p) {
        int[] files;
        List<Values.Raw> values;
        try (var arena = Arena.ofConfined()) {
            var from = arena.allocate(Native.IDS);
            var out = arena.allocate(ADDRESS);
            Native.invoke(Native.get_all, dataset.pointer(), id, p.id(), from, out);
            // copy everything before the next call frees it
            files = Native.ids(from);
            values = Native.structs(out.get(ADDRESS, 0), files.length, Native.VALUE.byteSize(), Values::raw);
        }
        var all = new ArrayList<Given>(files.length);
        for (int i = 0; i < files.length; i++)
            all.add(new Given(dataset.instance(files[i]), Values.value(dataset, values.get(i))));
        return List.copyOf(all);
    }
    /** The same by name. */
    public final List<Given> getAll(String name) {
        return getAll(property(name));
    }
    /**
     * Everything the files say, in one call: values as {@link #get} gives them, by short name, associations as the files
     * write them, and what the profiles do not declare, by IRI. Several different values give a list, and so does an
     * association that allows several targets.
     */
    public final Map<String, Object> toMap() {
        record Part(String name, int property, Values.Raw value) {}
        List<Part> parts;
        try (var arena = Arena.ofConfined()) {
            var out = arena.allocate(16, 8);
            Native.invoke(Native.object_values, dataset.pointer(), id, out, out.asSlice(8, 8));
            parts = Native.structsAt(out, 0, Native.PART, p -> new Part(Native.textAt(p, 0), p.get(JAVA_INT, 16),
                    Values.raw(p.asSlice(24, Native.VALUE.byteSize()))));
        }
        var all = new LinkedHashMap<String, Object>();
        for (var p : parts) {
            var property = p.property() == Native.NONE ? null : dataset.profiles().property(p.property());
            Values.put(all, p.name(), Values.value(dataset, p.value()),
                    property != null && property.isAssociation() && property.isMany());
        }
        return Collections.unmodifiableMap(all);
    }
    /** Every reference to this object from another, as the files write them. */
    public final List<Link> referrers() {
        int[] properties, objects;
        try (var arena = Arena.ofConfined()) {
            var by = arena.allocate(Native.IDS);
            var from = arena.allocate(Native.IDS);
            Native.invoke(Native.referrers, dataset.pointer(), id, by, from);
            properties = Native.ids(by);
            objects = Native.ids(from);
        }
        var all = new ArrayList<Link>(objects.length);
        for (int i = 0; i < objects.length; i++)
            all.add(new Link(dataset.object(objects[i]), dataset.profiles().property(properties[i]), this));
        return List.copyOf(all);
    }

    /** For generated code: adds targets to an association with several. */
    protected final void link(PropertyInfo p, CimObject... targets) {
        // null would remove all links
        for (var t : targets) Objects.requireNonNull(t, "target");
        dataset.change(e -> e.together(() -> {
            for (var t : targets) e.set(this, p, t);
            return e;
        }));
    }
    /** For generated code: removes targets of an association. */
    protected final void unlink(PropertyInfo p, CimObject... targets) {
        for (var t : targets) Objects.requireNonNull(t, "target");
        dataset.change(e -> e.together(() -> {
            for (var t : targets) e.unlink(this, p, t);
            return e;
        }));
    }

    @Override
    public final boolean equals(Object o) {
        return o instanceof CimObject c && c.id == id && c.dataset.equals(dataset);
    }
    @Override
    public final int hashCode() {
        return id;
    }
    @Override
    public String toString() {
        String c = className();
        return "<" + (c == null ? "?" : c) + " " + iri() + ">";
    }

    /**
     * A value with parts, such as an address. For many objects, {@code columns("mainAddress/streetDetail/name")} is faster.
     *
     * @param classInfo its class; null if unknown
     * @param values the parts that the file gives, by short name; those the profiles do not declare by IRI
     */
    public record Compound(ClassInfo classInfo, Map<String, Object> values) {
        /** Makes the map read-only. */
        public Compound {
            values = Collections.unmodifiableMap(values);
        }
        /** Name of its class, such as {@code StreetAddress}; null if unknown. */
        public String className() {
            return classInfo == null ? null : classInfo.name();
        }
        /** A part: a value as {@link CimObject#get} gives it; null if the file does not give it. Takes any form of the name. */
        public Object get(String name) {
            var v = values.get(name);
            return v != null || classInfo == null ? v : values.get(classInfo.property(name).name());
        }
    }
    /**
     * Text that is not valid for the type of the attribute.
     *
     * @param text as in the file
     */
    public record Invalid(String text) {}
    /**
     * A value and the file that gives it.
     *
     * @param file the file
     * @param value the value, as {@link CimObject#get} gives it
     */
    public record Given(Instance file, Object value) {}
}
