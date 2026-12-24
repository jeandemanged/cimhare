// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.lang.foreign.Arena;
import java.lang.foreign.MemorySegment;
import java.lang.ref.Reference;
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

    /** Same for all handles of one set: that of the user and those of the datasets read with it. */
    private final Object identity;
    private final List<String> diagnostics;

    ProfileSet(MemorySegment pointer, ProfileSet same) {
        this.identity = same == null ? new Object() : same.identity;
        this.handle = new Handle(pointer, Native.profiles_free);
        if (same != null) {
            this.diagnostics = same.diagnostics; // the C library only tells the set that was loaded
        } else {
            try (var arena = Arena.ofConfined()) {
                this.diagnostics = Native.textsAt(describe(arena), 16);
            }
        }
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
            return new ProfileSet(out.get(ADDRESS, 0), null);
        }
    }

    /** The name given to {@link #load}, or the first path. */
    public String name() {
        try (var arena = Arena.ofConfined()) {
            return Native.textAt(describe(arena), 0);
        } finally {
            Reference.reachabilityFence(this); // the text is in its memory
        }
    }
    /** Quirks of the RDFS files that were repaired. */
    public List<String> diagnostics() {
        return diagnostics;
    }
    private MemorySegment describe(Arena arena) {
        var out = arena.allocate(Native.PROFILES_INFO, 8);
        Native.invoke(Native.profiles_describe, pointer(), out);
        return out;
    }

    boolean same(ProfileSet other) {
        return other.identity == identity;
    }
    MemorySegment pointer() {
        return handle.get();
    }

    private int classCount() {
        return (int) Native.raw(Native.class_count, pointer());
    }
    int classId(String name) {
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
    ClassInfo classInfo(int classId) {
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

    PropertyInfo property(int classId, String name) {
        return properties.computeIfAbsent(classId, c -> new ConcurrentHashMap<>()).computeIfAbsent(name, n -> {
            try (var arena = Arena.ofConfined()) {
                var out = arena.allocate(JAVA_INT);
                Native.invoke(Native.property, pointer(), classId, Native.str(arena, n), out);
                return property(out.get(JAVA_INT, 0));
            }
        });
    }
    /** A property of a class, its own or inherited, by short name ({@code r}), local name or IRI. */
    public PropertyInfo property(String className, String name) {
        return property(classId(className), name);
    }
    PropertyInfo property(int id) {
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
