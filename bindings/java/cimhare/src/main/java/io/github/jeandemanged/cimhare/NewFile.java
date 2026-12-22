// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.lang.foreign.Arena;
import java.lang.foreign.MemorySegment;
import java.util.List;

import static java.lang.foreign.ValueLayout.*;

/**
 * A file to add to a dataset, and its header: {@code NewFile.of("SSH").withDependentOn(eqId)}.
 *
 * @param profiles keywords of its profiles, such as {@code SSH}
 * @param name its name when written; null to make one from the profiles
 * @param id model id; null for a new {@code urn:uuid:}
 * @param dependentOn ids of the models it needs, which do not have to be loaded
 * @param supersedes ids of the models it replaces
 * @param scenarioTime the time it is for, as text; null for none
 * @param version version of the model; null for none
 * @param description description of the model; null for none
 * @param modelingAuthoritySet IRI of the modelling authority; null for none
 */
public record NewFile(List<String> profiles, String name, String id, List<String> dependentOn, List<String> supersedes,
        String scenarioTime, String version, String description, String modelingAuthoritySet) {
    /** A file with these profiles, and nothing else set. */
    public static NewFile of(String... profiles) {
        return new NewFile(List.of(profiles), null, null, List.of(), List.of(), null, null, null, null);
    }
    /** With this name when written. */
    public NewFile withName(String n) {
        return new NewFile(profiles, n, id, dependentOn, supersedes, scenarioTime, version, description, modelingAuthoritySet);
    }
    /** With this model id. */
    public NewFile withId(String i) {
        return new NewFile(profiles, name, i, dependentOn, supersedes, scenarioTime, version, description, modelingAuthoritySet);
    }
    /** That needs these models, by id. */
    public NewFile withDependentOn(String... ids) {
        return new NewFile(profiles, name, id, List.of(ids), supersedes, scenarioTime, version, description, modelingAuthoritySet);
    }
    /** That replaces these models, by id. */
    public NewFile withSupersedes(String... ids) {
        return new NewFile(profiles, name, id, dependentOn, List.of(ids), scenarioTime, version, description, modelingAuthoritySet);
    }
    /** For this time. */
    public NewFile withScenarioTime(String time) {
        return new NewFile(profiles, name, id, dependentOn, supersedes, time, version, description, modelingAuthoritySet);
    }
    /** With this version. */
    public NewFile withVersion(String v) {
        return new NewFile(profiles, name, id, dependentOn, supersedes, scenarioTime, v, description, modelingAuthoritySet);
    }
    /** With this description. */
    public NewFile withDescription(String text) {
        return new NewFile(profiles, name, id, dependentOn, supersedes, scenarioTime, version, text, modelingAuthoritySet);
    }
    /** With this modelling authority, an IRI. */
    public NewFile withModelingAuthoritySet(String iri) {
        return new NewFile(profiles, name, id, dependentOn, supersedes, scenarioTime, version, description, iri);
    }

    MemorySegment segment(Arena arena) {
        var s = arena.allocate(Native.NEW_FILE, 8);
        text(arena, s, 0, name);
        list(arena, s, 16, profiles);
        text(arena, s, 32, id);
        list(arena, s, 48, dependentOn);
        list(arena, s, 64, supersedes);
        text(arena, s, 80, scenarioTime);
        text(arena, s, 96, version);
        text(arena, s, 112, description);
        text(arena, s, 128, modelingAuthoritySet);
        return s;
    }
    private static void text(Arena arena, MemorySegment s, long at, String t) {
        s.asSlice(at, 16).copyFrom(Native.str(arena, t));
    }
    private static void list(Arena arena, MemorySegment s, long at, List<String> all) {
        s.set(ADDRESS, at, Native.strs(arena, all.toArray(String[]::new)));
        s.set(JAVA_LONG, at + 8, all.size());
    }
}
