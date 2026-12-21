// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

/** What a resource of a profile is for, after the W3C Profiles Vocabulary. */
public enum Role {
    /** The terms the profile uses: its RDFS. */
    VOCABULARY,
    /** Rules that data must follow, such as SHACL shapes. */
    CONSTRAINTS,
    /** What to run to check that data conforms. */
    VALIDATION,
    /** The document that specifies the profile. */
    SPECIFICATION,
    /** Advice on using the profile. */
    GUIDANCE,
    /** A schema of the data. */
    SCHEMA,
    /** Example data. */
    EXAMPLE,
    /** A mapping to or from another vocabulary. */
    MAPPING,
    /** Another role, or none: see {@link ResourceInfo#roleIri()}. */
    OTHER
}
