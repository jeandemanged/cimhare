// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.io.BufferedReader;
import java.io.IOException;
import java.io.InputStreamReader;
import java.io.UncheckedIOException;
import java.lang.invoke.MethodHandle;
import java.lang.invoke.MethodHandles;
import java.lang.invoke.MethodType;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.NoSuchElementException;
import java.util.Optional;
import java.util.concurrent.ConcurrentHashMap;

/**
 * What the classes made by {@code cimhare codegen} need of cimhare. Applications have no use for it, and it can change
 * with any version: generate the classes again then.
 */
public final class GeneratedCode {
    private static final MethodType MAKE = MethodType.methodType(void.class, CimObject.class);

    private final MethodHandles.Lookup lookup;
    private final String directory, setName;
    private final String[] profileFiles;
    private volatile ProfileSet profiles;
    private Shapes shapes;

    /**
     * The classes of a package.
     *
     * @param lookup of a class of the package
     * @param setName name of the profile set
     * @param profileFiles RDFS files among the resources of the package, in {@code profiles/}
     */
    public GeneratedCode(MethodHandles.Lookup lookup, String setName, String... profileFiles) {
        this.lookup = lookup;
        this.directory = lookup.lookupClass().getPackageName().replace('.', '/');
        this.setName = setName;
        this.profileFiles = profileFiles.clone();
    }

    /** The profiles that came with the code, read the first time. */
    public ProfileSet profileSet() {
        var p = profiles;
        if (p != null) return p;
        synchronized (this) {
            if (profiles == null) profiles = load();
            return profiles;
        }
    }
    /** The SHACL shapes that came with the code, in {@code shapes.zip}, read the first time. */
    public synchronized Shapes shapes() {
        if (shapes != null) return shapes;
        var resource = directory + "/shapes.zip";
        try (var in = lookup.lookupClass().getClassLoader().getResourceAsStream(resource)) {
            if (in == null) throw new NoSuchElementException("no resource " + resource);
            shapes = Shapes.load(List.of(Input.of("shapes.zip", in.readAllBytes()))).share();
            return shapes;
        } catch (IOException e) {
            throw new UncheckedIOException(e);
        }
    }
    /** Copies the profiles to a temporary directory, to read them through the disk cache. */
    private ProfileSet load() {
        if (profileFiles.length == 0)
            throw new IllegalStateException("generated without its profiles: read with a ProfileSet");
        var loader = lookup.lookupClass().getClassLoader();
        try {
            var dir = Files.createTempDirectory("cimhare-profiles");
            try {
                for (var f : profileFiles) {
                    var resource = directory + "/profiles/" + f;
                    try (var in = loader.getResourceAsStream(resource)) {
                        if (in == null) throw new NoSuchElementException("no resource " + resource);
                        Files.copy(in, dir.resolve(f));
                    }
                }
                return ProfileSet.load(setName, true, dir);
            } finally {
                try (var listed = Files.list(dir)) {
                    for (var f : listed.toList()) Files.deleteIfExists(f);
                }
                Files.deleteIfExists(dir);
            }
        } catch (IOException e) {
            throw new UncheckedIOException(e);
        }
    }

    /** Throws {@link CimhareException} if the profiles of the dataset do not match the code. */
    public void check(Dataset dataset) {
        bind(dataset);
    }
    /** A property by its number in the generated code. */
    public PropertyInfo property(CimObject object, int number) {
        var b = object.dataset().binding();
        return (b != null && b.code == this ? b : bind(object.dataset())).properties[number];
    }

    /** The properties and classes of the code in the profiles of a dataset, resolved and checked the first time. */
    Binding bind(Dataset dataset) {
        var b = dataset.binding();
        if (b != null && b.code == this) return b;
        synchronized (dataset.profiles()) {
            b = dataset.binding();
            if (b != null && b.code == this) return b;
            b = new Binding(this, dataset.profiles());
            dataset.setBinding(b);
            return b;
        }
    }

    static final class Binding {
        private final GeneratedCode code;
        private final ProfileSet set;
        private final PropertyInfo[] properties;
        private final Map<Integer, MethodHandle> makers = new ConcurrentHashMap<>();
        private final Map<Integer, Optional<MethodHandle>> found = new ConcurrentHashMap<>();

        private Binding(GeneratedCode code, ProfileSet set) {
            this.code = code;
            this.set = set;
            var resolved = new ArrayList<PropertyInfo>();
            var problems = new ArrayList<String>();
            var anchor = code.lookup.lookupClass();
            var table = code.directory + "/cimhare-model.tsv";
            // lines: C, class name, IRI; or P, class IRI, property IRI, kind, many. Properties are numbered in order.
            try (var in = anchor.getClassLoader().getResourceAsStream(table)) {
                if (in == null) throw new IllegalStateException("no resource " + table);
                var reader = new BufferedReader(new InputStreamReader(in, StandardCharsets.UTF_8));
                for (var line = reader.readLine(); line != null; line = reader.readLine()) {
                    var f = line.split("\t");
                    if (f[0].equals("C")) {
                        try {
                            int c = set.classId(f[2]);
                            var cls = Class.forName(anchor.getPackageName() + "." + f[1], true, anchor.getClassLoader());
                            makers.put(c, code.lookup.findConstructor(cls, MAKE));
                        } catch (NoSuchElementException e) {
                            problems.add("no class " + f[2]);
                        }
                        continue;
                    }
                    PropertyInfo p = null;
                    try {
                        p = set.property(set.classId(f[1]), f[2]);
                        if (!p.valueType().name().equals(f[3]) || p.isMany() != Boolean.parseBoolean(f[4]))
                            problems.add(f[2] + " is " + p.valueType() + (p.isMany() ? " many" : "") + ", not " + f[3]
                                    + (f[4].equals("true") ? " many" : ""));
                    } catch (NoSuchElementException e) {
                        problems.add("no property " + f[2]);
                    }
                    resolved.add(p);
                }
            } catch (IOException e) {
                throw new UncheckedIOException(e);
            } catch (ReflectiveOperationException e) {
                throw new IllegalStateException(e);
            }
            if (!problems.isEmpty())
                throw new CimhareException("the profiles do not match the generated code: "
                        + String.join("; ", problems.subList(0, Math.min(20, problems.size()))));
            properties = resolved.toArray(PropertyInfo[]::new);
        }

        boolean isOf(GeneratedCode other) {
            return code == other;
        }
        /** The object as the generated class of its class, or of the nearest superclass that has one. */
        CimObject type(CimObject plain, int c) {
            if (c == Native.NONE) return plain;
            var make = found.computeIfAbsent(c, this::find);
            if (make.isEmpty()) return plain;
            try {
                return (CimObject) make.get().invoke(plain);
            } catch (RuntimeException | Error e) {
                throw e;
            } catch (Throwable t) {
                throw new IllegalStateException(t);
            }
        }
        private Optional<MethodHandle> find(int classId) {
            var own = makers.get(classId);
            if (own != null) return Optional.of(own);
            return set.classInfo(classId).superclasses().stream().map(c -> makers.get(c.id())).filter(m -> m != null)
                    .findFirst();
        }
    }
}
