// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

/**
 * What was repaired or looked odd while reading.
 *
 * @param kind short name of the kind
 * @param file the file
 * @param message what happened
 * @param count how many times
 * @param line first line where it happened; 0 if unknown
 */
public record Warning(String kind, String file, String message, long count, int line) {}
