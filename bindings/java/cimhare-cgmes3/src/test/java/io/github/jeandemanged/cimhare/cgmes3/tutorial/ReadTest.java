// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare.cgmes3.tutorial;

// --8<-- [start:imports]
import io.github.jeandemanged.cimhare.*;
import io.github.jeandemanged.cimhare.cgmes3.*;
// --8<-- [end:imports]
import org.junit.jupiter.api.BeforeAll;
import org.junit.jupiter.api.Test;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.HashMap;
import java.util.List;

import static org.junit.jupiter.api.Assertions.*;
import static org.junit.jupiter.api.Assumptions.assumeTrue;

/** Tutorial, chapter 1: docs/pages/tutorial/read.md shows the marked sections. */
class ReadTest {
    static final Path ENTSOE = Path.of(System.getProperty("entsoe"));
    /** The MicroGrid base case of the CGMES 3.0 conformity models. */
    static final Path folder = ENTSOE.resolve("conformity/3.0/casv3/"
            + "CGMES_ConformityAssessmentScheme_TestConfigurations_v3-0-3/v3.0/MicroGrid/MicroGid-BaseCase");

    @BeforeAll
    static void data() {
        assumeTrue(Files.exists(folder), "no test data: run ENTSOE/fetch");
    }

    @Test
    void read() {
        // --8<-- [start:read]
        try (var ds = Cgmes3Dataset.read(folder.resolve("MicroGrid-BE-MAS"), folder.resolve("MicroGrid-BD-MAS"))) {
            assertEquals(8, ds.instances().size()); // files
            assertEquals(7, ds.acLineSegments().size());
        }
        // --8<-- [end:read]
    }

    @Test
    void values() {
        try (var ds = Cgmes3Dataset.read(folder.resolve("MicroGrid-BE-MAS"))) {
            // --8<-- [start:values]
            var r = new HashMap<String, Double>();
            for (var line : ds.acLineSegments()) r.put(line.name(), line.r());

            assertEquals(2.2, r.get("BE-Line_1"));
            // --8<-- [end:values]
        }
    }

    @Test
    void boundary() {
        // --8<-- [start:add]
        try (var ds = Cgmes3Dataset.read(folder.resolve("MicroGrid-BE-MAS"))) {
            assertEquals(14, ds.unresolved().size()); // referenced, but in no file

            ds.add(folder.resolve("MicroGrid-BD-MAS"));
            assertEquals(0, ds.unresolved().size());
        }
        // --8<-- [end:add]
    }

    @Test
    void files() {
        try (var ds = Cgmes3Dataset.read(folder.resolve("MicroGrid-BE-MAS"))) {
            // --8<-- [start:files]
            var keywords = ds.instances().stream()
                    .map(file -> file.profiles().stream().map(Profile::keyword).toList()).toList();
            assertEquals(List.of(List.of("DL"), List.of("EQ", "SC"), List.of("GL"), List.of("SSH"), List.of("SV"),
                    List.of("TP"), List.of("DY")), keywords);

            Instance eq = ds.instances().get(1), ssh = ds.instances().get(3);
            assertEquals("2021-03-25T15:30:00Z", ssh.header().scenarioTime());
            assertEquals(List.of(eq.header().id()), ssh.header().dependentOn());
            // --8<-- [end:files]
        }
    }

    @Test
    void mistakes() throws IOException {
        // --8<-- [start:mistakes]
        String good = Files.readString(folder.resolve("MicroGrid-BE-MAS/20210325T1530Z_1D_BE_EQ_001.xml"));
        String bad = good.replace("<cim:ACLineSegment.r>5.203<", "<cim:ACLineSegment.r>5,203<");
        var file = Input.of("EQ.xml", bad.getBytes(StandardCharsets.UTF_8));

        try (var ds = Cgmes3Dataset.read(ReadOptions.defaults(), List.of(file))) {
            Warning warning = ds.warnings().get(0);
            assertEquals("InvalidValue", warning.kind());
            assertEquals(295, warning.line());
        }
        // --8<-- [end:mistakes]

        // --8<-- [start:strict]
        var strict = ReadOptions.defaults().withStrict(true);
        assertThrows(FormatException.class, () -> Cgmes3Dataset.read(strict, List.of(file)));
        // --8<-- [end:strict]
    }

    @Test
    void core() {
        var rdfs = ENTSOE.resolve("profiles/cgmes-3.0/CGMES/RDFS");
        // --8<-- [start:core]
        try (var profiles = ProfileSet.load(rdfs);
             var ds = Dataset.read(profiles, folder.resolve("MicroGrid-BE-MAS"))) {
            var r = new HashMap<Object, Object>();
            for (var line : ds.objects("ACLineSegment")) r.put(line.get("name"), line.get("r"));

            assertEquals(2.2, r.get("BE-Line_1"));
        }
        // --8<-- [end:core]
    }
}
