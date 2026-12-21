// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.util.List;

/**
 * What a write did.
 *
 * @param fileCount files written
 * @param missing references that neither their file nor a file it depends on defines
 * @param stale files not written that still name a replaced header id
 */
public record WriteReport(long fileCount, List<Missing> missing, List<String> stale) {
    /**
     * A reference that reaches no object.
     *
     * @param file instance id of the file
     * @param object id of the object that refers
     * @param property id of the property
     * @param target id of the object referred to
     */
    public record Missing(int file, int object, int property, int target) {}
}
