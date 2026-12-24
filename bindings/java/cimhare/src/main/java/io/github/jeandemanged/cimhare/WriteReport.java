// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.util.List;

/**
 * What a write did.
 *
 * @param files the files written, in order
 * @param missing references that neither their file nor a file it depends on defines
 * @param notLoaded ids of models that files written depend on but no loaded file has; references that could be in them
 *     are not reported
 * @param stale files not written that still name a replaced header id
 */
public record WriteReport(List<Written> files, List<Missing> missing, List<String> notLoaded, List<Instance> stale) {
    /**
     * One file written.
     *
     * @param file the file of the dataset
     * @param name its name in the directory or zip
     * @param id model id written; null without a header
     * @param supersedes the model id it replaces, if it got a new header; otherwise null. For a difference model, the
     *     one that it starts from
     * @param newHeader whether it got a new header
     */
    public record Written(Instance file, String name, String id, String supersedes, boolean newHeader) {}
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
