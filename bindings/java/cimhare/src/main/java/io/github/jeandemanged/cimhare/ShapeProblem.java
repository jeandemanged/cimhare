// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

/**
 * Something in a shape file that cannot be checked.
 *
 * @param file file name
 * @param shape IRI of the shape; null for the whole file
 * @param reason what is wrong
 */
public record ShapeProblem(String file, String shape, String reason) {}
