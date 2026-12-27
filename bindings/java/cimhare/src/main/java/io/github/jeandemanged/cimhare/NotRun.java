// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

/**
 * Something that could not be checked.
 *
 * @param shapeFile name of the shape file; null if it is not about one
 * @param shape IRI of the shape; null if it is not about one
 * @param instance the file that is not checked; null if it is not about one
 * @param reason why
 */
public record NotRun(String shapeFile, String shape, Instance instance, String reason) {}
