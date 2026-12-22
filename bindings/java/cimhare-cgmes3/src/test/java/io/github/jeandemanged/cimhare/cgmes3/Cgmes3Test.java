// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare.cgmes3;

import io.github.jeandemanged.cimhare.CimObject;
import io.github.jeandemanged.cimhare.Dataset;
import io.github.jeandemanged.cimhare.ProfileSet;
import io.github.jeandemanged.cimhare.WriteOptions;
import io.github.jeandemanged.cimhare.cgmes3.ACLineSegment;
import io.github.jeandemanged.cimhare.cgmes3.Cgmes3Dataset;
import io.github.jeandemanged.cimhare.cgmes3.ConnectivityNode;
import io.github.jeandemanged.cimhare.cgmes3.SynchronousMachine;
import io.github.jeandemanged.cimhare.cgmes3.Terminal;
import io.github.jeandemanged.cimhare.cgmes3.enums.SynchronousMachineOperatingMode;
import io.github.jeandemanged.cimhare.cgmes3.enums.UnitSymbol;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import java.nio.file.Files;
import java.nio.file.Path;
import java.util.NoSuchElementException;

import static org.junit.jupiter.api.Assertions.*;

/** Generated classes for CGMES 3.0 on MicroGrid BE: typed and dynamic access agree. */
class Cgmes3Test {
    static final Path BE = Path.of(System.getProperty("entsoe"), "conformity/3.0/casv3/"
            + "CGMES_ConformityAssessmentScheme_TestConfigurations_v3-0-3/v3.0/MicroGrid/MicroGid-BaseCase/MicroGrid-BE-MAS");

    @Test
    void typedAndDynamicAgree(@TempDir Path dir) throws Exception {
        try (var typed = Cgmes3Dataset.read(BE);
             var dynamic = Dataset.read(Cgmes3Dataset.profileSet(), BE)) {
            var lines = typed.acLineSegments();
            var plain = dynamic.objects("ACLineSegment");
            assertEquals(plain.size(), lines.size());
            assertEquals(7, lines.size());
            for (int i = 0; i < lines.size(); i++) {
                ACLineSegment line = lines.get(i);
                CimObject other = plain.get(i);
                assertEquals(other.iri(), line.iri());
                assertEquals(other.get("r"), line.r());
                assertEquals(other.get("x"), line.x());
                assertEquals(other.get("name"), line.name());
                assertEquals(line.mRID(), line.mrid());
                assertEquals(line.mRID(), other.mrid());
                assertEquals(other.has("r"), line.hasR());
                assertEquals(other.targets("Terminals").size(), line.terminals().size());
                for (Terminal t : line.terminals()) {
                    ConnectivityNode node = t.connectivityNode();
                    assertEquals(t.target("ConnectivityNode"), node);
                }
                assertNotNull(line.baseVoltage()); // unresolved without the boundary set, still typed
            }
            assertTrue(dynamic.get(lines.get(0).iri()).getClass() == CimObject.class); // its own dataset: not typed
            assertInstanceOf(ACLineSegment.class, typed.get(lines.get(0).iri()));
            assertEquals(lines.get(0), typed.acLineSegment(lines.get(0).iri()));
            assertNull(typed.synchronousMachine(lines.get(0).iri()));
            assertEquals(dynamic.objects("ConductingEquipment").size(), typed.conductingEquipments().size());
            for (var eq : typed.conductingEquipments()) // each as its most specific class
                assertEquals(eq.className(), eq.getClass().getSimpleName());
            assertTrue(typed.conductingEquipments().stream().anyMatch(e -> e instanceof ACLineSegment));
            assertTrue(typed.conductingEquipments().stream().anyMatch(e -> e instanceof SynchronousMachine));

            SynchronousMachine m = typed.synchronousMachines().get(0);
            assertEquals(((io.github.jeandemanged.cimhare.Literal) dynamic.get(m.iri()).get("operatingMode")).literal(),
                    m.operatingMode().literal());
            assertEquals("s", UnitSymbol.s.cimName());
            assertEquals("S", UnitSymbol.S.cimName());
            assertNotSame(UnitSymbol.s, UnitSymbol.S);
            var info = ACLineSegment.info();
            assertSame(info, ACLineSegment.info(Cgmes3Dataset.profileSet()));
            assertEquals("ACLineSegment", info.name());
            assertNotNull(info.documentation());
            assertEquals("ohm", info.property("r").unit());
            assertTrue(info.isA(io.github.jeandemanged.cimhare.cgmes3.ConductingEquipment.info()));
            assertEquals(java.util.List.of("Conductor", "ConductingEquipment", "Equipment", "PowerSystemResource",
                    "IdentifiedObject"), info.superclasses().stream().map(c -> c.name()).toList());
            assertEquals(java.util.List.of(Conductor.info()), info.directSuperclasses());
            var top = IdentifiedObject.info();
            assertTrue(top.subclasses().contains(info) && !top.directSubclasses().contains(info));
            var symbols = Cgmes3Dataset.profileSet().enumeration("UnitSymbol").literals().stream()
                    .map(io.github.jeandemanged.cimhare.LiteralInfo::name).toList();
            assertTrue(symbols.contains("s") && symbols.contains("S"));

            // typed objects keep the class of the profiles, and so do the targets of paths
            assertEquals(info, lines.get(0).classInfo());
            assertInstanceOf(Terminal.class, lines.follow("Terminals").get(0));

            // the same edits, typed and dynamic
            var line = lines.get(0);
            var other = dynamic.get(line.iri());
            line.setR(2.5);
            m.setOperatingMode(SynchronousMachineOperatingMode.condenser);
            other.set("r", 2.5);
            dynamic.get(m.iri()).set("operatingMode", new io.github.jeandemanged.cimhare.Literal("SynchronousMachineOperatingMode.condenser"));
            assertEquals(2.5, line.r());
            assertEquals(SynchronousMachineOperatingMode.condenser, m.operatingMode());
            line.unsetR();
            other.unset("r");
            assertFalse(line.hasR());
            assertEquals(-1.0, line.rOr(-1));
            assertThrows(NoSuchElementException.class, line::r);

            var options = WriteOptions.defaults().withProfiles("EQ", "SSH").withHeaders(WriteOptions.Headers.KEEP)
                    .withCheck(WriteOptions.Check.OFF);
            typed.write(dir.resolve("typed"), options);
            dynamic.write(dir.resolve("dynamic"), options);
            try (var files = Files.list(dir.resolve("typed"))) {
                for (var f : files.toList())
                    assertArrayEquals(Files.readAllBytes(f), Files.readAllBytes(dir.resolve("dynamic").resolve(f.getFileName())),
                            f.getFileName().toString());
            }

            // the binary format, by option or by extension, reads back typed
            var report = typed.write(dir.resolve("whole.bin"), WriteOptions.defaults().withFormat(WriteOptions.Format.BINARY));
            assertEquals(0, report.fileCount());
            Files.copy(dir.resolve("whole.bin"), dir.resolve("whole.chb"));
            typed.write(dir.resolve("again.chb"));
            assertArrayEquals(Files.readAllBytes(dir.resolve("whole.chb")), Files.readAllBytes(dir.resolve("again.chb")));
            try (var back = Cgmes3Dataset.read(dir.resolve("whole.chb"))) {
                assertEquals(typed.acLineSegments().size(), back.acLineSegments().size());
                assertEquals(typed.synchronousMachines().get(0).operatingMode(), back.synchronousMachines().get(0).operatingMode());
            }

            // Arrow: one file per class
            var arrows = typed.toArrow(dir.resolve("arrow"));
            assertTrue(arrows.contains(dir.resolve("arrow").resolve("ACLineSegment.arrow")), arrows.toString());
            assertThrows(java.io.UncheckedIOException.class, () -> typed.toArrow(dir.resolve("arrow"))); // never overwrites
        }
    }

    @Test
    void profilesMustMatch() {
        var data = Path.of(System.getProperty("entsoe"));
        try (var other = ProfileSet.load(data.resolve("profiles/cgmes-2.4.15/CGMES/Original/RDFS"));
             var ds = Dataset.read(other, data.resolve("conformity/2.4.15/casv2/MicroGrid/BaseCase_BC/CGMES_v2.4.15_MicroGridTestConfiguration_BC_Assembled_v2.zip"))) {
            var e = assertThrows(io.github.jeandemanged.cimhare.CimhareException.class, () -> Cgmes3Dataset.wrap(ds));
            assertTrue(e.getMessage().contains("do not match"), e.getMessage());
        }
    }
}
