// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare.nc25;

import io.github.jeandemanged.cimhare.Dataset;
import io.github.jeandemanged.cimhare.ProfileSet;
import io.github.jeandemanged.cimhare.cgmes3.ACLineSegment;
import io.github.jeandemanged.cimhare.cgmes3.Cgmes3Dataset;
import org.junit.jupiter.api.Assumptions;
import org.junit.jupiter.api.Test;

import java.nio.file.Files;
import java.nio.file.Path;

import static org.junit.jupiter.api.Assertions.*;

/** Generated classes for NC 2.5 on a ReliCapGrid contingency file, read with the profiles that come with them. */
class Nc25Test {
    static final Path CO = Path.of(System.getProperty("entsoe"),
            "models/relicapgrid/Instance/Belgovia/NetworkCode/cimxml/Belgovia_CO.xml");

    @Test
    void profilesComeWithTheCode() {
        var co = Nc25Dataset.profileSet().profile("CO");
        assertEquals("https://ap.cim4.eu/Contingency/2.3", co.iri());
        assertEquals("Contingency", Contingency.info().name());
    }

    /** RA gives a PinContingency its mRID; SSI, which defines it too, has no mRID. */
    @Test
    void mridWhereTheFileHasIt() {
        var ssi = CO.resolve("../../../../Espheim/NetworkCode/cimxml/Espheim_SSI.xml").normalize();
        Assumptions.assumeTrue(Files.exists(ssi), "no test data: run ENTSOE/fetch");
        try (var ds = Nc25Dataset.read(ssi)) {
            var state = ds.instances().get(0);
            assertFalse(ds.createPinContingency().hasMRID());
            var ra = ds.newFile("RA");
            assertEquals(java.util.List.of(state), ds.createPinContingency(null, state).instances());
            var there = ds.createPinContingency(null, ra);
            assertEquals(there.mrid(), there.mRID());
            assertEquals(java.util.List.of(ra), there.instances());
        }
    }

    @Test
    void readsContingencies() {
        Assumptions.assumeTrue(Files.exists(CO), "no test data: run ENTSOE/fetch");
        try (var ds = Nc25Dataset.read(CO)) {
            assertFalse(ds.contingencies().isEmpty());
        }
    }

    /** A dataset has the classes of one package: a second one is refused, and changes nothing. */
    @Test
    void onePackagePerDataset() {
        Assumptions.assumeTrue(Files.exists(CO), "no test data: run ENTSOE/fetch");
        Path profiles = Path.of(System.getProperty("entsoe"), "profiles"), codes = profiles.resolve("ncp-2.5.0/NCP");
        try (var both = ProfileSet.load(profiles.resolve("cgmes-3.0/CGMES/RDFS"), codes.resolve("RDFS"),
                codes.resolve("PROF"));
             var ds = Dataset.read(both, CO.resolve("../../../Grid/cimxml").normalize(), CO)) {
            var typed = Cgmes3Dataset.wrap(ds);
            Cgmes3Dataset.wrap(ds); // the same one again
            assertThrows(IllegalStateException.class, () -> Nc25Dataset.wrap(ds));
            assertInstanceOf(ACLineSegment.class, ds.get(typed.acLineSegments().get(0).iri()));
        }
    }
}
