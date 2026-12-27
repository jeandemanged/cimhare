// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

/** A SPARQL query is not valid or not supported, or its evaluation failed. */
public class QueryException extends CimhareException {
    private static final long serialVersionUID = 1L;

    /** With the message of the C library. */
    public QueryException(String message) {
        super(message);
    }
}
