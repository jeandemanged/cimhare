// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare.cgmes3.tutorial;

import io.github.jeandemanged.cimhare.cgmes3.Cgmes3Dataset;
import org.junit.jupiter.api.BeforeAll;
import org.junit.jupiter.api.io.TempDir;

import java.nio.file.Files;
import java.nio.file.Path;

import static org.junit.jupiter.api.Assumptions.assumeTrue;

/** What the examples of the documentation share. */
abstract class MicroGrid {
    static final Path ENTSOE = Path.of(System.getProperty("entsoe"));
    /** The MicroGrid base case of the CGMES 3.0 conformity models. */
    static final Path folder = ENTSOE.resolve("conformity/3.0/casv3/"
            + "CGMES_ConformityAssessmentScheme_TestConfigurations_v3-0-3/v3.0/MicroGrid/MicroGid-BaseCase");
    /** An empty folder to write to. */
    @TempDir
    Path out;

    @BeforeAll
    static void data() {
        assumeTrue(Files.exists(folder), "no test data: run ENTSOE/fetch");
    }

    /** Belgium and the boundary, as chapter 1 reads them. */
    static Cgmes3Dataset belgium() {
        return Cgmes3Dataset.read(folder.resolve("MicroGrid-BE-MAS"), folder.resolve("MicroGrid-BD-MAS"));
    }
}
