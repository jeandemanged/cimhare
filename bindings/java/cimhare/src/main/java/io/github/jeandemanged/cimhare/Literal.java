// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.util.Objects;

/**
 * An enumeration literal read with the dynamic API.
 *
 * @param literal local name with its enumeration, such as {@code PhaseCode.ABC}
 * @param iri full IRI; null if it was not read from a dataset. Two with the same name are equal, whatever their IRIs
 */
public record Literal(String literal, String iri) implements CimEnum {
    /** Checks the name. */
    public Literal {
        Objects.requireNonNull(literal);
    }
    /** For a value to set or to compare with. */
    public Literal(String literal) {
        this(literal, null);
    }
    @Override
    public boolean equals(Object other) {
        return other instanceof Literal l && literal.equals(l.literal);
    }
    @Override
    public int hashCode() {
        return literal.hashCode();
    }
}
