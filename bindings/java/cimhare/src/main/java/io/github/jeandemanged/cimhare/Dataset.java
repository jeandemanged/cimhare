// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.lang.foreign.Arena;
import java.lang.foreign.MemorySegment;
import java.lang.invoke.MethodHandles;
import java.lang.invoke.MethodType;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.atomic.AtomicLong;
import java.util.function.Consumer;
import java.util.logging.Level;
import java.util.logging.Logger;

import static java.lang.foreign.ValueLayout.*;

/** A model in memory. Made with {@link #read}. Generated packages extend it. */
public class Dataset implements AutoCloseable {
    private final Shared shared;

    /** What a dataset and the generated datasets wrapping it share. */
    static final class Shared {
        final Handle handle;
        final ProfileSet profiles;
        volatile Typer typer;
        volatile Object generated;

        Shared(MemorySegment pointer) {
            this.handle = Handle.of(this, pointer, Native.dataset_free);
            try (var arena = Arena.ofConfined()) {
                var out = arena.allocate(ADDRESS);
                Native.invoke(Native.dataset_profiles, pointer, out);
                this.profiles = new ProfileSet(out.get(ADDRESS, 0));
            }
        }
    }
    /** Makes the objects of a generated class. */
    @FunctionalInterface
    protected interface Typer {
        /** The object, typed after its class; {@code plain} itself if no generated class fits. */
        CimObject type(CimObject plain, int classId);
    }

    Dataset(MemorySegment pointer) {
        this.shared = new Shared(pointer);
    }
    /** The same dataset, for a generated package: closing either closes both. */
    protected Dataset(Dataset other) {
        this.shared = other.shared;
    }
    /** The same dataset, whose objects the typer types from now on, also through other wrappers. */
    protected Dataset(Dataset other, Typer typer) {
        this.shared = other.shared;
        this.shared.typer = typer;
    }

    /** Reads files, zips and directories with one profile set. */
    public static Dataset read(ProfileSet profiles, Path... paths) {
        return read(profiles, ReadOptions.defaults(), paths);
    }
    /** Reads files, zips and directories. */
    public static Dataset read(ProfileSet profiles, ReadOptions options, Path... paths) {
        try (var arena = Arena.ofConfined()) {
            var sets = arena.allocate(ADDRESS);
            sets.set(ADDRESS, 0, profiles.pointer());
            var out = arena.allocate(ADDRESS);
            Native.invoke(Native.read, sets, 1L, Native.strs(arena, paths), (long) paths.length, options.segment(arena),
                    out);
            return new Dataset(out.get(ADDRESS, 0));
        }
    }
    /** Reads more files into the dataset. */
    public void add(ReadOptions options, Path... paths) {
        try (var arena = Arena.ofConfined()) {
            Native.invoke(Native.dataset_add, pointer(), Native.strs(arena, paths), (long) paths.length,
                    options.segment(arena));
        }
    }
    /** Reads more files into the dataset, without recording them. */
    public void add(Path... paths) {
        add(ReadOptions.defaults(), paths);
    }

    MemorySegment pointer() {
        return shared.handle.get();
    }
    /** The profiles of the dataset. */
    public ProfileSet profiles() {
        return shared.profiles;
    }
    /** For generated packages: how to type the objects returned from now on, also through other wrappers. */
    protected final void setTyper(Typer typer) {
        shared.typer = typer;
    }

    /** For generated code: what it keeps with the dataset, such as resolved properties; null if nothing. */
    public final Object generatedData() {
        return shared.generated;
    }
    /** For generated code: keeps data with the dataset, also for other wrappers of it. */
    public final void setGeneratedData(Object data) {
        shared.generated = data;
    }

    /** What was repaired or looked odd, in input order. */
    public List<Warning> warnings() {
        long n = (long) Native.raw(Native.warning_count, pointer());
        var out = new ArrayList<Warning>();
        try (var arena = Arena.ofConfined()) {
            var w = arena.allocate(Native.WARNING);
            for (long i = 0; i < n; i++) {
                Native.invoke(Native.warning_get, pointer(), i, w);
                out.add(new Warning(Native.textAt(w, 0), Native.textAt(w, 16), Native.textAt(w, 32), w.get(JAVA_LONG, 48),
                        w.get(JAVA_INT, 56)));
            }
        }
        return out;
    }
    /** Names of the files (instances), by instance id. */
    public List<String> instances() {
        int n = (int) Native.raw(Native.instance_count, pointer());
        var out = new ArrayList<String>(n);
        try (var arena = Arena.ofConfined()) {
            var s = arena.allocate(Native.STR);
            for (int i = 0; i < n; i++) {
                Native.invoke(Native.instance_name, pointer(), i, s);
                out.add(Native.text(s));
            }
        }
        return out;
    }
    int instanceId(String name) {
        int i = instances().indexOf(name);
        if (i < 0) throw new java.util.NoSuchElementException("no file " + name);
        return i;
    }

    /** The object with this IRI (or {@code _id}); null if the dataset has none. */
    public CimObject get(String iri) {
        try (var arena = Arena.ofConfined()) {
            var out = arena.allocate(JAVA_INT);
            int status = Native.call(Native.object_find, pointer(), Native.str(arena, iri), out);
            if (status == Native.NOT_FOUND) return null;
            Native.check(status);
            return object(out.get(JAVA_INT, 0));
        }
    }
    /** All objects of a class and its subclasses, in load order. */
    public Objects objects(String className) {
        return objects(profiles().classId(className));
    }
    /** All objects, in load order. */
    public Objects objects() {
        return objects(Native.NONE);
    }
    /** All objects of a class by id, with subclasses. */
    public Objects objects(int classId) {
        try (var arena = Arena.ofConfined()) {
            var out = arena.allocate(Native.IDS);
            Native.invoke(Native.objects, pointer(), classId, out);
            return new Objects(this, Native.ids(out));
        }
    }

    /** The object with this id, typed if a generated package is in use. */
    public CimObject object(int id) {
        var plain = new CimObject(this, id);
        var typer = shared.typer;
        return typer == null ? plain : typer.type(plain, plain.classId());
    }

    /** A group of changes, committed together by {@link Edit#commit}; rolled back if closed before. */
    public Edit edit() {
        return edit(null);
    }
    /** A group of changes with a commit message. */
    public Edit edit(String message) {
        try (var arena = Arena.ofConfined()) {
            var out = arena.allocate(ADDRESS);
            Native.invoke(Native.edit_new, pointer(), out);
            var e = new Edit(this, out.get(ADDRESS, 0));
            if (message != null) Native.invoke(Native.edit_message, e.pointer(), Native.str(arena, message));
            return e;
        }
    }
    /** What deleting would delete, and what refuses, without changing anything. */
    public Deletion deletion(List<? extends CimObject> objects, boolean cascade) {
        try (var arena = Arena.ofConfined()) {
            var ids = Native.ints(arena, Objects.idsOf(objects));
            var deleted = arena.allocate(Native.IDS);
            var refusing = arena.allocate(Native.IDS);
            Native.invoke(Native.deletion, pointer(), ids, (long) objects.size(), cascade, deleted, refusing);
            // the second array is valid with the first: both come from the same call
            return new Deletion(new Objects(this, Native.ids(deleted)), new Objects(this, Native.ids(refusing)));
        }
    }
    /**
     * A new empty file with its header, such as an SSH file for objects another file defines.
     *
     * @return its instance id
     */
    public int newFile(String name, List<String> profiles, List<String> dependsOn, String scenarioTime) {
        try (var arena = Arena.ofConfined()) {
            var out = arena.allocate(JAVA_INT);
            Native.invoke(Native.new_file, pointer(), Native.str(arena, name),
                    Native.strs(arena, profiles.toArray(String[]::new)), (long) profiles.size(),
                    Native.strs(arena, dependsOn.toArray(String[]::new)), (long) dependsOn.size(),
                    Native.str(arena, scenarioTime), out);
            return out.get(JAVA_INT, 0);
        }
    }

    /**
     * Writes the files of the dataset, as {@link WriteOptions} says: into a directory, or a zip if the path ends
     * in {@code .zip}. Renewing headers is one commit.
     * <p>With {@link WriteOptions.Format#BINARY}, or a path ending in {@code .chb}, the whole dataset goes into
     * one file in the binary format of cimhare, for caching; read it back with {@link #read}.
     */
    public WriteReport write(Path path, WriteOptions options) {
        try (var arena = Arena.ofConfined()) {
            var report = arena.allocate(Native.WRITE_REPORT);
            int status = Native.call(Native.write_files, pointer(), Native.str(arena, path.toString()),
                    options.segment(arena, this), report);
            // copy everything before the next call frees it
            int[] staleIds = status == Native.OK ? Native.idsAt(report, 24) : new int[0];
            long files = report.get(JAVA_LONG, 0);
            var missing = new ArrayList<WriteReport.Missing>();
            long n = report.get(JAVA_LONG, 16);
            if (n > 0) {
                var m = report.get(ADDRESS, 8).reinterpret(n * Native.MISSING);
                for (long i = 0; i < n; i++) {
                    var row = m.asSlice(i * Native.MISSING, Native.MISSING);
                    missing.add(new WriteReport.Missing(row.get(JAVA_INT, 0), row.get(JAVA_INT, 4), row.get(JAVA_INT, 8),
                            row.get(JAVA_INT, 12)));
                }
            }
            if (status == Native.FORMAT && !missing.isEmpty()) throw new WriteException(Native.lastError(), missing);
            Native.check(status);
            var names = instances();
            var stale = new ArrayList<String>();
            for (int i : staleIds) stale.add(names.get(i));
            return new WriteReport(files, missing, stale);
        }
    }
    /**
     * Writes all files with renewed headers where they changed, and the reference check as a warning. A path
     * ending in {@code .chb} writes the binary format.
     */
    public WriteReport write(Path path) {
        return write(path, WriteOptions.defaults());
    }

    /**
     * Writes one Arrow IPC file per class with objects into a directory, made if needed: {@code ACLineSegment.arrow},
     * … with one row per object and one column per property, for analysis with DuckDB, Polars, pandas or Arrow
     * Java. It cannot be read back: values are merged across files. Existing files are not overwritten.
     *
     * @return the files written, sorted
     */
    public List<Path> toArrow(Path directory) {
        try (var arena = Arena.ofConfined()) {
            var out = arena.allocate(16, 8);
            Native.invoke(Native.write_arrow, pointer(), Native.str(arena, directory.toString()), out);
            return Native.textsAt(out, 0).stream().map(Path::of).toList();
        }
    }

    /** Records commits from now on, while the checkpoint is held. */
    public Checkpoint checkpoint(String label) {
        try (var arena = Arena.ofConfined()) {
            var out = arena.allocate(ADDRESS);
            Native.invoke(Native.checkpoint_new, pointer(), Native.str(arena, label), out);
            return new Checkpoint(this, out.get(ADDRESS, 0), label);
        }
    }
    /** Takes back the last commit; false if there is none to take back. */
    public boolean undo() {
        return step(Native.undo);
    }
    /** Commits again what undo took back; false if there is nothing. */
    public boolean redo() {
        return step(Native.redo);
    }
    private boolean step(java.lang.invoke.MethodHandle h) {
        try (var arena = Arena.ofConfined()) {
            var done = arena.allocate(JAVA_BOOLEAN);
            Native.invoke(h, pointer(), done);
            return done.get(JAVA_BOOLEAN, 0);
        }
    }
    /** Moves back, or forward, to a checkpoint. */
    public void undoTo(Checkpoint checkpoint) {
        Native.invoke(Native.undo_to, checkpoint.pointer());
    }
    /** Commits since the checkpoint, oldest first. */
    public List<Commit> history(Checkpoint checkpoint) {
        return checkpoint.history();
    }
    /** Net changes since the checkpoint. */
    public List<Change> changes(Checkpoint checkpoint) {
        return checkpoint.changes();
    }

    /**
     * Calls the listener after each commit, undo and redo, on the thread that made it. Close the result to stop. An
     * exception in the listener is logged and does not undo anything.
     */
    public AutoCloseable subscribe(Consumer<Event> listener) {
        long key = NEXT.incrementAndGet();
        LISTENERS.put(key, new Target(this, listener));
        try (var arena = Arena.ofConfined()) {
            var out = arena.allocate(JAVA_LONG);
            Native.invoke(Native.subscribe, pointer(), UPCALL, MemorySegment.ofAddress(key), out);
            long id = out.get(JAVA_LONG, 0);
            return () -> {
                LISTENERS.remove(key);
                if (shared.handle.isOpen()) Native.invoke(Native.unsubscribe, pointer(), id);
            };
        }
    }

    private record Target(Dataset dataset, Consumer<Event> listener) {}
    private static final AtomicLong NEXT = new AtomicLong();
    private static final Map<Long, Target> LISTENERS = new ConcurrentHashMap<>();
    private static final MemorySegment UPCALL = upcall();

    private static MemorySegment upcall() {
        try {
            var h = MethodHandles.lookup().findStatic(Dataset.class, "deliver",
                    MethodType.methodType(void.class, MemorySegment.class, MemorySegment.class));
            return Native.linker().upcallStub(h, Native.LISTENER, Arena.global());
        } catch (ReflectiveOperationException e) {
            throw new ExceptionInInitializerError(e);
        }
    }
    @SuppressWarnings("unused") // called from C
    private static void deliver(MemorySegment userData, MemorySegment event) {
        try {
            var target = LISTENERS.get(userData.address());
            if (target == null) return;
            var e = event.reinterpret(Native.EVENT);
            var kind = Event.Kind.values()[e.get(JAVA_INT, 0)];
            long number = e.get(JAVA_LONG, 8);
            String message = Native.textAt(e, 16); // before Change.list makes calls
            var changes = Change.list(target.dataset(), e.get(ADDRESS, 32), e.get(JAVA_LONG, 40));
            target.listener().accept(new Event(kind, number, message, changes));
        } catch (Throwable t) {
            // nothing may cross back into C
            Logger.getLogger("io.github.jeandemanged.cimhare").log(Level.WARNING, "a cimhare listener failed", t);
        }
    }

    /** Frees the C memory. Objects of the dataset cannot be used after. */
    @Override
    public void close() {
        shared.handle.close();
        shared.profiles.close();
    }
    /** Whether it is still open. */
    public boolean isOpen() {
        return shared.handle.isOpen();
    }
    @Override
    public boolean equals(Object o) {
        return o instanceof Dataset d && d.shared == shared;
    }
    @Override
    public int hashCode() {
        return System.identityHashCode(shared);
    }
}
