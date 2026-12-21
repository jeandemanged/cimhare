// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

/**
 * Number of values allowed in one profile.
 *
 * @param min lower bound
 * @param max upper bound, {@link #UNBOUNDED} if there is none
 */
public record Multiplicity(int min, int max) {
    /** The upper bound when there is none. */
    public static final int UNBOUNDED = -1;

    /** At least one value is required. */
    public boolean isMandatory() {
        return min > 0;
    }
    /** More than one value is allowed. */
    public boolean isMany() {
        return max != 1;
    }
    @Override
    public String toString() {
        return min + ".." + (max == UNBOUNDED ? "n" : Integer.toString(max));
    }
}
