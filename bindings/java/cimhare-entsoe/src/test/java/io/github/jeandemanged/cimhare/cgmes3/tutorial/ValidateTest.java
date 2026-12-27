// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare.cgmes3.tutorial;

import io.github.jeandemanged.cimhare.*;
import io.github.jeandemanged.cimhare.cgmes3.*;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Duration;
import java.util.List;

import static org.junit.jupiter.api.Assertions.*;

/** Tutorial, chapter 9: docs/pages/tutorial/validate.md. */
class ValidateTest extends MicroGrid {
    @Test
    void validate() {
        try (var ds = belgium()) {
            // --8<-- [start:validate]
            Report report = ds.validate();

            List<ValidationResult> violations = report.results().stream()
                    .filter(r -> r.severity().equals("Violation"))
                    .toList();
            assertEquals(17, violations.size());
            for (ValidationResult r : violations) {
                assertEquals("IdentifiedObject.mRID-cardinality", r.shapeName());
                assertEquals(ds.instance("SSH"), r.instance());
            }
            // --8<-- [end:validate]
        }
    }

    @Test
    void mistake() {
        try (var ds = belgium()) {
            // --8<-- [start:mistake]
            ACLineSegment line = ds.acLineSegments().get(0);
            line.setR(-1);

            List<ValidationResult> found = ds.validate().results().stream()
                    .filter(r -> "ACLineSegment.r".equals(r.property()))
                    .toList();

            assertEquals(1, found.size());
            ValidationResult result = found.get(0);
            assertEquals(line, result.object());
            assertEquals(-1.0, result.value());
            assertEquals("Violation", result.severity());
            assertEquals("The value is negative.", result.message());
            assertEquals("must be at least 0.0", result.expected());
            assertEquals("C:452:EQ:ACLineSegment.r:valueRange", result.shapeName());
            assertEquals(ds.instance("EQ"), result.instance());
            // --8<-- [end:mistake]
        }
    }

    @Test
    void scope() {
        try (var ds = belgium()) {
            // --8<-- [start:scope]
            Report report = ds.validate();

            // Belgium and the boundary: no merged model
            List<String> scopes = report.runs().stream().map(ShapeRun::scope).distinct().sorted().toList();
            assertEquals(List.of("instance", "model"), scopes);

            // what could not be checked
            assertFalse(report.conforms());
            assertEquals(1, report.notRun().size());
            assertEquals("sh:length is not a constraint of SHACL", report.notRun().get(0).reason());
            // --8<-- [end:scope]
        }
    }

    @Test
    void choose() {
        try (var ds = belgium()) {
            // --8<-- [start:choose]
            var options = ValidateOptions.defaults()
                    .withSeverity(ValidateOptions.Severity.VIOLATION)
                    .withLimit(5);
            Report report = ds.validate(Cgmes3Dataset.shapes(), options);

            assertEquals(5, report.results().size()); // of 17 for this rule
            assertTrue(report.results().stream().allMatch(r -> r.severity().equals("Violation")));
            List<String> reasons = report.notRun().stream().map(NotRun::reason).toList();
            assertTrue(reasons.contains("stopped at the limit of 5 results: there are more"));
            // --8<-- [end:choose]
        }
    }

    @Test
    void turtle(@TempDir Path folder) throws IOException {
        try (var ds = belgium()) {
            // --8<-- [start:turtle]
            Report report = ds.validate();
            report.writeTurtle(folder.resolve("report.ttl"));

            String text = Files.readString(folder.resolve("report.ttl"));
            assertTrue(text.contains("a sh:ValidationReport"));
            // --8<-- [end:turtle]
        }
    }

    @Test
    void own() {
        var folder = ENTSOE.resolveSibling("docs/examples");
        try (var ds = belgium()) {
            // --8<-- [start:own]
            Shapes shapes = Shapes.load(folder.resolve("line-length.ttl"));
            var together = ValidateOptions.defaults().withScope(ValidateOptions.Scope.TOGETHER);
            Report report = ds.validate(shapes, together);

            List<Object> lengths = report.results().stream().map(ValidationResult::value).sorted().toList();
            assertEquals(List.of(45.0, 100.0), lengths);
            assertTrue(report.notRun().isEmpty()); // every rule ran
            // --8<-- [end:own]
        }
    }

    @Test
    void sparql() {
        var folder = ENTSOE.resolveSibling("docs/examples");
        try (var ds = belgium()) {
            // --8<-- [start:sparql]
            Shapes shapes = Shapes.load(folder.resolve("resistance.ttl"));
            var options = ValidateOptions.defaults()
                    .withScope(ValidateOptions.Scope.TOGETHER)
                    .withTimeout(Duration.ofMinutes(1));
            Report report = ds.validate(shapes, options);

            assertEquals(1, report.results().size());
            assertEquals("The resistance 0.24 is more than a tenth of the reactance 2.", report.results().get(0).message());
            // --8<-- [end:sparql]
        }
    }
}
