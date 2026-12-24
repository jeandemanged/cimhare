// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.lang.foreign.Arena;
import java.lang.foreign.MemorySegment;
import java.lang.invoke.MethodHandle;
import java.lang.ref.Reference;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.function.Supplier;

import static java.lang.foreign.ValueLayout.*;

/**
 * Changes committed together by {@link #commit}. Closing before the commit drops them:
 *
 * <pre>{@code try (var e = ds.edit("Raise r")) { line.setR(2.0); e.commit(); }}</pre>
 *
 * Changes that the thread makes through objects and the dataset meanwhile are part of it.
 */
public final class Edit implements AutoCloseable {
    private final Dataset dataset;
    private final Handle handle;
    private final Map<Integer, Integer> created = new HashMap<>();

    Edit(Dataset dataset, MemorySegment pointer) {
        this.dataset = dataset;
        this.handle = Handle.of(this, pointer, Native.edit_free);
    }
    MemorySegment pointer() {
        return handle.get();
    }
    boolean isOpen() {
        return handle.isOpen();
    }

    /** A call that a deletion can make fail. */
    private void refusable(MethodHandle h, Object... args) {
        int status = Native.call(h, args);
        if (status == Native.EDIT) {
            String message = Native.lastError(); // before the next call
            try (var arena = Arena.ofConfined()) {
                var out = arena.allocate(16, 8);
                Native.invoke(Native.refused_by, dataset.pointer(), out, out.asSlice(8, 8));
                var by = Native.structsAt(out, 0, Native.LINK, l -> l.toArray(JAVA_INT));
                throw by.isEmpty() ? new EditException(message) : new DeleteRefusedException(message, dataset.links(by));
            }
        }
        Native.check(status);
    }

    /** The number of an object, which must be of this dataset: the numbers of another one mean other objects. */
    private int id(CimObject o) {
        if (!o.dataset().equals(dataset)) throw new IllegalArgumentException("cimhare: " + o + " is of another dataset");
        return o.id();
    }
    private int id(Instance file) {
        if (file == null) return Native.NONE;
        if (!file.dataset().equals(dataset)) throw new IllegalArgumentException("cimhare: " + file + " is of another dataset");
        return file.id();
    }
    /** Makes several changes, or none if one of them fails. */
    <R> R together(Supplier<R> changes) {
        long mark;
        try (var arena = Arena.ofConfined()) {
            var out = arena.allocate(JAVA_LONG);
            Native.invoke(Native.edit_mark, pointer(), out);
            mark = out.get(JAVA_LONG, 0);
        }
        try {
            return changes.get();
        } catch (RuntimeException | Error e) {
            Native.invoke(Native.edit_rollback, pointer(), mark);
            throw e;
        } finally {
            Reference.reachabilityFence(this); // the cleaner must not free a forgotten edit during a call
        }
    }

    int classOfCreated(CimObject o) {
        return created.getOrDefault(o.id(), Native.NONE);
    }
    /** A property of the object's class, also for objects created in this edit. */
    private PropertyInfo property(CimObject o, String name) {
        int c = classOfCreated(o);
        return c != Native.NONE ? dataset.profiles().property(c, name) : o.property(name);
    }

    private MemorySegment write(Arena arena, Object value) {
        if (value instanceof CimObject target) id(target);
        return Values.write(arena, value);
    }

    /** Sets a value, or links to a {@link CimObject} (added where several targets are allowed); null removes. */
    public Edit set(CimObject object, PropertyInfo p, Object value) {
        try (var arena = Arena.ofConfined()) {
            Native.invoke(Native.edit_set, pointer(), id(object), p.id(), write(arena, value), Native.NONE);
        }
        return this;
    }
    /** Sets a value in one file; null removes the value of an attribute from that file only. */
    public Edit set(CimObject object, PropertyInfo p, Object value, Instance file) {
        try (var arena = Arena.ofConfined()) {
            Native.invoke(Native.edit_set, pointer(), id(object), p.id(), write(arena, value),
                    id(Objects.requireNonNull(file, "file")));
        }
        return this;
    }
    /** Sets by name. */
    public Edit set(CimObject object, String name, Object value) {
        return set(object, property(object, name), value);
    }
    /** Sets a Float attribute, without boxing. */
    public Edit setDouble(CimObject object, PropertyInfo p, double value) {
        int status;
        try {
            status = (int) Native.edit_set_float.invokeExact(pointer(), id(object), p.id(), value);
        } catch (Throwable t) {
            throw new CimhareException(t.toString());
        }
        Native.check(status);
        return this;
    }
    /** Sets an Integer attribute. */
    public Edit setLong(CimObject object, PropertyInfo p, long value) {
        Native.invoke(Native.edit_set_integer, pointer(), id(object), p.id(), value);
        return this;
    }
    /** Sets a Boolean attribute. */
    public Edit setBoolean(CimObject object, PropertyInfo p, boolean value) {
        Native.invoke(Native.edit_set_boolean, pointer(), id(object), p.id(), value);
        return this;
    }
    /** Removes the value, or all links. */
    public Edit unset(CimObject object, PropertyInfo p) {
        return set(object, p, null);
    }
    /** Removes by name. */
    public Edit unset(CimObject object, String name) {
        return set(object, name, null);
    }
    /** Links to a target; the same as {@code set} with an object, but null is refused. */
    public Edit link(CimObject object, String name, CimObject target) {
        return set(object, name, Objects.requireNonNull(target, "target"));
    }
    /** Removes one link. */
    public Edit unlink(CimObject object, PropertyInfo p, CimObject target) {
        Native.invoke(Native.edit_unlink, pointer(), id(object), p.id(), id(target));
        return this;
    }
    /** Removes one link by name. */
    public Edit unlink(CimObject object, String name, CimObject target) {
        return unlink(object, property(object, name), target);
    }

    /** Creates an object in the file whose profile defines the class. It can be used in this edit. */
    public CimObject create(String className, String iri) {
        return create(className, iri, null);
    }
    /**
     * Creates an object. It can be used in this edit.
     *
     * @param className local name or IRI of the class
     * @param iri its identifier; null for a new {@code urn:uuid:}
     * @param file the file that defines it; null for the one whose profile defines the class
     */
    public CimObject create(String className, String iri, Instance file) {
        int c = dataset.profiles().classId(className);
        try (var arena = Arena.ofConfined()) {
            var out = arena.allocate(JAVA_INT);
            Native.invoke(Native.edit_create, pointer(), c, Native.str(arena, iri), id(file), out);
            int id = out.get(JAVA_INT, 0);
            created.put(id, c);
            return dataset.object(id, c);
        }
    }
    /** Creates an object with values and links, by name of the property. The other parameters may be null. */
    public CimObject create(String className, String iri, Instance file, Map<String, ?> values) {
        return together(() -> {
            var o = create(className, iri, file);
            values.forEach((name, value) -> set(o, name, value));
            return o;
        });
    }
    /** Gives a created object its mRID, if the profiles of its file make it mandatory. */
    void mrid(CimObject created, PropertyInfo mrid) {
        Native.invoke(Native.edit_set_mrid, pointer(), id(created), mrid.id());
    }
    /**
     * Adds an object to a file without defining it ({@code rdf:about}), as SSH adds to what EQ defines. Works when the
     * file that defines it is not loaded.
     */
    public CimObject describe(Instance file, String iri, String className) {
        int c = dataset.profiles().classId(className);
        try (var arena = Arena.ofConfined()) {
            var out = arena.allocate(JAVA_INT);
            Native.invoke(Native.edit_describe, pointer(), id(Objects.requireNonNull(file, "file")), Native.str(arena, iri), c, out);
            int id = out.get(JAVA_INT, 0);
            created.put(id, c);
            return dataset.object(id, c);
        }
    }
    /** Deletes objects; with {@code cascade}, also what needs them. Refused otherwise if anything needs them. */
    public Edit delete(List<? extends CimObject> objects, boolean cascade) {
        int[] ids = objects.stream().mapToInt(this::id).toArray();
        try (var arena = Arena.ofConfined()) {
            refusable(Native.edit_delete, pointer(), Native.ints(arena, ids), (long) objects.size(),
                    cascade);
        }
        return this;
    }
    /** Removes a file with all that it says: see {@link Dataset#remove}. */
    public Edit remove(Instance file) {
        Native.invoke(Native.edit_remove, pointer(), id(Objects.requireNonNull(file, "file")));
        return this;
    }
    /** Fields of a file header. */
    public enum HeaderField {
        /** {@code Model.description}. */
        DESCRIPTION,
        /** {@code Model.scenarioTime}. */
        SCENARIO_TIME,
        /** {@code Model.version}. */
        VERSION,
        /** {@code Model.modelingAuthoritySet}. */
        MODELING_AUTHORITY_SET,
        /** {@code Model.DependentOn}. */
        DEPENDENT_ON,
        /** {@code Model.Supersedes}. */
        SUPERSEDES
    }
    /** Sets a header field of a file; no values removes it. */
    public Edit header(Instance file, HeaderField field, String... values) {
        try (var arena = Arena.ofConfined()) {
            Native.invoke(Native.edit_header, pointer(), id(Objects.requireNonNull(file, "file")), field.ordinal(), Native.strs(arena, values),
                    (long) values.length);
        }
        return this;
    }

    /** Applies the changes as one commit. The edit cannot be used after. */
    public void commit() {
        dataset.closed(this); // before listeners run, as they can edit
        // the C library frees the edit, whether the commit succeeds or not
        refusable(Native.edit_commit, handle.release());
    }
    /** Drops the changes if not committed. */
    @Override
    public void close() {
        dataset.closed(this);
        handle.close();
    }
}
