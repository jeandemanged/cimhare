// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.util.List;

/**
 * A shape file that ran on some files of the dataset.
 *
 * @param shapeFile name of the shape file
 * @param scope {@code instance}, {@code model} for the files of one operator, {@code merged} for the model of several,
 *         or {@code together}
 * @param instances what it ran on
 * @param resultCount number of results
 */
public record ShapeRun(String shapeFile, String scope, List<Instance> instances, long resultCount) {}
