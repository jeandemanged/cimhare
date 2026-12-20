// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

/** An enumeration literal: {@link Literal}, or a generated enum constant. */
public interface CimEnum {
    /** Local name of the literal with its enumeration, as the files have it: {@code UnitSymbol.s}. */
    String literal();

    /** The literal alone: {@code s}. */
    default String cimName() {
        String l = literal();
        return l.substring(l.lastIndexOf('.') + 1);
    }
}
