// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.lang.foreign.Arena;
import java.lang.foreign.MemorySegment;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.stream.IntStream;

import static java.lang.foreign.ValueLayout.*;

/**
 * Imported profiles: classes, properties and enumerations. Made from RDFS files with {@link #load}. Its descriptions
 * ({@link ClassInfo}, {@link PropertyInfo}, …) are made once, when first asked for.
 */
public final class ProfileSet implements AutoCloseable {
    final Handle handle;
    private final Map<String, Integer> classes = new ConcurrentHashMap<>();
    private final Map<Integer, Map<String, PropertyInfo>> properties = new ConcurrentHashMap<>();
    private final Map<Integer, PropertyInfo> byId = new ConcurrentHashMap<>();
    private final Map<Integer, ClassInfo> classInfos = new ConcurrentHashMap<>();
    private final Map<Integer, Profile> profileInfos = new ConcurrentHashMap<>();
    private final Map<Integer, EnumInfo> enumInfos = new ConcurrentHashMap<>();
    private final Map<Integer, LiteralInfo> literalInfos = new ConcurrentHashMap<>();
    private final Map<Integer, ResourceInfo> resourceInfos = new ConcurrentHashMap<>();

    ProfileSet(MemorySegment pointer) {
        this.handle = Handle.of(this, pointer, Native.profiles_free);
    }

    /** Imports RDFS files or directories as one profile set, through the disk cache. */
    public static ProfileSet load(Path... paths) {
        return load(null, true, paths);
    }
    /** Imports RDFS files or directories; {@code name} may be null, {@code cache} uses the disk cache. */
    public static ProfileSet load(String name, boolean cache, Path... paths) {
        try (var arena = Arena.ofConfined()) {
            var out = arena.allocate(ADDRESS);
            Native.invoke(Native.profiles_load, Native.str(arena, name), Native.strs(arena, paths), (long) paths.length,
                    cache, out);
            return new ProfileSet(out.get(ADDRESS, 0));
        }
    }

    /**
     * Imports RDFS files carried as resources, such as those of a generated package: they are copied to a temporary
     * directory, read through the disk cache, and deleted.
     */
    public static ProfileSet fromResources(ClassLoader loader, String directory, String name, String... files) {
        try {
            var dir = java.nio.file.Files.createTempDirectory("cimhare-profiles");
            try {
                for (var f : files) {
                    try (var in = loader.getResourceAsStream(directory + "/" + f)) {
                        if (in == null) throw new java.util.NoSuchElementException("no resource " + directory + "/" + f);
                        java.nio.file.Files.copy(in, dir.resolve(f));
                    }
                }
                return load(name, true, dir);
            } finally {
                try (var listed = java.nio.file.Files.list(dir)) {
                    for (var f : listed.toList()) java.nio.file.Files.deleteIfExists(f);
                }
                java.nio.file.Files.deleteIfExists(dir);
            }
        } catch (java.io.IOException e) {
            throw new java.io.UncheckedIOException(e);
        }
    }

    MemorySegment pointer() {
        return handle.get();
    }

    /** Number of classes; class ids go from 0 to this. */
    public int classCount() {
        return (int) Native.raw(Native.class_count, pointer());
    }
    /** Id of a class by local name, or by IRI if several have that local name. */
    public int classId(String name) {
        return classes.computeIfAbsent(name, n -> Native.lookup(Native.class_, pointer(), n));
    }

    /** The profiles of the set. */
    public List<Profile> profiles() {
        int n = (int) Native.raw(Native.profile_count, pointer());
        return profiles(IntStream.range(0, n).toArray());
    }
    /** A profile by URI, or by keyword ({@code EQ}) if one profile has it. */
    public Profile profile(String name) {
        return profile(Native.lookup(Native.profile, pointer(), name));
    }
    /** All classes, described. */
    public List<ClassInfo> classInfos() {
        return classInfos(IntStream.range(0, classCount()).toArray());
    }
    /** A class by local name, or by IRI if several have that local name. */
    public ClassInfo classInfo(String name) {
        return classInfo(classId(name));
    }
    /** A class by id. */
    public ClassInfo classInfo(int classId) {
        return classInfos.computeIfAbsent(classId, c -> new ClassInfo(this, c));
    }
    /** All enumerations. */
    public List<EnumInfo> enumerations() {
        int n = (int) Native.raw(Native.enumeration_count, pointer());
        var all = new ArrayList<EnumInfo>(n);
        for (int i = 0; i < n; i++) all.add(enumInfo(i));
        return List.copyOf(all);
    }
    /** An enumeration by local name or IRI. */
    public EnumInfo enumeration(String name) {
        return enumInfo(Native.lookup(Native.enumeration, pointer(), name));
    }

    /** A property of a class, its own or inherited, by short name ({@code r}), local name or IRI. */
    public PropertyInfo property(int classId, String name) {
        return properties.computeIfAbsent(classId, c -> new ConcurrentHashMap<>()).computeIfAbsent(name, n -> {
            try (var arena = Arena.ofConfined()) {
                var out = arena.allocate(JAVA_INT);
                Native.invoke(Native.property, pointer(), classId, Native.str(arena, n), out);
                return property(out.get(JAVA_INT, 0));
            }
        });
    }
    /** A property of a class by name. */
    public PropertyInfo property(String className, String name) {
        return property(classId(className), name);
    }
    /** A property by id. */
    public PropertyInfo property(int id) {
        return byId.computeIfAbsent(id, i -> new PropertyInfo(this, i));
    }

    Profile profile(int id) {
        return profileInfos.computeIfAbsent(id, i -> new Profile(this, i));
    }
    EnumInfo enumInfo(int id) {
        return enumInfos.computeIfAbsent(id, i -> new EnumInfo(this, i));
    }
    ResourceInfo resourceInfo(int id) {
        return resourceInfos.computeIfAbsent(id, i -> new ResourceInfo(this, i));
    }
    LiteralInfo literalInfo(int id) {
        return literalInfos.computeIfAbsent(id, i -> new LiteralInfo(this, i));
    }
    List<Profile> profiles(int[] ids) {
        return Arrays.stream(ids).mapToObj(this::profile).toList();
    }
    List<ClassInfo> classInfos(int[] ids) {
        return Arrays.stream(ids).mapToObj(this::classInfo).toList();
    }
    List<PropertyInfo> propertyInfos(int[] ids) {
        return Arrays.stream(ids).mapToObj(this::property).toList();
    }
    List<LiteralInfo> literalInfos(int[] ids) {
        return Arrays.stream(ids).mapToObj(this::literalInfo).toList();
    }

    /** Frees the C memory. Datasets read with it keep their own. */
    @Override
    public void close() {
        handle.close();
    }
}
