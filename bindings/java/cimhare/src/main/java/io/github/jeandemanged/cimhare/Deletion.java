// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

/**
 * What a deletion would do.
 *
 * @param deleted what would be deleted
 * @param refusing what needs a deleted object and stops the deletion; empty if it can go ahead
 */
public record Deletion(CimObjects<CimObject> deleted, CimObjects<CimObject> refusing) {}
