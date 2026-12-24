// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.lang.foreign.Arena;
import java.lang.ref.Reference;
import java.util.Arrays;
import java.util.List;

import static java.lang.foreign.ValueLayout.JAVA_INT;

/**
 * A resource of one or more profiles: a vocabulary, constraints, a specification... Made by its
 * {@link ProfileSet}, once.
 */
public final class ResourceInfo {
    private final ProfileSet set;
    private final String iri, roleIri, format, label, description;
    private final Role role;
    private final List<String> artifacts, conformsTo;
    private final int[] profiles;

    ResourceInfo(ProfileSet set, int id) {
        this.set = set;
        try (var arena = Arena.ofConfined()) {
            var out = arena.allocate(Native.RESOURCE_INFO);
            Native.invoke(Native.resource_describe, set.pointer(), id, out);
            iri = Native.textAt(out, 0);
            role = Role.values()[out.get(JAVA_INT, 16)];
            roleIri = Native.textAt(out, 24);
            artifacts = Native.textsAt(out, 40);
            format = Native.textAt(out, 56);
            conformsTo = Native.textsAt(out, 72);
            label = Native.textAt(out, 88);
            description = Native.textAt(out, 104);
            profiles = Native.idsAt(out, 120);
        } finally {
            Reference.reachabilityFence(set); // the texts are in its memory
        }
    }

    /** Its IRI. */
    public String iri() {
        return iri;
    }
    /** What it is for. */
    public Role role() {
        return role;
    }
    /** The IRI of its role, also one cimhare does not know; null if none. */
    public String roleIri() {
        return roleIri;
    }
    /** Where its files are, as written: URLs that cimhare does not fetch. */
    public List<String> artifacts() {
        return artifacts;
    }
    /** Media type; null if none. */
    public String format() {
        return format;
    }
    /** Standards it follows, such as {@code http://www.w3.org/ns/shacl}. */
    public List<String> conformsTo() {
        return conformsTo;
    }
    /** Label; null if none. */
    public String label() {
        return label;
    }
    /** Description; null if none. */
    public String description() {
        return description;
    }
    /** The profiles that list it. */
    public List<Profile> profiles() {
        return set.profiles(profiles);
    }
    @Override
    public String toString() {
        return "ResourceInfo " + iri;
    }
}
