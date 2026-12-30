// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.io.UncheckedIOException;
import java.lang.foreign.*;
import java.lang.invoke.MethodHandle;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.NoSuchElementException;

import static java.lang.foreign.ValueLayout.*;

/** The C library: its functions, struct layouts, and conversions. Every call into C goes through here. */
final class Native {
    private Native() {}

    static final int NONE = -1; // UINT32_MAX

    // statuses
    static final int OK = 0, ARGUMENT = 1, NOT_FOUND = 2, IO = 3, FORMAT = 4, EDIT = 5, QUERY = 7, TIMEOUT = 8;
    // value types
    static final int T_NONE = 0, T_FLOAT = 1, T_INTEGER = 2, T_BOOLEAN = 3, T_TEXT = 4, T_ENUMERATION = 5, T_OBJECT = 6,
            T_COMPOUND = 7, T_INVALID = 8, T_IRI = 9;

    static final StructLayout STR = MemoryLayout.structLayout(ADDRESS.withName("ptr"), JAVA_LONG.withName("len"));
    static final StructLayout IDS = STR;
    /** cimhare_value: type @0, boolean @4, object @8, class @12, number @16, integer @24, text @32, language @48, parts @64. */
    static final StructLayout VALUE = MemoryLayout.structLayout(
            JAVA_INT.withName("value_type"), JAVA_BOOLEAN.withName("boolean"), MemoryLayout.paddingLayout(3),
            JAVA_INT.withName("object"), JAVA_INT.withName("class_id"), JAVA_DOUBLE.withName("number"),
            JAVA_LONG.withName("integer"), STR.withName("text"), STR.withName("language"),
            ADDRESS.withName("part_names"), ADDRESS.withName("part_values"), JAVA_LONG.withName("part_count"));
    static final long OBJECT_INFO = 40, READ_OPTIONS = 56, APPLIED = 32, DIFFERENCE_CONFLICT = 96, INPUT = 32, ALIAS = 32, PROFILES_INFO = 32, CHECKPOINT_INFO = 32, PART = 112, WARNING = 64, WRITE_OPTIONS = 56, MISSING = 16,
            WRITE_REPORT = 64, WRITTEN = 64, INSTANCE_INFO = 176, CONFLICT = 24, LINK = 12, DELETION = 48, NEW_FILE = 144, COLUMN = 80, CLASS_INFO = 184, PROPERTY_INFO = 144, PROFILE_INFO = 208, RESOURCE_INFO = 136, ENUM_INFO = 64,
            LITERAL_INFO = 56, COMMIT = 48, CHANGE = 64,
            EVENT = 48, QUERY_OPTIONS = 32, RESULT_INFO = 48, RESULT_COLUMN = 32,
            SHAPES_INFO = 16, SHAPE_FILE = 48, VALIDATE_OPTIONS = 48, REPORT_INFO = 32, VALIDATION_RESULT = 344;

    private static final Linker LINKER = Linker.nativeLinker();
    private static final SymbolLookup LIB = load();

    private static SymbolLookup load() {
        String path = System.getProperty("cimhare.library");
        if (path == null) path = System.getenv("CIMHARE_LIBRARY");
        if (path != null) {
            if (!Files.exists(Path.of(path)))
                throw new UnsatisfiedLinkError("cimhare: no C library at " + path + " (cimhare.library, CIMHARE_LIBRARY)");
            return SymbolLookup.libraryLookup(Path.of(path), Arena.global());
        }
        Path bundled = bundled();
        if (bundled != null) return SymbolLookup.libraryLookup(bundled, Arena.global());
        System.loadLibrary("cimhare_c");
        return SymbolLookup.loaderLookup();
    }

    /** The C library that comes in the jar for this platform, copied to a temporary file; null if there is none. */
    private static Path bundled() {
        String os = System.getProperty("os.name").toLowerCase(java.util.Locale.ROOT);
        String arch = System.getProperty("os.arch").toLowerCase(java.util.Locale.ROOT);
        os = os.startsWith("windows") ? "windows" : os.startsWith("mac") ? "macos" : os.startsWith("linux") ? "linux" : os;
        arch = switch (arch) {
            case "amd64", "x86_64" -> "x86_64";
            case "aarch64", "arm64" -> "aarch64";
            default -> arch;
        };
        String file = System.mapLibraryName("cimhare_c");
        try (var in = Native.class.getResourceAsStream("/native/" + os + "-" + arch + "/" + file)) {
            if (in == null) return null;
            Path dir = Files.createTempDirectory("cimhare");
            Path lib = dir.resolve(file);
            Files.copy(in, lib);
            lib.toFile().deleteOnExit();
            dir.toFile().deleteOnExit();
            return lib;
        } catch (java.io.IOException e) {
            throw new UncheckedIOException("cimhare: cannot copy its C library", e);
        }
    }

    private static MethodHandle fn(String name, MemoryLayout result, MemoryLayout... args) {
        var symbol = LIB.find(name).orElseThrow(() -> new UnsatisfiedLinkError("cimhare: no function " + name));
        var desc = result == null ? FunctionDescriptor.ofVoid(args) : FunctionDescriptor.of(result, args);
        return LINKER.downcallHandle(symbol, desc);
    }
    private static MethodHandle status(String name, MemoryLayout... args) {
        return fn(name, JAVA_INT, args);
    }

    static final MethodHandle abi_version = fn("cimhare_abi_version", JAVA_INT);
    static final MethodHandle last_error = fn("cimhare_last_error", STR);
    static final MethodHandle profiles_load = status("cimhare_profiles_load", STR, ADDRESS, JAVA_LONG, JAVA_BOOLEAN, ADDRESS);
    static final MethodHandle profiles_describe = status("cimhare_profiles_describe", ADDRESS, ADDRESS);
    static final MethodHandle profiles_same = status("cimhare_profiles_same", ADDRESS, ADDRESS, ADDRESS);
    static final MethodHandle profiles_free = fn("cimhare_profiles_free", null, ADDRESS);
    static final MethodHandle class_ = status("cimhare_class", ADDRESS, STR, ADDRESS);
    static final MethodHandle property = status("cimhare_property", ADDRESS, JAVA_INT, STR, ADDRESS);
    static final MethodHandle class_count = fn("cimhare_class_count", JAVA_INT, ADDRESS);
    static final MethodHandle class_describe = status("cimhare_class_describe", ADDRESS, JAVA_INT, ADDRESS);
    static final MethodHandle property_describe = status("cimhare_property_describe", ADDRESS, JAVA_INT, ADDRESS);
    static final MethodHandle profile_count = fn("cimhare_profile_count", JAVA_INT, ADDRESS);
    static final MethodHandle profile = status("cimhare_profile", ADDRESS, STR, ADDRESS);
    static final MethodHandle profile_describe = status("cimhare_profile_describe", ADDRESS, JAVA_INT, ADDRESS);
    static final MethodHandle resource_describe = status("cimhare_resource_describe", ADDRESS, JAVA_INT, ADDRESS);
    static final MethodHandle profile_class_usage = status("cimhare_profile_class_usage", ADDRESS, JAVA_INT, JAVA_INT, ADDRESS);
    static final MethodHandle property_multiplicity = status("cimhare_property_multiplicity", ADDRESS, JAVA_INT, JAVA_INT,
            ADDRESS, ADDRESS, ADDRESS);
    static final MethodHandle enumeration_count = fn("cimhare_enumeration_count", JAVA_INT, ADDRESS);
    static final MethodHandle enumeration = status("cimhare_enumeration", ADDRESS, STR, ADDRESS);
    static final MethodHandle enumeration_describe = status("cimhare_enumeration_describe", ADDRESS, JAVA_INT, ADDRESS);
    static final MethodHandle literal_describe = status("cimhare_literal_describe", ADDRESS, JAVA_INT, ADDRESS);
    static final MethodHandle read = status("cimhare_read", ADDRESS, JAVA_LONG, ADDRESS, JAVA_LONG, ADDRESS, ADDRESS);
    static final MethodHandle dataset_add = status("cimhare_dataset_add", ADDRESS, ADDRESS, JAVA_LONG, ADDRESS);
    static final MethodHandle apply = status("cimhare_apply", ADDRESS, ADDRESS, JAVA_LONG, ADDRESS, ADDRESS);
    static final MethodHandle difference_conflicts = status("cimhare_difference_conflicts", ADDRESS, ADDRESS);
    static final MethodHandle dataset_free = fn("cimhare_dataset_free", null, ADDRESS);
    static final MethodHandle dataset_profiles = status("cimhare_dataset_profiles", ADDRESS, ADDRESS);
    static final MethodHandle warning_count = fn("cimhare_warning_count", JAVA_LONG, ADDRESS);
    static final MethodHandle warning_get = status("cimhare_warning_get", ADDRESS, JAVA_LONG, ADDRESS);
    static final MethodHandle write_differences = status("cimhare_write_differences", ADDRESS, STR, ADDRESS, ADDRESS, ADDRESS, ADDRESS);
    static final MethodHandle write_files = status("cimhare_write_files", ADDRESS, STR, ADDRESS, ADDRESS);
    static final MethodHandle query = status("cimhare_query", ADDRESS, STR, ADDRESS, ADDRESS);
    static final MethodHandle result_describe = status("cimhare_result_describe", ADDRESS, ADDRESS);
    static final MethodHandle result_column = status("cimhare_result_column", ADDRESS, JAVA_LONG, ADDRESS);
    static final MethodHandle result_free = fn("cimhare_result_free", null, ADDRESS);
    static final MethodHandle shapes_load = status("cimhare_shapes_load", ADDRESS, JAVA_LONG, ADDRESS);
    static final MethodHandle shapes_describe = status("cimhare_shapes_describe", ADDRESS, ADDRESS);
    static final MethodHandle shapes_file = status("cimhare_shapes_file", ADDRESS, JAVA_LONG, ADDRESS);
    static final MethodHandle shapes_problem = status("cimhare_shapes_problem", ADDRESS, JAVA_LONG, ADDRESS);
    static final MethodHandle shapes_free = fn("cimhare_shapes_free", null, ADDRESS);
    static final MethodHandle validate = status("cimhare_validate", ADDRESS, ADDRESS, ADDRESS, ADDRESS);
    static final MethodHandle report_describe = status("cimhare_report_describe", ADDRESS, ADDRESS);
    static final MethodHandle report_result = status("cimhare_report_result", ADDRESS, ADDRESS, JAVA_LONG, ADDRESS);
    static final MethodHandle report_run = status("cimhare_report_run", ADDRESS, JAVA_LONG, ADDRESS);
    static final MethodHandle report_not_run = status("cimhare_report_not_run", ADDRESS, JAVA_LONG, ADDRESS);
    static final MethodHandle report_write_turtle = status("cimhare_report_write_turtle", ADDRESS, ADDRESS, STR);
    static final MethodHandle report_free = fn("cimhare_report_free", null, ADDRESS);
    static final MethodHandle write_arrow = status("cimhare_write_arrow", ADDRESS, STR, ADDRESS);
    static final MethodHandle edit_header = status("cimhare_edit_header", ADDRESS, JAVA_INT, JAVA_INT, ADDRESS, JAVA_LONG);
    static final MethodHandle instances = status("cimhare_instances", ADDRESS, ADDRESS);
    static final MethodHandle instance_graph_name = status("cimhare_instance_graph_name", ADDRESS, JAVA_INT, JAVA_BOOLEAN, ADDRESS);
    static final MethodHandle instance_is_removed = status("cimhare_instance_is_removed", ADDRESS, JAVA_INT, ADDRESS);
    static final MethodHandle edit_remove = status("cimhare_edit_remove", ADDRESS, JAVA_INT);
    static final MethodHandle instance_name = status("cimhare_instance_name", ADDRESS, JAVA_INT, ADDRESS);
    static final MethodHandle instance_of = status("cimhare_instance_of", ADDRESS, STR, ADDRESS);
    static final MethodHandle instances_of = status("cimhare_instances_of", ADDRESS, STR, ADDRESS);
    static final MethodHandle object_find = status("cimhare_object_find", ADDRESS, STR, ADDRESS);
    static final MethodHandle object_describe = status("cimhare_object_describe", ADDRESS, JAVA_INT, ADDRESS);
    static final MethodHandle objects = status("cimhare_objects", ADDRESS, JAVA_INT, ADDRESS);
    static final MethodHandle get = status("cimhare_get", ADDRESS, JAVA_INT, JAVA_INT, ADDRESS);
    static final MethodHandle targets = status("cimhare_targets", ADDRESS, JAVA_INT, JAVA_INT, ADDRESS);
    static final MethodHandle follow = status("cimhare_follow", ADDRESS, ADDRESS, JAVA_LONG, STR, ADDRESS, ADDRESS);
    static final MethodHandle table_new = status("cimhare_table_new", ADDRESS, ADDRESS, JAVA_LONG, ADDRESS, JAVA_LONG, ADDRESS);
    static final MethodHandle table_free = fn("cimhare_table_free", null, ADDRESS);
    static final MethodHandle table_column = status("cimhare_table_column", ADDRESS, JAVA_LONG, ADDRESS);
    static final MethodHandle edit_new = status("cimhare_edit_new", ADDRESS, ADDRESS);
    static final MethodHandle edit_set = status("cimhare_edit_set", ADDRESS, JAVA_INT, JAVA_INT, ADDRESS, JAVA_INT);
    static final MethodHandle edit_unlink = status("cimhare_edit_unlink", ADDRESS, JAVA_INT, JAVA_INT, JAVA_INT);
    static final MethodHandle edit_create = status("cimhare_edit_create", ADDRESS, JAVA_INT, STR, JAVA_INT, ADDRESS);
    static final MethodHandle edit_delete = status("cimhare_edit_delete", ADDRESS, ADDRESS, JAVA_LONG, JAVA_BOOLEAN);
    static final MethodHandle deletion = status("cimhare_deletion", ADDRESS, ADDRESS, JAVA_LONG, JAVA_BOOLEAN, ADDRESS);
    static final MethodHandle new_file = status("cimhare_new_file", ADDRESS, ADDRESS, ADDRESS);
    static final MethodHandle instance_describe = status("cimhare_instance_describe", ADDRESS, JAVA_INT, ADDRESS);
    static final MethodHandle object_instances = status("cimhare_object_instances", ADDRESS, JAVA_INT, ADDRESS);
    static final MethodHandle get_all = status("cimhare_get_all", ADDRESS, JAVA_INT, JAVA_INT, ADDRESS, ADDRESS);
    static final MethodHandle object_values = status("cimhare_object_values", ADDRESS, JAVA_INT, ADDRESS, ADDRESS);
    static final MethodHandle refused_by = status("cimhare_refused_by", ADDRESS, ADDRESS, ADDRESS);
    static final MethodHandle referrers = status("cimhare_referrers", ADDRESS, JAVA_INT, ADDRESS, ADDRESS);
    static final MethodHandle conflicts = status("cimhare_conflicts", ADDRESS, ADDRESS, ADDRESS);
    static final MethodHandle unresolved = status("cimhare_unresolved", ADDRESS, ADDRESS);
    static final MethodHandle undefined = status("cimhare_undefined", ADDRESS, ADDRESS);
    static final MethodHandle edit_set_mrid = status("cimhare_edit_set_mrid", ADDRESS, JAVA_INT, JAVA_INT);
    static final MethodHandle edit_mark = status("cimhare_edit_mark", ADDRESS, ADDRESS);
    static final MethodHandle edit_rollback = status("cimhare_edit_rollback", ADDRESS, JAVA_LONG);
    static final MethodHandle edit_describe = status("cimhare_edit_describe", ADDRESS, JAVA_INT, STR, JAVA_INT, ADDRESS);
    static final MethodHandle edit_set_many = status("cimhare_edit_set_many", ADDRESS, ADDRESS, JAVA_LONG, STR, ADDRESS,
            JAVA_LONG);
    static final MethodHandle edit_set_numbers = status("cimhare_edit_set_numbers", ADDRESS, ADDRESS, ADDRESS, JAVA_LONG, STR);
    static final MethodHandle edit_commit = status("cimhare_edit_commit", ADDRESS);
    static final MethodHandle edit_free = fn("cimhare_edit_free", null, ADDRESS);
    static final MethodHandle edit_message = status("cimhare_edit_message", ADDRESS, STR);
    static final MethodHandle checkpoint_new = status("cimhare_checkpoint_new", ADDRESS, STR, ADDRESS);
    static final MethodHandle checkpoint_free = fn("cimhare_checkpoint_free", null, ADDRESS);
    static final MethodHandle history = status("cimhare_history", ADDRESS, ADDRESS, ADDRESS);
    static final MethodHandle checkpoints = status("cimhare_checkpoints", ADDRESS, ADDRESS, ADDRESS);
    static final MethodHandle checkpoint_number = fn("cimhare_checkpoint_number", JAVA_LONG, ADDRESS);
    static final MethodHandle commit_changes = status("cimhare_commit_changes", ADDRESS, JAVA_LONG, ADDRESS, ADDRESS);
    static final MethodHandle changes = status("cimhare_changes", ADDRESS, ADDRESS, ADDRESS);
    static final MethodHandle undo = status("cimhare_undo", ADDRESS, ADDRESS);
    static final MethodHandle redo = status("cimhare_redo", ADDRESS, ADDRESS);
    static final MethodHandle undo_to = status("cimhare_undo_to", ADDRESS);
    static final MethodHandle subscribe = status("cimhare_subscribe", ADDRESS, ADDRESS, ADDRESS, ADDRESS);
    static final MethodHandle unsubscribe = status("cimhare_unsubscribe", ADDRESS, JAVA_LONG);
    static final MethodHandle get_float = status("cimhare_get_float", ADDRESS, JAVA_INT, JAVA_INT, ADDRESS, ADDRESS);
    static final MethodHandle get_integer = status("cimhare_get_integer", ADDRESS, JAVA_INT, JAVA_INT, ADDRESS, ADDRESS);
    static final MethodHandle get_boolean = status("cimhare_get_boolean", ADDRESS, JAVA_INT, JAVA_INT, ADDRESS, ADDRESS);
    static final MethodHandle get_object = status("cimhare_get_object", ADDRESS, JAVA_INT, JAVA_INT, ADDRESS, ADDRESS);
    static final MethodHandle edit_set_float = status("cimhare_edit_set_float", ADDRESS, JAVA_INT, JAVA_INT, JAVA_DOUBLE);
    static final MethodHandle edit_set_integer = status("cimhare_edit_set_integer", ADDRESS, JAVA_INT, JAVA_INT, JAVA_LONG);
    static final MethodHandle edit_set_boolean = status("cimhare_edit_set_boolean", ADDRESS, JAVA_INT, JAVA_INT, JAVA_BOOLEAN);

    static final FunctionDescriptor LISTENER = FunctionDescriptor.ofVoid(ADDRESS, ADDRESS);
    static Linker linker() {
        return LINKER;
    }

    /** Throws for a status that is not OK, with the message of the C library. */
    static void check(int status) {
        if (status == OK) return;
        String message = lastError();
        throw switch (status) {
            case ARGUMENT -> new IllegalArgumentException(message);
            case NOT_FOUND -> new NoSuchElementException(message);
            case IO -> new UncheckedIOException(new java.io.IOException(message));
            case FORMAT -> new FormatException(message);
            case EDIT -> new EditException(message);
            case QUERY -> new QueryException(message);
            case TIMEOUT -> new QueryTimeoutException(message);
            default -> new CimhareException(message);
        };
    }
    static int call(MethodHandle h, Object... args) {
        try {
            return (int) h.invokeWithArguments(args);
        } catch (RuntimeException | Error e) {
            throw e;
        } catch (Throwable t) {
            throw new CimhareException(t.toString());
        }
    }
    static void invoke(MethodHandle h, Object... args) {
        check(call(h, args));
    }
    static Object raw(MethodHandle h, Object... args) {
        try {
            return h.invokeWithArguments(args);
        } catch (RuntimeException | Error e) {
            throw e;
        } catch (Throwable t) {
            throw new CimhareException(t.toString());
        }
    }

    static String lastError() {
        try (var arena = Arena.ofConfined()) {
            return text((MemorySegment) raw(last_error, (SegmentAllocator) arena));
        }
    }

    /** A cimhare_str for Java text, in the arena. */
    static MemorySegment str(Arena arena, String s) {
        var out = arena.allocate(STR);
        if (s == null) return out; // NULL ptr: no text
        byte[] bytes = s.getBytes(StandardCharsets.UTF_8);
        var data = arena.allocate(Math.max(bytes.length, 1));
        MemorySegment.copy(bytes, 0, data, JAVA_BYTE, 0, bytes.length);
        out.set(ADDRESS, 0, data);
        out.set(JAVA_LONG, 8, bytes.length);
        return out;
    }
    /** An array of cimhare_str. */
    static MemorySegment strs(Arena arena, String... texts) {
        var out = arena.allocate(STR, Math.max(texts.length, 1));
        for (int i = 0; i < texts.length; i++) out.asSlice(i * STR.byteSize(), STR.byteSize()).copyFrom(str(arena, texts[i]));
        return out;
    }
    static MemorySegment strs(Arena arena, Path... paths) {
        var texts = new String[paths.length];
        for (int i = 0; i < paths.length; i++) texts[i] = paths[i].toString();
        return strs(arena, texts);
    }
    static MemorySegment ints(Arena arena, int[] values) {
        var out = arena.allocate(JAVA_INT, Math.max(values.length, 1));
        MemorySegment.copy(values, 0, out, JAVA_INT, 0, values.length);
        return out;
    }

    /** Java text of a cimhare_str; null if its pointer is NULL. */
    static String text(MemorySegment str) {
        var ptr = str.get(ADDRESS, 0);
        long len = str.get(JAVA_LONG, 8);
        if (ptr.equals(MemorySegment.NULL)) return null;
        if (len == 0) return "";
        return new String(ptr.reinterpret(len).toArray(JAVA_BYTE), StandardCharsets.UTF_8);
    }
    static String textAt(MemorySegment struct, long offset) {
        return text(struct.asSlice(offset, STR.byteSize()));
    }
    /** The ids of a cimhare_ids, copied. */
    static int[] ids(MemorySegment ids) {
        var ptr = ids.get(ADDRESS, 0);
        long len = ids.get(JAVA_LONG, 8);
        if (len == 0) return new int[0];
        return ptr.reinterpret(len * 4).toArray(JAVA_INT);
    }
    static int[] idsAt(MemorySegment struct, long offset) {
        return ids(struct.asSlice(offset, IDS.byteSize()));
    }
    /** The structs of an array with its length after it, each read while valid. */
    static <T> java.util.List<T> structsAt(MemorySegment struct, long offset, long size,
            java.util.function.Function<MemorySegment, T> read) {
        return structs(struct.get(ADDRESS, offset), struct.get(JAVA_LONG, offset + 8), size, read);
    }
    static <T> java.util.List<T> structs(MemorySegment ptr, long count, long size,
            java.util.function.Function<MemorySegment, T> read) {
        var all = new java.util.ArrayList<T>((int) count);
        if (count > 0) {
            var array = ptr.reinterpret(count * size);
            for (long i = 0; i < count; i++) all.add(read.apply(array.asSlice(i * size, size)));
        }
        return all;
    }
    /** The texts of a cimhare_strs, copied. */
    static java.util.List<String> textsAt(MemorySegment struct, long offset) {
        var ptr = struct.get(ADDRESS, offset);
        long len = struct.get(JAVA_LONG, offset + 8);
        var all = new java.util.ArrayList<String>((int) len);
        var array = len == 0 ? MemorySegment.NULL : ptr.reinterpret(len * STR.byteSize());
        for (long i = 0; i < len; i++) all.add(text(array.asSlice(i * STR.byteSize(), STR.byteSize())));
        return java.util.List.copyOf(all);
    }
    /** Looks up a name with a C function taking (profiles, name, out). */
    static int lookup(MethodHandle h, MemorySegment profiles, String name) {
        try (var arena = Arena.ofConfined()) {
            var out = arena.allocate(JAVA_INT);
            invoke(h, profiles, str(arena, name), out);
            return out.get(JAVA_INT, 0);
        }
    }
}
