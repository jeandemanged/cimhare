// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

/** One file of a dataset. Get them from {@link Dataset#instances} or {@link Dataset#newFile}. */
public final class Instance {
    private final Dataset dataset;
    private final int id;
    private final String name;

    Instance(Dataset dataset, int id, String name) {
        this.dataset = dataset;
        this.id = id;
        this.name = name;
    }
    int id() {
        return id;
    }
    /** The dataset. */
    public Dataset dataset() {
        return dataset;
    }
    /** Path of the file; for a file in a zip, {@code grid.zip/EQ.xml}. */
    public String name() {
        return name;
    }
    @Override
    public boolean equals(Object o) {
        return o instanceof Instance i && i.id == id && i.dataset.equals(dataset);
    }
    @Override
    public int hashCode() {
        return id;
    }
    @Override
    public String toString() {
        return "Instance " + name;
    }
}
