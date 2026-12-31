// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.lang.foreign.Arena;
import java.lang.ref.Reference;
import java.util.List;

import static java.lang.foreign.ValueLayout.JAVA_BOOLEAN;
import static java.lang.foreign.ValueLayout.JAVA_INT;

/**
 * Description of an attribute or association end. Made by its {@link ProfileSet}, once: calls with it need no name
 * lookup, which is what generated code uses.
 */
public final class PropertyInfo {
    private final ProfileSet set;
    private final int id, target, declaring, enumeration, inverse;
    private final String iri, name, documentation, type, unit;
    private final ValueType valueType;
    private final boolean many, exchanged;
    private final List<String> stereotypes;
    private final int[] profiles;

    PropertyInfo(ProfileSet set, int id) {
        this.set = set;
        this.id = id;
        try (var arena = Arena.ofConfined()) {
            var out = arena.allocate(Native.PROPERTY_INFO);
            Native.invoke(Native.property_describe, set.pointer(), id, out);
            iri = Native.textAt(out, 0);
            name = Native.textAt(out, 16);
            documentation = Native.textAt(out, 32);
            valueType = ValueType.of(out.get(JAVA_INT, 48));
            target = out.get(JAVA_INT, 52);
            many = out.get(JAVA_BOOLEAN, 56);
            exchanged = out.get(JAVA_BOOLEAN, 57);
            type = Native.textAt(out, 64);
            declaring = out.get(JAVA_INT, 80);
            enumeration = out.get(JAVA_INT, 84);
            inverse = out.get(JAVA_INT, 88);
            unit = Native.textAt(out, 96);
            profiles = Native.idsAt(out, 112);
            stereotypes = Native.textsAt(out, 128);
        } finally {
            Reference.reachabilityFence(set); // the texts are in its memory
        }
    }

    int id() {
        return id;
    }
    /** Full IRI. */
    public String iri() {
        return iri;
    }
    /** Short name, such as {@code r}. */
    public String name() {
        return name;
    }
    /** Description from the RDFS files; null if none. It is HTML, for example with {@code <sub>}. */
    public String documentation() {
        return documentation;
    }
    /** Stereotypes that cimhare does not interpret. */
    public List<String> stereotypes() {
        return stereotypes;
    }
    /** The class that declares it. */
    public ClassInfo declaringClass() {
        return set.classInfo(declaring);
    }
    /** Primitive ({@code Float}, {@code DateTime}), or name of the enumeration, compound or target class. */
    public String type() {
        return type;
    }
    /** Kind of its values. */
    public ValueType valueType() {
        return valueType;
    }
    /** Whether it is an association end. */
    public boolean isAssociation() {
        return valueType == ValueType.OBJECT;
    }
    /** For an association end, whether it can have several targets. */
    public boolean isMany() {
        return many;
    }
    /** False for the end of an association that files do not write. */
    public boolean isExchanged() {
        return exchanged;
    }
    /** Such as {@code kV}; null if the profiles fix none. */
    public String unit() {
        return unit;
    }
    /** The enumeration of its values; null if it is not an enumeration. */
    public EnumInfo enumeration() {
        return enumeration == Native.NONE ? null : set.enumInfo(enumeration);
    }
    /** Target class of an association, or class of a compound; null otherwise. */
    public ClassInfo target() {
        return target == Native.NONE ? null : set.classInfo(target);
    }
    /** The other end of an association; null otherwise. */
    public PropertyInfo inverse() {
        return inverse == Native.NONE ? null : set.property(inverse);
    }
    /** The profiles that include it. */
    public List<Profile> profiles() {
        return set.profiles(profiles);
    }
    /** Multiplicity in a profile; null if that profile does not include it. */
    public Multiplicity multiplicity(Profile profile) {
        if (!profile.set().same(set)) return null;
        try (var arena = Arena.ofConfined()) {
            var min = arena.allocate(JAVA_INT);
            var max = arena.allocate(JAVA_INT);
            var present = arena.allocate(JAVA_BOOLEAN);
            Native.invoke(Native.property_multiplicity, set.pointer(), id, profile.id(), min, max, present);
            if (!present.get(JAVA_BOOLEAN, 0)) return null;
            int m = max.get(JAVA_INT, 0);
            return new Multiplicity(min.get(JAVA_INT, 0), m == Native.NONE ? Multiplicity.UNBOUNDED : m);
        }
    }
    /** The same one of the same profile set, as seen from the profile set or from a dataset read with it. */
    @Override
    public boolean equals(Object o) {
        return o instanceof PropertyInfo i && i.id == id && i.set.same(set);
    }
    @Override
    public int hashCode() {
        return id;
    }
    @Override
    public String toString() {
        return "PropertyInfo " + iri.substring(Math.max(iri.lastIndexOf('#'), iri.lastIndexOf('/')) + 1);
    }
}
