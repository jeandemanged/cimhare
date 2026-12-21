// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

/** How a profile uses a class. */
public enum ClassUsage {
    /** Files define objects of this class. */
    CONCRETE,
    /** Files add properties to objects defined in another profile. */
    EXTENDED,
    /** Only a superclass or a reference target. */
    ABSTRACT
}
