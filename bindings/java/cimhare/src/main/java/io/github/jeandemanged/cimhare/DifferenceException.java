// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.util.List;

/** A difference model does not fit the model it changes. */
public class DifferenceException extends FormatException {
    private static final long serialVersionUID = 1L;
    private final transient List<DifferenceConflict> conflicts;

    DifferenceException(String message, List<DifferenceConflict> conflicts) {
        super(message);
        this.conflicts = List.copyOf(conflicts);
    }
    /** All that does not fit. */
    public List<DifferenceConflict> conflicts() {
        return conflicts;
    }
}
