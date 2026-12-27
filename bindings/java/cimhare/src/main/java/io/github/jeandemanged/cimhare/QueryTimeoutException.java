// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

/** A SPARQL query took longer than {@link QueryOptions#timeout}. */
public class QueryTimeoutException extends QueryException {
    private static final long serialVersionUID = 1L;

    /** With the message of the C library. */
    public QueryTimeoutException(String message) {
        super(message);
    }
}
