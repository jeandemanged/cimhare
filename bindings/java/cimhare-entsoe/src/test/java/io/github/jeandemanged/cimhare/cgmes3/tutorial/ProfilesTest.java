// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare.cgmes3.tutorial;

import io.github.jeandemanged.cimhare.*;
import io.github.jeandemanged.cimhare.cgmes3.*;
import org.junit.jupiter.api.Test;

import java.util.List;

import static org.junit.jupiter.api.Assertions.*;

/** Tutorial, chapter 11: docs/pages/tutorial/profiles.md. */
class ProfilesTest extends MicroGrid {
    @Test
    void classes() {
        // --8<-- [start:class]
        ClassInfo line = ACLineSegment.info();

        assertTrue(line.documentation().startsWith("A wire or combination of wires"));
        assertEquals(List.of("Conductor", "ConductingEquipment", "Equipment", "PowerSystemResource",
                "IdentifiedObject"), line.superclasses().stream().map(ClassInfo::name).toList());
        // --8<-- [end:class]

        // --8<-- [start:property]
        assertTrue(line.properties().stream().anyMatch(p -> p.name().equals("name")));
        assertTrue(line.ownProperties().stream().noneMatch(p -> p.name().equals("name"))); // inherited

        ProfileSet profiles = Cgmes3Dataset.profileSet();
        PropertyInfo voltage = profiles.classInfo("BaseVoltage").property("nominalVoltage");

        assertEquals("Float", voltage.type());
        assertEquals("kV", voltage.unit());
        // --8<-- [end:property]

        // --8<-- [start:multiplicity]
        Multiplicity inEq = voltage.multiplicity(profiles.profile("EQ"));
        assertTrue(inEq.isMandatory());

        Multiplicity inSsh = voltage.multiplicity(profiles.profile("SSH"));
        assertNull(inSsh); // SSH files do not have it
        // --8<-- [end:multiplicity]

        // --8<-- [start:enumeration]
        List<LiteralInfo> kinds = profiles.enumeration("WindingConnection").literals();

        assertEquals(List.of("D", "Y", "Z", "Yn", "Zn", "A", "I"), kinds.stream().map(LiteralInfo::name).toList());
        // --8<-- [end:enumeration]

        // --8<-- [start:usage]
        ClassInfo load = profiles.classInfo("ConformLoad");

        assertEquals(ClassUsage.CONCRETE, profiles.profile("EQ").usage(load));
        assertEquals(ClassUsage.EXTENDED, profiles.profile("SSH").usage(load));
        // --8<-- [end:usage]
    }

    @Test
    void prof() {
        var folder = ENTSOE.resolve("profiles/ncp-2.5.0/NCP");
        // --8<-- [start:prof]
        try (var profiles = ProfileSet.load(folder.resolve("RDFS"), folder.resolve("PROF"))) {
            Profile contingency = profiles.profile("CO");
            assertEquals("https://ap.cim4.eu/Contingency/2.3", contingency.iri());

            List<ResourceInfo> rules = contingency.resourcesWith(Role.CONSTRAINTS);
            assertEquals("Contingency Simple Constraints", rules.get(0).label());
        }
        // --8<-- [end:prof]
    }
}
