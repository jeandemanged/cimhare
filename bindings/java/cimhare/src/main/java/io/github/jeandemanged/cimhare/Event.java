// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.util.List;

/**
 * What listeners get after each commit, undo and redo.
 *
 * @param kind commit, undo or redo
 * @param number the commit it concerns
 * @param message its message; null if none
 * @param changes the changes; for an undo, the reverse ones
 */
public record Event(Kind kind, long number, String message, List<Change> changes) {
    /** What happened. */
    public enum Kind {
        /** A commit. */
        COMMIT,
        /** An undo. */
        UNDO,
        /** A redo. */
        REDO
    }
}
