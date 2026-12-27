// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare.cgmes3.tutorial;

import io.github.jeandemanged.cimhare.*;
import io.github.jeandemanged.cimhare.cgmes3.*;
import org.junit.jupiter.api.Test;

import java.util.List;

import static org.junit.jupiter.api.Assertions.*;

/** Tutorial, chapter 9: docs/pages/tutorial/validate.md. */
class ValidateTest extends MicroGrid {
    @Test
    void validate() {
        try (var ds = belgium()) {
            // --8<-- [start:validate]
            Report report = ds.validate();

            assertEquals(17, report.results().size());
            for (ValidationResult r : report.results()) {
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
            assertTrue(report.notRun().stream().anyMatch(n -> n.reason().equals("sh:sparql is not supported yet")));
            // --8<-- [end:scope]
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
}
