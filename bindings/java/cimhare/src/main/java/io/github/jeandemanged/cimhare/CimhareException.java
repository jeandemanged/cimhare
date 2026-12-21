// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

/** A failure in cimhare that is not a wrong argument, an unknown name or a file that cannot be read. */
public class CimhareException extends RuntimeException {
    private static final long serialVersionUID = 1L;

    /** With the message of the C library. */
    public CimhareException(String message) {
        super(message);
    }
}
