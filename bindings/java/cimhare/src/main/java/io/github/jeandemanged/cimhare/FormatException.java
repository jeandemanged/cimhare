// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

/** The content of a file is wrong, or cannot be written in the format. */
public class FormatException extends CimhareException {
    private static final long serialVersionUID = 1L;

    /** With the message of the C library. */
    public FormatException(String message) {
        super(message);
    }
}
