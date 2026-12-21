// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.time.Instant;

/**
 * One commit of the journal.
 *
 * @param number 1, 2, … for the life of the dataset; never used twice
 * @param time when, in UTC
 * @param message the commit message; null if none
 * @param isLoad whether it read files ({@code ReadOptions.record})
 * @param changeCount number of changes
 */
public record Commit(long number, Instant time, String message, boolean isLoad, long changeCount) {}
