// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

/** A change is refused. */
public class EditException extends CimhareException {
    private static final long serialVersionUID = 1L;

    /** With the message of the C library. */
    public EditException(String message) {
        super(message);
    }
}
