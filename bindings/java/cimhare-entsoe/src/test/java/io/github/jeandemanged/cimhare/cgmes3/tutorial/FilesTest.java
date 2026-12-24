// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare.cgmes3.tutorial;

import io.github.jeandemanged.cimhare.*;
import io.github.jeandemanged.cimhare.cgmes3.*;
import org.junit.jupiter.api.Test;

import java.util.List;

import static org.junit.jupiter.api.Assertions.*;

/** Tutorial, chapter 7: docs/pages/tutorial/files.md. */
class FilesTest extends MicroGrid {
    @Test
    void headers() {
        try (var ds = belgium()) {
            // --8<-- [start:header]
            Instance eq = ds.instance(Profiles.EQ);
            Header header = eq.header();

            assertEquals("urn:uuid:095c6b30-255d-40d5-85fe-2c9fe6c9846d", header.id());
            assertEquals("001", header.version());
            assertEquals("http://elia.be/CGMES", header.modelingAuthoritySet());

            header.setDescription("Study of line 1"); // an edit, like any other
            // --8<-- [end:header]
            assertEquals("Study of line 1", header.description());
        }
    }

    @Test
    void newFile() {
        // --8<-- [start:new]
        var belgium = folder.resolve("MicroGrid-BE-MAS/20210325T1530Z_1D_BE_EQ_001.xml");
        try (var ds = Cgmes3Dataset.read(belgium, folder.resolve("MicroGrid-BD-MAS"))) {
            Instance eq = ds.instance(Profiles.EQ);

            Instance ssh = ds.newFile(NewFile.of(Profiles.SSH)
                    .withName("BE_SSH.xml")
                    .withDependentOn(eq.header().id()) // the models that this one needs
                    .withScenarioTime("2021-03-26T15:30:00Z"));
            try (var edit = ds.edit("Loads of the next day")) {
                for (ConformLoad load : ds.conformLoads()) {
                    load.setP(100);
                    load.setQ(20);
                }
                edit.commit();
            }

            assertEquals(List.of(eq, ssh), ds.conformLoads().get(0).instances());
        }
        // --8<-- [end:new]
    }

    @Test
    void alone() {
        // --8<-- [start:describe]
        try (var ds = Cgmes3Dataset.read(folder.resolve("MicroGrid-BD-MAS"))) { // without Belgium
            Instance ssh = ds.newFile(NewFile.of(Profiles.SSH)
                    .withDependentOn("urn:uuid:095c6b30-255d-40d5-85fe-2c9fe6c9846d"));
            CimObject load = ssh.describe("cb459405-cc14-4215-a45c-416789205904", "ConformLoad");
            load.set("p", 100);

            assertEquals(1, ds.undefined().size()); // its EQ file is not loaded
        }
        // --8<-- [end:describe]
    }

    @Test
    void severalFiles() {
        try (var ds = belgium()) {
            // --8<-- [start:set-in]
            ConformLoad load = ds.conformLoads().get(0);
            Instance today = ds.instance(Profiles.SSH);
            Instance tomorrow = ds.newFile(NewFile.of(Profiles.SSH).withName("tomorrow.xml"));

            load.set("p", 99, tomorrow);

            assertEquals(List.of(new CimObject.Given(today, 1.0), new CimObject.Given(tomorrow, 99.0)),
                    load.getAll("p"));
            assertEquals(1, load.p()); // the first file counts
            assertEquals(1, ds.conflicts().size());
            // --8<-- [end:set-in]
        }
    }

    @Test
    void remove() {
        // --8<-- [start:remove]
        var day = folder.resolveSibling("MicroGrid-Type3").resolve("IGMs");
        try (var ds = Cgmes3Dataset.read(
                day.resolve("20171002T0930Z_ENTSO-E_EQ_BD_2.xml"),
                day.resolve("20210422T2230Z_1D_BE_EQ_001.xml"),
                day.resolve("20210423T0830Z_1D_BE_SSH_001.xml"))) { // 8:30
            ConformLoad load = ds.conformLoad("cb459405-cc14-4215-a45c-416789205904");
            assertEquals(200, load.p());

            ds.remove(ds.instance(Profiles.SSH));
            assertFalse(load.hasP());

            ds.add(day.resolve("20210423T0930Z_1D_BE_SSH_001.xml")); // 9:30
            assertEquals(195, load.p());
        }
        // --8<-- [end:remove]
    }
}
