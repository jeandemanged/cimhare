// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare.nc25;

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

    @Test
    void readsContingencies() {
        Assumptions.assumeTrue(Files.exists(CO), "no test data: run ENTSOE/fetch");
        try (var ds = Nc25Dataset.read(CO)) {
            assertFalse(ds.contingencies().isEmpty());
        }
    }
}
