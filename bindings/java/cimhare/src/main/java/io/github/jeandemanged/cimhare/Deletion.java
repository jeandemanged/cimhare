// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.util.List;

/**
 * What a deletion would do.
 *
 * @param objects what would be deleted: the objects given, then the cascade
 * @param unlinked optional references to them, which would be removed
 * @param neededBy mandatory references to them from objects that stay: if there are any, the deletion is refused
 */
public record Deletion(CimObjects<CimObject> objects, List<Link> unlinked, List<Link> neededBy) {}
