// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.util.List;

/**
 * What {@link Dataset#apply} did.
 *
 * @param instances the files that the differences are for
 * @param conflicts what did not fit, with {@link ReadOptions#ignoreConflicts}
 */
public record Applied(List<Instance> instances, List<DifferenceConflict> conflicts) {}
