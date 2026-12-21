// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import org.junit.jupiter.api.Assumptions;
import org.junit.jupiter.api.Test;

import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.Set;
import java.util.stream.Collectors;

import static org.junit.jupiter.api.Assertions.*;

/** NC 2.5 with its PROF files, if ENTSOE/fetch has fetched them. */
class ProfTest {
    @Test
    void ncWithProf() {
        String root = System.getProperty("entsoe");
        Assumptions.assumeTrue(root != null, "no test data: run ENTSOE/fetch");
        Path nc = Path.of(root, "profiles/ncp-2.5.0/NCP");
        Assumptions.assumeTrue(Files.isDirectory(nc.resolve("PROF")), "no NC profiles");
        try (var ps = ProfileSet.load(nc.resolve("RDFS"), nc.resolve("PROF"))) {
            var co = ps.profile("https://ap.cim4.eu/Contingency/2.3");
            assertEquals("https://ap.cim4.eu/Contingency/2.3", co.iri());
            assertEquals("CO", co.keyword());
            assertNotNull(co.identifier());
            assertNotNull(co.description());
            assertNotNull(co.priorVersion());
            assertTrue(co.fields().stream().anyMatch(f -> f.getKey().equals("http://purl.org/dc/terms/publisher")));
            assertEquals(1, co.vocabularies().size());
            var voc = co.vocabularies().get(0);
            assertSame(Role.VOCABULARY, voc.role());
            assertEquals("https://ap-voc.cim4.eu/Contingency/2.3", voc.iri());
            assertEquals("http://www.w3.org/ns/dx/prof/role/vocabulary", voc.roleIri());
            assertTrue(voc.artifacts().get(0).endsWith("Contingency-AP-Voc-RDFS2020.rdf"));
            assertNotNull(voc.format());
            assertTrue(voc.profiles().contains(co));
            assertSame(voc, co.resources().stream().filter(r -> r.role() == Role.VOCABULARY).findFirst().orElseThrow());
            var shacl = co.resourcesWith(Role.CONSTRAINTS).get(0);
            assertEquals(List.of("http://www.w3.org/ns/shacl"), shacl.conformsTo());
            assertNotNull(shacl.label());
            Set<Role> roles = co.resources().stream().map(ResourceInfo::role).collect(Collectors.toSet());
            assertTrue(roles.containsAll(Set.of(Role.VOCABULARY, Role.CONSTRAINTS, Role.VALIDATION, Role.SPECIFICATION)));
            assertFalse(co.classes().isEmpty());
        }
        try (var alone = ProfileSet.load(nc.resolve("PROF"))) {
            assertTrue(alone.profiles().stream().allMatch(p -> p.vocabularies().isEmpty() && p.classes().isEmpty()));
        }
    }
}
