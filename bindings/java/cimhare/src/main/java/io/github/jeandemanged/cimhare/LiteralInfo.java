// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.lang.foreign.Arena;
import java.lang.ref.Reference;

import static java.lang.foreign.ValueLayout.JAVA_INT;

/**
 * Description of a literal of an enumeration, from the profiles. Not to be confused with {@link Literal}, a value read
 * from data. Made by its {@link ProfileSet}, once.
 */
public final class LiteralInfo {
    private final ProfileSet set;
    private final int id, enumeration;
    private final String iri, name, documentation;

    LiteralInfo(ProfileSet set, int id) {
        this.set = set;
        this.id = id;
        try (var arena = Arena.ofConfined()) {
            var out = arena.allocate(Native.LITERAL_INFO);
            Native.invoke(Native.literal_describe, set.pointer(), id, out);
            iri = Native.textAt(out, 0);
            name = Native.textAt(out, 16);
            documentation = Native.textAt(out, 32);
            enumeration = out.get(JAVA_INT, 48);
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
    /** Name without the enumeration, such as {@code kV} or {@code s}. */
    public String name() {
        return name;
    }
    /** Description from the RDFS files; null if none. It is HTML, for example with {@code <sub>}. */
    public String documentation() {
        return documentation;
    }
    /** Its enumeration. */
    public EnumInfo enumeration() {
        return set.enumInfo(enumeration);
    }
    /** The same one of the same profile set, as seen from the profile set or from a dataset read with it. */
    @Override
    public boolean equals(Object o) {
        return o instanceof LiteralInfo i && i.id == id && i.set.same(set);
    }
    @Override
    public int hashCode() {
        return id;
    }
    @Override
    public String toString() {
        return "LiteralInfo " + name;
    }
}
