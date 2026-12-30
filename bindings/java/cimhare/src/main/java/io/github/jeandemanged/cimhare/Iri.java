// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.util.Objects;

/**
 * The IRI of something that is not an object, such as a class, a property or a model.
 *
 * @param value the IRI
 */
public record Iri(String value) {
    /** Checks that there is one. */
    public Iri {
        Objects.requireNonNull(value);
    }
    /** For IRIs, and for the labels of nodes without one, which stay text. */
    static Object of(String text) {
        return text.startsWith("_:") ? text : new Iri(text);
    }
    /** The IRI. */
    @Override
    public String toString() {
        return value;
    }
}
