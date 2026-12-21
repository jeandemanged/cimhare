// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.util.Objects;

/**
 * An enumeration literal read with the dynamic API.
 *
 * @param literal local name with its enumeration, such as {@code PhaseCode.ABC}
 */
public record Literal(String literal) implements CimEnum {
    /** Checks the name. */
    public Literal {
        Objects.requireNonNull(literal);
    }
}
