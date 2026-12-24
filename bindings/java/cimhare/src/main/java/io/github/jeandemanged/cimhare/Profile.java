// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.lang.foreign.Arena;
import java.lang.ref.Reference;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Map;

import static java.lang.foreign.ValueLayout.JAVA_INT;

/** One profile of a set, such as EQ. Made by its {@link ProfileSet}, once. */
public final class Profile {
    private final ProfileSet set;
    private final int id;
    private final String iri, keyword, title, version, identifier, description, priorVersion;
    private final List<String> uris;
    private final List<Map.Entry<String, String>> fields;
    private final int[] classes, resources, vocabularies;

    Profile(ProfileSet set, int id) {
        this.set = set;
        this.id = id;
        try (var arena = Arena.ofConfined()) {
            var out = arena.allocate(Native.PROFILE_INFO);
            Native.invoke(Native.profile_describe, set.pointer(), id, out);
            iri = Native.textAt(out, 0);
            keyword = Native.textAt(out, 16);
            title = Native.textAt(out, 32);
            version = Native.textAt(out, 48);
            uris = Native.textsAt(out, 64);
            classes = Native.idsAt(out, 80);
            identifier = Native.textAt(out, 96);
            description = Native.textAt(out, 112);
            priorVersion = Native.textAt(out, 128);
            var predicates = Native.textsAt(out, 144);
            var values = Native.textsAt(out, 160);
            var all = new ArrayList<Map.Entry<String, String>>(predicates.size());
            for (int i = 0; i < predicates.size(); i++) all.add(Map.entry(predicates.get(i), values.get(i)));
            fields = List.copyOf(all);
            resources = Native.idsAt(out, 176);
            vocabularies = Native.idsAt(out, 192);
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
    /** Such as {@code EQ}; null if the profile has none. */
    public String keyword() {
        return keyword;
    }
    /** Title. */
    public String title() {
        return title;
    }
    /** Version; null if none. */
    public String version() {
        return version;
    }
    /** The URIs that name it in model headers. */
    public List<String> uris() {
        return uris;
    }
    /** The name model headers use; empty if it has none. */
    public String iri() {
        return iri == null ? "" : iri;
    }
    /** Identifier, such as a UUID; null if none. */
    public String identifier() {
        return identifier;
    }
    /** Description; null if none. */
    public String description() {
        return description;
    }
    /** The IRI of the version before; null if none. */
    public String priorVersion() {
        return priorVersion;
    }
    /** Other descriptive statements: predicate IRI and value. */
    public List<Map.Entry<String, String>> fields() {
        return fields;
    }
    /** Its resources: vocabulary, constraints, specification... */
    public List<ResourceInfo> resources() {
        return Arrays.stream(resources).mapToObj(set::resourceInfo).toList();
    }
    /** Its resources with this role. */
    public List<ResourceInfo> resourcesWith(Role role) {
        return resources().stream().filter(r -> r.role() == role).toList();
    }
    /** Its vocabularies, which give its classes: usually one; empty if its RDFS is not loaded. */
    public List<ResourceInfo> vocabularies() {
        return Arrays.stream(vocabularies).mapToObj(set::resourceInfo).toList();
    }
    /** Classes it mentions. */
    public List<ClassInfo> classes() {
        return set.classInfos(classes);
    }
    /** How it uses a class; null if it does not mention it. */
    public ClassUsage usage(ClassInfo c) {
        if (!c.set().same(set)) return null;
        try (var arena = Arena.ofConfined()) {
            var out = arena.allocate(JAVA_INT);
            Native.invoke(Native.profile_class_usage, set.pointer(), id, c.id(), out);
            return switch (out.get(JAVA_INT, 0)) {
                case 1 -> ClassUsage.CONCRETE;
                case 2 -> ClassUsage.EXTENDED;
                case 3 -> ClassUsage.ABSTRACT;
                default -> null;
            };
        }
    }
    /** The same one of the same profile set, as seen from the profile set or from a dataset read with it. */
    @Override
    public boolean equals(Object o) {
        return o instanceof Profile p && p.id == id && p.set.same(set);
    }
    @Override
    public int hashCode() {
        return id;
    }
    @Override
    public String toString() {
        return "Profile " + (keyword != null ? keyword : title);
    }
}
