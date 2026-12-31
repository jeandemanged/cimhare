// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.lang.foreign.Arena;
import java.lang.ref.Reference;
import java.util.List;

import static java.lang.foreign.ValueLayout.JAVA_BOOLEAN;

/** Description of a class. Made by its {@link ProfileSet}. */
public final class ClassInfo {
    private final ProfileSet set;
    private final int id;
    private final String iri, name, documentation;
    private final List<String> stereotypes;
    private final boolean compound;
    private final int[] superclasses, directSuperclasses, subclasses, directSubclasses, properties, ownProperties, profiles;

    ClassInfo(ProfileSet set, int id) {
        this.set = set;
        this.id = id;
        try (var arena = Arena.ofConfined()) {
            var out = arena.allocate(Native.CLASS_INFO);
            Native.invoke(Native.class_describe, set.pointer(), id, out);
            iri = Native.textAt(out, 0);
            name = Native.textAt(out, 16);
            documentation = Native.textAt(out, 32);
            superclasses = Native.idsAt(out, 48);
            properties = Native.idsAt(out, 64);
            compound = out.get(JAVA_BOOLEAN, 80);
            subclasses = Native.idsAt(out, 88);
            ownProperties = Native.idsAt(out, 104);
            profiles = Native.idsAt(out, 120);
            stereotypes = Native.textsAt(out, 136);
            directSuperclasses = Native.idsAt(out, 152);
            directSubclasses = Native.idsAt(out, 168);
        } finally {
            Reference.reachabilityFence(set); // the texts are in its memory
        }
    }

    ProfileSet set() {
        return set;
    }
    int id() {
        return id;
    }
    /** Full IRI. */
    public String iri() {
        return iri;
    }
    /** Local name, such as {@code ACLineSegment}. */
    public String name() {
        return name;
    }
    /** Description from the RDFS files; null if none. It is HTML, for example with {@code <sub>}. */
    public String documentation() {
        return documentation;
    }
    /** Stereotypes that cimhare does not interpret, such as {@code European}. */
    public List<String> stereotypes() {
        return stereotypes;
    }
    /** All superclasses, nearest first. */
    public List<ClassInfo> superclasses() {
        return set.classInfos(superclasses);
    }
    /** The superclasses one level up: one, or none for a root class, in the published profiles. */
    public List<ClassInfo> directSuperclasses() {
        return set.classInfos(directSuperclasses);
    }
    /** All subclasses, at any depth. */
    public List<ClassInfo> subclasses() {
        return set.classInfos(subclasses);
    }
    /** The subclasses one level down. */
    public List<ClassInfo> directSubclasses() {
        return set.classInfos(directSubclasses);
    }
    /** Whether it is {@code other} or one of its subclasses. */
    public boolean isA(ClassInfo other) {
        if (!other.set.same(set)) return false;
        if (other.id == id) return true;
        for (int s : superclasses) if (s == other.id) return true;
        return false;
    }
    /** Attributes and associations, with inherited ones. */
    public List<PropertyInfo> properties() {
        return set.propertyInfos(properties);
    }
    /** Attributes and associations it declares itself. */
    public List<PropertyInfo> ownProperties() {
        return set.propertyInfos(ownProperties);
    }
    /** A property, also an inherited one, by short name ({@code r}), local name or IRI. */
    public PropertyInfo property(String name) {
        return set.property(id, name);
    }
    /** Whether it is a type of values and not of objects. */
    public boolean isCompound() {
        return compound;
    }
    /** The profiles that mention it. */
    public List<Profile> profiles() {
        return set.profiles(profiles);
    }
    /** The same one of the same profile set, as seen from the profile set or from a dataset read with it. */
    @Override
    public boolean equals(Object o) {
        return o instanceof ClassInfo i && i.id == id && i.set.same(set);
    }
    @Override
    public int hashCode() {
        return id;
    }
    @Override
    public String toString() {
        return "ClassInfo " + name;
    }
}
