// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.util.AbstractList;
import java.util.List;
import java.util.RandomAccess;
import java.util.function.Function;

/**
 * Objects seen as a generated class: the elements of a typed collection or of an association. An object that is not of
 * the class, such as one no file describes, is seen as one anyway: the profiles say what it should be.
 *
 * @param <T> the generated class
 */
public final class TypedObjects<T extends CimObject> extends AbstractList<T> implements RandomAccess {
    private final Objects objects;
    private final Class<T> type;
    private final Function<CimObject, T> make;

    /** For generated code. */
    public TypedObjects(Objects objects, Class<T> type, Function<CimObject, T> make) {
        this.objects = objects;
        this.type = type;
        this.make = make;
    }
    /** As a generated class: the object itself if it is one. */
    public static <T extends CimObject> T as(CimObject o, Class<T> type, Function<CimObject, T> make) {
        if (o == null) return null;
        return type.isInstance(o) ? type.cast(o) : make.apply(o);
    }
    @Override
    public T get(int index) {
        return as(objects.get(index), type, make);
    }
    @Override
    public int size() {
        return objects.size();
    }
    /** The untyped objects, with ids, paths and columns. */
    public Objects objects() {
        return objects;
    }
    /** The ids, copied. */
    public int[] ids() {
        return objects.ids();
    }
    /** Values as columns. */
    public Table columns(String... paths) {
        return objects.columns(paths);
    }
    /** Targets of a path, untyped. */
    public Objects follow(String path) {
        return objects.follow(path);
    }
    /** The objects as a list of their generated class, for APIs that take lists. */
    public List<T> asList() {
        return this;
    }
}
