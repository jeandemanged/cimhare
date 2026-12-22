// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.util.List;

/** Objects cannot be deleted, because others need them. */
public class DeleteRefusedException extends EditException {
    private static final long serialVersionUID = 1L;
    private final transient List<Link> neededBy;

    DeleteRefusedException(String message, List<Link> neededBy) {
        super(message);
        this.neededBy = List.copyOf(neededBy);
    }
    /** The mandatory references that refuse the deletion. */
    public List<Link> neededBy() {
        return neededBy;
    }
}
