// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.util.List;

/**
 * A property for which files give different values.
 *
 * @param object the object the files disagree on
 * @param property the property
 * @param files the files that have a value, the one that counts first
 */
public record Conflict(CimObject object, PropertyInfo property, List<Instance> files) {}
