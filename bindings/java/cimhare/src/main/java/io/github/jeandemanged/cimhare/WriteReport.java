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
public record WriteReport(int fileCount, List<Missing> missing, List<Instance> stale) {
    /**
     * A reference that reaches no object.
     *
     * @param file the file
     * @param object the object that refers
     * @param property the property
     * @param target the object referred to
     */
    public record Missing(Instance file, CimObject object, PropertyInfo property, CimObject target) {}
}
