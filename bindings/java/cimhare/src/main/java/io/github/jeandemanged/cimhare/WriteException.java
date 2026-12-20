// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.util.List;

/** Nothing was written: references reach no object, and the check was {@link WriteOptions.Check#FAIL}. */
public class WriteException extends FormatException {
    private static final long serialVersionUID = 1L;
    private final transient List<WriteReport.Missing> missing;

    WriteException(String message, List<WriteReport.Missing> missing) {
        super(message);
        this.missing = List.copyOf(missing);
    }
    /** The references that reach no object. */
    public List<WriteReport.Missing> missing() {
        return missing;
    }
}
