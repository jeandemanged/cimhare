// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.lang.foreign.Arena;
import java.lang.ref.Reference;
import java.util.List;

/** Description of an enumeration. Made by its {@link ProfileSet}, once. */
public final class EnumInfo {
    private final ProfileSet set;
    private final int id;
    private final String iri, name, documentation;
    private final int[] literals;

    EnumInfo(ProfileSet set, int id) {
        this.set = set;
        this.id = id;
        try (var arena = Arena.ofConfined()) {
            var out = arena.allocate(Native.ENUM_INFO);
            Native.invoke(Native.enumeration_describe, set.pointer(), id, out);
            iri = Native.textAt(out, 0);
            name = Native.textAt(out, 16);
            documentation = Native.textAt(out, 32);
            literals = Native.idsAt(out, 48);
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
    /** Local name, such as {@code UnitSymbol}. */
    public String name() {
        return name;
    }
    /** Description from the RDFS files; null if none. It is HTML, for example with {@code <sub>}. */
    public String documentation() {
        return documentation;
    }
    /** Its literals, in the order of the RDFS files. */
    public List<LiteralInfo> literals() {
        return set.literalInfos(literals);
    }
    /** The same one of the same profile set, as seen from the profile set or from a dataset read with it. */
    @Override
    public boolean equals(Object o) {
        return o instanceof EnumInfo i && i.id == id && i.set.same(set);
    }
    @Override
    public int hashCode() {
        return id;
    }
    @Override
    public String toString() {
        return "EnumInfo " + name;
    }
}
