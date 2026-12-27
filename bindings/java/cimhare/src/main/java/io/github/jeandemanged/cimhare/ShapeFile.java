// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

/**
 * A file with SHACL shapes.
 *
 * @param name file name
 * @param iri IRI of its version; null if it gives none
 * @param profile keyword of the profile that it is for, such as {@code SSH}; null if it is not for one
 */
public record ShapeFile(String name, String iri, String profile) {}
