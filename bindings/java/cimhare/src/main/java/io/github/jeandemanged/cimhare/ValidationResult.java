// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

/**
 * Something that does not conform to a SHACL shape.
 *
 * @param object the object that was checked; null for the model of a header, or a value
 * @param iri IRI of what was checked
 * @param className name of its class; null for none
 * @param property the property, such as {@code ACLineSegment.r}; longer paths are written as in SPARQL. Null if it is
 *         about the object itself
 * @param propertyIri IRI of the property; null for a longer path
 * @param value the value that does not conform, as in a {@link Row}; null if it is about how many there are
 * @param severity {@code Violation}, {@code Warning} or {@code Info}, or the IRI of another one
 * @param message the message of the shape
 * @param expected what the constraint expects, such as {@code at least 1 needed, has 0}. Messages of shapes often leave
 *         it out
 * @param constraint the constraint of SHACL, such as {@code MinCount}
 * @param shape IRI of the shape
 * @param shapeName name of the shape
 * @param shapeFile name of the file with the shape
 * @param instance the file with the object: of several, the one that defines it; null for none
 */
public record ValidationResult(CimObject object, String iri, String className, String property, String propertyIri,
        Object value, String severity, String message, String expected, String constraint, String shape, String shapeName,
        String shapeFile, Instance instance) {}
