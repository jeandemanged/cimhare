// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

/**
 * A reference from an object to another.
 *
 * @param object the object that refers
 * @param property the property
 * @param target the object referred to
 */
public record Link(CimObject object, PropertyInfo property, CimObject target) {}
