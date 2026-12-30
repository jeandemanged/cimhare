// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.lang.foreign.Arena;
import java.lang.foreign.MemorySegment;
import java.lang.foreign.ValueLayout;
import java.util.Arrays;
import java.util.List;
import java.util.function.Function;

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
    /** Name of the named graph that the file is in, for {@link Dataset#query}: see {@link QueryOptions.Graphs}. */
    public Iri graphName(QueryOptions.Graphs graphs) {
        try (var arena = Arena.ofConfined()) {
            var out = arena.allocate(Native.STR);
            Native.invoke(Native.instance_graph_name, dataset.pointer(), id, graphs == QueryOptions.Graphs.FILES, out);
            return new Iri(Native.text(out));
        }
    }
    /** The same by default: the IRI of its model, or the name of the file as an IRI if it has none. */
    public Iri graphName() {
        return graphName(QueryOptions.Graphs.MODELS);
    }
    /**
     * Whether the file is no longer in the dataset, after {@link Dataset#remove}. It keeps its name and header, but
     * changing or writing it is an error.
     */
    public boolean isRemoved() {
        try (var arena = Arena.ofConfined()) {
            var out = arena.allocate(ValueLayout.JAVA_BOOLEAN);
            Native.invoke(Native.instance_is_removed, dataset.pointer(), id, out);
            return out.get(ValueLayout.JAVA_BOOLEAN, 0);
        }
    }
    <R> R describe(Function<MemorySegment, R> read) {
        try (var arena = Arena.ofConfined()) {
            var out = arena.allocate(Native.INSTANCE_INFO, 8);
            Native.invoke(Native.instance_describe, dataset.pointer(), id, out);
            return read.apply(out);
        }
    }
    /** Its profiles, from the header, or chosen by its content. */
    public List<Profile> profiles() {
        int[] ids = describe(s -> Native.idsAt(s, 16));
        return Arrays.stream(ids).mapToObj(p -> dataset.profiles().profile(p)).toList();
    }
    /** The model header; null if the file has none. */
    public Header header() {
        return describe(s -> Native.textAt(s, 32)) == null ? null : new Header(this);
    }
    /**
     * Adds an object to this file without defining it ({@code rdf:about}), as SSH adds to what EQ defines. Works when the
     * file that defines it is not loaded. Part of the open {@link Dataset#edit edit} of this thread, or a commit of its
     * own.
     */
    public CimObject describe(String iri, String className) {
        return dataset.change(e -> e.describe(this, iri, className));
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
