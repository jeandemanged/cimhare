// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare.cgmes3.tutorial;

// --8<-- [start:imports]
import io.github.jeandemanged.cimhare.*;
import io.github.jeandemanged.cimhare.cgmes3.*;
// --8<-- [end:imports]
import org.junit.jupiter.api.Test;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

import static org.junit.jupiter.api.Assertions.*;

/** Tutorial, chapter 1: docs/pages/tutorial/read.md shows the marked sections. */
class ReadTest extends MicroGrid {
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
            // --8<-- [end:files]

            // --8<-- [start:by-profile]
            Instance eq = ds.instance(Profiles.EQ);
            Instance ssh = ds.instance(Profiles.SSH);

            assertEquals("2021-03-25T15:30:00Z", ssh.header().scenarioTime());
            assertEquals(List.of(eq.header().id()), ssh.header().dependentOn());
            // --8<-- [end:by-profile]
        }
    }

    @Test
    void several() {
        // --8<-- [start:several]
        try (var ds = Cgmes3Dataset.read(folder.resolve("MicroGrid-BE-MAS"), folder.resolve("MicroGrid-NL-MAS"))) {
            var authorities = ds.instancesOf(Profiles.EQ).stream()
                    .map(eq -> eq.header().modelingAuthoritySet()).toList();
            assertEquals(List.of("http://elia.be/CGMES", "http://tennet.nl/CGMES"), authorities);

            assertThrows(IllegalArgumentException.class, () -> ds.instance(Profiles.EQ)); // which one?
        }
        // --8<-- [end:several]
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
    void repeated() throws IOException {
        String r = "<cim:ACLineSegment.r>5.203</cim:ACLineSegment.r>";
        String terminal = "<cim:TieFlow.Terminal rdf:resource=\"#_57ae9251-c022-4c67-a8eb-611ad54c963c\" />";
        String text = Files.readString(folder.resolve("MicroGrid-BE-MAS/20210325T1530Z_1D_BE_EQ_001.xml"))
                .replace(r, r + r.replace("5.203", "5.3"))
                .replace(terminal, terminal + terminal.replace("57ae9251-c022-4c67-a8eb-611ad54c963c",
                        "02a244ca-8bcb-4e25-8613-e948b8ba1f22"));
        var file = Input.of("EQ.xml", text.getBytes(StandardCharsets.UTF_8));
        // --8<-- [start:repeated]
        // an EQ file with two values of r in a line, and two terminals in a tie flow
        try (var ds = Cgmes3Dataset.read(ReadOptions.defaults(), List.of(file))) {
            ACLineSegment line = ds.acLineSegments().stream()
                    .filter(l -> l.r() == 5.203).findFirst().orElseThrow();
            assertEquals(List.of(5.203, 5.3), line.getAll("r").stream().map(CimObject.Given::value).toList());

            // the same for links
            TieFlow flow = ds.tieFlow("90c53a07-7065-4faa-b12a-f80185d56fa5");
            assertEquals(2, flow.getAll("Terminal").size());
            assertEquals(flow.terminal(), flow.getAll("Terminal").get(0).value());

            // a warning for each
            assertEquals(List.of("TooManyValues", "TooManyValues"),
                    ds.warnings().stream().map(Warning::kind).toList());
        }
        // --8<-- [end:repeated]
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

    @Test
    void alias() throws IOException {
        String good = Files.readString(folder.resolve("MicroGrid-BE-MAS/20210325T1530Z_1D_BE_EQ_001.xml"));
        String text = good.replace("http://iec.ch/TC57/CIM100#", "http://example.org/CIM#");
        var other = Input.of("EQ.xml", text.getBytes(StandardCharsets.UTF_8));
        // --8<-- [start:alias]
        var aliases = Map.of("http://example.org/CIM#", "http://iec.ch/TC57/CIM100#");
        var options = ReadOptions.defaults().withNamespaceAliases(aliases);

        try (var ds = Cgmes3Dataset.read(options, List.of(other))) {
            assertEquals(7, ds.acLineSegments().size());
        }
        // --8<-- [end:alias]
    }
}
