// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.lang.foreign.Arena;
import java.lang.foreign.MemorySegment;
import java.lang.invoke.MethodHandles;
import java.lang.invoke.MethodType;
import java.lang.ref.WeakReference;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.function.Function;
import java.util.Arrays;
import java.util.List;
import java.util.Map;
import java.util.Objects;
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
        /** The generated code in use, if any, and what types the objects. */
        volatile GeneratedCode.Binding binding, typer;
        /** Names of files by id, kept for the changes that name a removed one. */
        final Map<Integer, String> names = new ConcurrentHashMap<>();
        /** The open edit of each thread, which its changes join. */
        final Map<Thread, WeakReference<Edit>> edits = new ConcurrentHashMap<>();
        /** Checkpoints not closed, by number. */
        final Map<Long, WeakReference<Checkpoint>> checkpoints = new ConcurrentHashMap<>();

        Shared(MemorySegment pointer, List<ProfileSet> from) {
            this.handle = new Handle(pointer, Native.dataset_free);
            try (var arena = Arena.ofConfined()) {
                var out = arena.allocate(ADDRESS);
                Native.invoke(Native.dataset_profiles, pointer, out);
                var own = out.get(ADDRESS, 0);
                var same = arena.allocate(JAVA_BOOLEAN);
                this.profiles = new ProfileSet(own, from.stream().filter(p -> {
                    Native.invoke(Native.profiles_same, own, p.pointer(), same);
                    return same.get(JAVA_BOOLEAN, 0);
                }).findFirst().orElseThrow());
            }
        }
    }
    private Dataset(MemorySegment pointer, List<ProfileSet> from) {
        this.shared = new Shared(pointer, from);
    }
    /**
     * For generated code: the same dataset, whose objects are of the generated classes from now on, also through other
     * wrappers. Closing either closes both.
     *
     * @throws IllegalStateException if the dataset has the classes of another package
     */
    protected Dataset(Dataset other, GeneratedCode code) {
        this.shared = other.shared;
        var typer = other.shared.typer;
        if (typer != null && !typer.isOf(code))
            throw new IllegalStateException("the dataset already has the classes of another typed package");
        this.shared.typer = code.bind(other);
    }

    /** Reads files, zips and directories with one profile set. */
    public static Dataset read(ProfileSet profiles, Path... paths) {
        return read(profiles, ReadOptions.defaults(), paths);
    }
    /** Reads files, zips and directories. */
    public static Dataset read(ProfileSet profiles, ReadOptions options, Path... paths) {
        return read(List.of(profiles), options, Input.of(paths));
    }
    /**
     * Reads files, also from memory, into one dataset. With several profile sets, the headers of the files decide which
     * one is used: see {@link #profiles()}. Difference models among them are applied to the others, in the order that
     * {@link #apply(ReadOptions, List)} describes.
     */
    public static Dataset read(List<ProfileSet> profiles, ReadOptions options, List<Input> inputs) {
        try (var arena = Arena.ofConfined()) {
            var sets = arena.allocate(ADDRESS, Math.max(profiles.size(), 1));
            for (int i = 0; i < profiles.size(); i++) sets.setAtIndex(ADDRESS, i, profiles.get(i).pointer());
            var out = arena.allocate(ADDRESS);
            DifferenceConflict.check(Native.call(Native.read, sets, (long) profiles.size(), Input.segment(arena, inputs),
                    (long) inputs.size(), options.segment(arena), out));
            return new Dataset(out.get(ADDRESS, 0), profiles);
        }
    }
    /** Reads more files into the dataset. */
    public void add(ReadOptions options, Path... paths) {
        add(options, Input.of(paths));
    }
    /** Reads more files into the dataset, also from memory. */
    public void add(ReadOptions options, List<Input> inputs) {
        try (var arena = Arena.ofConfined()) {
            DifferenceConflict.check(Native.call(Native.dataset_add, pointer(), Input.segment(arena, inputs),
                    (long) inputs.size(), options.segment(arena)));
        }
    }
    /** Reads more files into the dataset, without recording them. */
    public void add(Path... paths) {
        add(ReadOptions.defaults(), paths);
    }
    /** Applies difference models to the models that they supersede: see {@link #apply(ReadOptions, List)}. */
    public Applied apply(Path... paths) {
        return apply(ReadOptions.defaults(), paths);
    }
    /** Applies difference models with options: see {@link #apply(ReadOptions, List)}. */
    public Applied apply(ReadOptions options, Path... paths) {
        return apply(options, Input.of(paths));
    }
    /**
     * Applies difference models ({@code dm:DifferenceModel}, {@code dcatcim:DifferenceSet}), as one commit. If it fails,
     * the dataset is unchanged.
     *
     * <p>Their order does not matter: a difference comes after those that it supersedes or depends on. Each changes the
     * files whose model it supersedes, or those of {@link ReadOptions#to}. If it changes one file, that takes its model
     * id and header. References to objects that it removes stay, see {@link #unresolved()}.
     *
     * @throws DifferenceException if a difference does not fit, unless {@link ReadOptions#ignoreConflicts} is set
     */
    public Applied apply(ReadOptions options, List<Input> inputs) {
        try (var arena = Arena.ofConfined()) {
            var out = arena.allocate(Native.APPLIED, 8);
            DifferenceConflict.check(Native.call(Native.apply, pointer(), Input.segment(arena, inputs),
                    (long) inputs.size(), options.segment(arena), out));
            int[] ids = Native.idsAt(out, 0);
            var conflicts = DifferenceConflict.all(out, 16);
            return new Applied(java.util.Arrays.stream(ids).mapToObj(this::instance).toList(), conflicts);
        }
    }

    MemorySegment pointer() {
        return shared.handle.get();
    }
    /** The profiles of the dataset. */
    public ProfileSet profiles() {
        return shared.profiles;
    }
    GeneratedCode.Binding binding() {
        return shared.binding;
    }
    void setBinding(GeneratedCode.Binding binding) {
        shared.binding = binding;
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
    /** The files, in load order. */
    public List<Instance> instances() {
        try (var arena = Arena.ofConfined()) {
            var out = arena.allocate(Native.IDS);
            Native.invoke(Native.instances, pointer(), out);
            return Arrays.stream(Native.ids(out)).mapToObj(this::instance).toList();
        }
    }
    /**
     * The only file with a profile, by keyword ({@code EQ}) or URI.
     *
     * @throws java.util.NoSuchElementException if no file has it
     * @throws IllegalArgumentException if several have it, with their names; use {@link #instancesOf} then
     */
    public Instance instance(String profile) {
        return instance(Native.lookup(Native.instance_of, pointer(), profile));
    }
    /** The files with a profile, by keyword ({@code EQ}) or URI, in load order. A file can have several profiles. */
    public List<Instance> instancesOf(String profile) {
        try (var arena = Arena.ofConfined()) {
            var out = arena.allocate(Native.IDS);
            Native.invoke(Native.instances_of, pointer(), Native.str(arena, profile), out);
            return Arrays.stream(Native.ids(out)).mapToObj(this::instance).toList();
        }
    }
    Instance named(String name) {
        for (var i : instances()) if (i.name().equals(name)) return i;
        throw new java.util.NoSuchElementException("no file " + name);
    }
    /** A file by id, also one that an undo removed; null for {@link Native#NONE}. */
    Instance instance(int id) {
        if (id == Native.NONE) return null;
        try (var arena = Arena.ofConfined()) {
            var s = arena.allocate(Native.STR);
            // it fails for a file whose addition was undone: the name is then the one it had
            if (Native.call(Native.instance_name, pointer(), id, s) == 0) shared.names.put(id, Native.text(s));
        }
        return new Instance(this, id, shared.names.getOrDefault(id, "?"));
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
    public CimObjects<CimObject> objects(String className) {
        return CimObjects.of(this, idsOfClass(profiles().classId(className)));
    }
    /** All objects, in load order. */
    public CimObjects<CimObject> objects() {
        return CimObjects.of(this, idsOfClass(Native.NONE));
    }
    /** For generated code: all objects of a class and its subclasses, as a generated class. */
    protected final <T extends CimObject> CimObjects<T> objects(String iri, Class<T> type, Function<CimObject, T> make) {
        return new CimObjects<>(this, idsOfClass(profiles().classId(iri)), type, make);
    }
    private int[] idsOfClass(int classId) {
        try (var arena = Arena.ofConfined()) {
            var out = arena.allocate(Native.IDS);
            Native.invoke(Native.objects, pointer(), classId, out);
            return Native.ids(out);
        }
    }

    /** The object with this id, typed if a generated package is in use. */
    CimObject object(int id) {
        var plain = new CimObject(this, id);
        return shared.typer == null ? plain : object(id, plain.classId());
    }
    /** The same, of a class that the dataset may not know yet. */
    CimObject object(int id, int classId) {
        var plain = new CimObject(this, id);
        var typer = shared.typer;
        return typer == null ? plain : typer.type(plain, classId);
    }

    /** A group of changes without a message: see {@link #edit(String)}. */
    public Edit edit() {
        return edit(null);
    }
    /**
     * A group of changes, committed together by {@link Edit#commit}, or dropped if closed before. Until then every
     * change that this thread makes to the dataset is part of it, also through setters:
     *
     * <pre>{@code try (var e = ds.edit("New impedance")) { line.setR(0.1); line.setX(0.2); e.commit(); }}</pre>
     *
     * Reads give the old values until the commit. A thread can have one open edit per dataset.
     *
     * @param message the commit message; null for none
     * @throws IllegalStateException if this thread has one open already, or forgot to close one
     */
    public Edit edit(String message) {
        if (joinedEdit() != null) throw new IllegalStateException("cimhare: this thread has an open edit of the dataset");
        var e = newEdit(message);
        shared.edits.keySet().removeIf(t -> !t.isAlive());
        shared.edits.put(Thread.currentThread(), new WeakReference<>(e));
        return e;
    }
    /** The open edit of this thread; null if none. */
    Edit openEdit() {
        var open = shared.edits.get(Thread.currentThread());
        var e = open == null ? null : open.get();
        return e != null && e.isOpen() ? e : null; // another thread can have ended it
    }
    /**
     * The open edit of this thread, for a change; null if none. Fails once if the edit was forgotten and collected: a
     * change that was meant for it must not be committed alone.
     */
    private Edit joinedEdit() {
        var open = shared.edits.get(Thread.currentThread());
        if (open == null) return null;
        var e = open.get(); // once: it can be collected between two reads
        if (e == null) {
            shared.edits.remove(Thread.currentThread());
            throw new IllegalStateException(
                    "cimhare: an edit of this thread was never closed, and its changes are lost: open edits in a try");
        }
        return e.isOpen() ? e : null;
    }
    void closed(Edit e) {
        shared.edits.values().removeIf(r -> r.get() == e);
    }
    /** Makes a change in the open edit of this thread, or as a commit of its own. */
    <R> R change(Function<Edit, R> change) {
        var open = joinedEdit();
        if (open != null) return change.apply(open);
        try (var e = newEdit(null)) {
            var r = change.apply(e);
            e.commit();
            return r;
        }
    }
    private Edit newEdit(String message) {
        try (var arena = Arena.ofConfined()) {
            var out = arena.allocate(ADDRESS);
            Native.invoke(Native.edit_new, pointer(), out);
            var e = new Edit(this, out.get(ADDRESS, 0));
            if (message != null) Native.invoke(Native.edit_message, e.pointer(), Native.str(arena, message));
            return e;
        }
    }
    /** Creates an object with a new {@code urn:uuid:} identifier: see {@link #create(String, String, Instance)}. */
    public CimObject create(String className) {
        return create(className, null, null);
    }
    /**
     * Creates an object, in the open edit of this thread or as a commit of its own. Missing mandatory properties are not
     * checked.
     *
     * @param className local name or IRI of the class
     * @param iri its identifier; null for a new {@code urn:uuid:}
     * @param file the file that defines it; null for the one whose profile defines the class
     */
    public CimObject create(String className, String iri, Instance file) {
        return change(e -> e.create(className, iri, file));
    }
    /** Creates an object with a new identifier and these values and links, by name of the property. */
    public CimObject create(String className, Map<String, ?> values) {
        return create(className, null, null, values);
    }
    /** Creates an object with values and links, as one commit. {@code iri} and {@code file} may be null. */
    public CimObject create(String className, String iri, Instance file, Map<String, ?> values) {
        return change(e -> e.create(className, iri, file, values));
    }
    /** For generated code: creates an object. {@code mrid} is the IRI of the mRID attribute, or null; the object gets it if the
     * profiles of its file make it mandatory. */
    protected final <T extends CimObject> T create(String className, String iri, Instance file, String mrid, Class<T> type,
            Function<CimObject, T> make) {
        return change(e -> e.together(() -> {
            var o = e.create(className, iri, file);
            if (mrid != null) e.mrid(o, profiles().property(className, mrid));
            return CimObjects.as(o, type, make);
        }));
    }
    /** Deletes objects, in the open edit of this thread or as a commit of its own. Refused if anything needs them. */
    public void delete(CimObject... objects) {
        delete(List.of(objects), false);
    }
    /** Deletes objects; with {@code cascade}, also what needs them. Refused otherwise if anything needs them. */
    public void delete(List<? extends CimObject> objects, boolean cascade) {
        change(e -> e.delete(objects, cascade));
    }
    /**
     * Removes a file from the dataset with all that it says, for example to replace the SSH of one hour by the next. The
     * file on disk is not touched. In the open edit of this thread, or as a commit of its own.
     *
     * <p>Objects that only this file describes are gone. The others keep what the other files say. Links to objects that
     * are gone stay, and those are {@link #unresolved} until another file describes them.
     */
    public void remove(Instance file) {
        change(e -> e.remove(file));
    }
    /** What deleting would delete, and what refuses, without changing anything. */
    public Deletion deletion(List<? extends CimObject> objects, boolean cascade) {
        for (var o : objects)
            if (!o.dataset().equals(this)) throw new IllegalArgumentException("cimhare: " + o + " is of another dataset");
        try (var arena = Arena.ofConfined()) {
            var out = arena.allocate(Native.DELETION, 8);
            Native.invoke(Native.deletion, pointer(), Native.ints(arena, CimObjects.idsOf(objects)), (long) objects.size(),
                    cascade, out);
            // copy everything before the next call frees it
            int[] deleted = Native.idsAt(out, 0);
            var unlinked = Native.structsAt(out, 16, Native.LINK, m -> m.toArray(JAVA_INT));
            var neededBy = Native.structsAt(out, 32, Native.LINK, m -> m.toArray(JAVA_INT));
            return new Deletion(CimObjects.of(this, deleted), links(unlinked), links(neededBy));
        }
    }
    List<Link> links(List<int[]> all) {
        return all.stream().map(l -> new Link(object(l[0]), profiles().property(l[1]), object(l[2]))).toList();
    }
    /** Adds an empty file with a header: see {@link #newFile(NewFile)}. Takes keywords of profiles, such as {@code SSH}. */
    public Instance newFile(String... profiles) {
        return newFile(NewFile.of(profiles));
    }
    /**
     * Adds an empty file with a header, such as an SSH file for objects another file defines. It is added at once, also
     * in an edit.
     *
     * <pre>{@code
     * var ssh = ds.newFile(NewFile.of("SSH").withDependentOn(eq.header().id()));
     * ssh.describe("_8fdc…", "EnergyConsumer").set("p", 10.0);
     * }</pre>
     */
    public Instance newFile(NewFile file) {
        try (var arena = Arena.ofConfined()) {
            var out = arena.allocate(JAVA_INT);
            Native.invoke(Native.new_file, pointer(), file.segment(arena), out);
            return instance(out.get(JAVA_INT, 0));
        }
    }

    /** Values on which files disagree. Goes through the whole dataset. */
    public List<Conflict> conflicts() {
        record Raw(int object, int property, int[] files) {}
        List<Raw> all;
        try (var arena = Arena.ofConfined()) {
            var out = arena.allocate(16, 8);
            Native.invoke(Native.conflicts, pointer(), out, out.asSlice(8, 8));
            all = Native.structsAt(out, 0, Native.CONFLICT,
                    c -> new Raw(c.get(JAVA_INT, 0), c.get(JAVA_INT, 4), Native.idsAt(c, 8)));
        }
        return all.stream().map(c -> new Conflict(object(c.object()), profiles().property(c.property()),
                Arrays.stream(c.files()).mapToObj(this::instance).toList())).toList();
    }
    /** Objects that are referred to, but that no file describes. */
    public CimObjects<CimObject> unresolved() {
        return list(Native.unresolved);
    }
    /** Objects that files add to, but that none defines, for example because the EQ is not loaded. */
    public CimObjects<CimObject> undefined() {
        return list(Native.undefined);
    }
    private CimObjects<CimObject> list(java.lang.invoke.MethodHandle h) {
        try (var arena = Arena.ofConfined()) {
            var out = arena.allocate(Native.IDS);
            Native.invoke(h, pointer(), out);
            return CimObjects.of(this, Native.ids(out));
        }
    }

    /**
     * Writes the files of the dataset, as {@link WriteOptions} says: into a directory, or a zip if the path ends
     * in {@code .zip}. Renewing headers is one commit.
     * <p>With {@link WriteOptions.Format#BINARY}, or a path ending in {@code .chb}, the whole dataset goes into
     * one file in the binary format of cimhare, for caching; read it back with {@link #read}.
     */
    public WriteReport write(Path path, WriteOptions options) {
        return write((arena, report) -> Native.call(Native.write_files, pointer(), Native.str(arena, path.toString()),
                options.segment(arena, this), report));
    }
    private interface Writer {
        int write(Arena arena, MemorySegment report);
    }
    private WriteReport write(Writer writer) {
        try (var arena = Arena.ofConfined()) {
            var report = arena.allocate(Native.WRITE_REPORT);
            int status = writer.write(arena, report);
            // copy everything before the next call frees it
            record File(int file, String name, String id, String supersedes, boolean isNew) {}
            var rows = Native.structsAt(report, 8, Native.MISSING, m -> m.toArray(JAVA_INT));
            boolean ok = status == Native.OK;
            String error = status == Native.FORMAT && !rows.isEmpty() ? Native.lastError() : null;
            if (error == null) Native.check(status);
            int[] staleIds = ok ? Native.idsAt(report, 24) : new int[0];
            var files = Native.structs(report.get(ADDRESS, 40), report.get(JAVA_LONG, 0), Native.WRITTEN,
                    f -> new File(f.get(JAVA_INT, 0), Native.textAt(f, 8), Native.textAt(f, 24), Native.textAt(f, 40),
                            f.get(JAVA_BOOLEAN, 56)));
            var notLoaded = Native.textsAt(report, 48);
            var missing = rows.stream().map(r -> new WriteReport.Missing(instance(r[0]), object(r[1]),
                    profiles().property(r[2]), object(r[3]))).toList();
            if (error != null) throw new WriteException(error, missing);
            return new WriteReport(files.stream().map(f -> new WriteReport.Written(instance(f.file()), f.name(), f.id(),
                    f.supersedes(), f.isNew())).toList(), missing, notLoaded,
                    Arrays.stream(staleIds).mapToObj(this::instance).toList());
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
     * Writes a CIM/XML difference model for each file that changed since the checkpoint: {@code dm:DifferenceModel}, or
     * {@code dcatcim:DifferenceSet} for the Network Codes. {@code EQ.xml} gives {@code EQ_diff.xml}, in a directory, or
     * in a zip if the path ends in {@code .zip}. Files whose data is the same are left out.
     *
     * <pre>{@code
     * var before = ds.checkpoint("before");
     * line.setR(0.5);
     * ds.writeDifferences(Path.of("out"), before);
     * }</pre>
     *
     * <p>Each difference supersedes the model that it starts from, which must be as it was read or written: a file that
     * was already changed at the checkpoint is refused. A changed file gets a new header, as with {@link #write}, and the
     * difference has the same id, so the next one can start from it. That is a change like any other: after
     * {@link #undoTo}, it drops the undone changes and the checkpoints among them, also {@code since}.
     * <p>A file added or removed since is refused, unless {@link WriteOptions#withProfiles} or
     * {@link WriteOptions#withFiles(Instance...)} leave it out. The format and headers of the options keep their defaults.
     */
    public WriteReport writeDifferences(Path path, Checkpoint since, WriteOptions options) {
        return write((arena, report) -> Native.call(Native.write_differences, pointer(),
                Native.str(arena, path.toString()), since.pointer(), MemorySegment.NULL,
                options.segment(arena, this), report));
    }
    /** The same with default options. */
    public WriteReport writeDifferences(Path path, Checkpoint since) {
        return writeDifferences(path, since, WriteOptions.defaults());
    }
    /**
     * Writes a difference model for each file that is not the same as in {@code base}, another dataset with the same
     * profiles. Applied to the file of {@code base}, it gives the one of this dataset, with its id.
     *
     * <pre>{@code
     * try (var old = Cgmes3Dataset.read(Path.of("SSH_0830.xml")); var ds = Cgmes3Dataset.read(Path.of("SSH_0930.xml"))) {
     *     ds.writeDifferences(Path.of("out"), old);
     * }
     * }</pre>
     *
     * <p>Files are paired by their profiles and modeling authority set; for files chosen with
     * {@link WriteOptions#withFiles(Instance...)} the profiles are enough if only one file of {@code base} has them.
     * Objects are the same if their identifiers are, numbers if their values are. {@code base} is never changed.
     */
    public WriteReport writeDifferences(Path path, Dataset base, WriteOptions options) {
        return write((arena, report) -> Native.call(Native.write_differences, pointer(),
                Native.str(arena, path.toString()), MemorySegment.NULL, base.pointer(),
                options.segment(arena, this), report));
    }
    /** The same with default options. */
    public WriteReport writeDifferences(Path path, Dataset base) {
        return writeDifferences(path, base, WriteOptions.defaults());
    }

    /**
     * Runs a SPARQL query, {@code SELECT} or {@code ASK}:
     *
     * <pre>{@code
     * for (Row row : ds.query("SELECT ?line ?r { ?line cim:ACLineSegment.r ?r FILTER(?r > 1) }")) {
     *     System.out.println(row.object("line").get("name") + " " + row.getDouble("r", 0));
     * }
     * }</pre>
     *
     * <p>The prefixes of the profiles ({@code cim}, {@code eu}, …) are declared, and {@code rdf}, {@code rdfs},
     * {@code xsd}, {@code md}, {@code dcat} and {@code dct}. The query sees what all files say together;
     * <code>GRAPH ?file { … }</code> takes one file, by the IRI of its model.
     * <p>In an open edit it sees the dataset as it was before.
     *
     * @throws QueryException if it is not valid, or not supported ({@code CONSTRUCT}, {@code DESCRIBE}, {@code SERVICE},
     *         updates), or takes too long ({@link QueryTimeoutException})
     */
    public QueryResult query(String text, QueryOptions options) {
        try (var arena = Arena.ofConfined()) {
            var out = arena.allocate(ADDRESS);
            Native.invoke(Native.query, pointer(), Native.str(arena, text), options.segment(arena, this), out);
            var result = out.get(ADDRESS, 0);
            try {
                return new QueryResult(this, result);
            } finally {
                Native.raw(Native.result_free, result);
            }
        }
    }
    /** The same with default options. */
    public QueryResult query(String text) {
        return query(text, QueryOptions.defaults());
    }

    /**
     * Checks the dataset with SHACL shapes:
     *
     * <pre>{@code
     * for (var r : ds.validate(Shapes.load(Path.of("CGMES/SHACL"))).results()) {
     *     System.out.println(r.severity() + " " + r.iri() + " " + r.property() + " " + r.message());
     * }
     * }</pre>
     *
     * <p>Each shape file runs on what it is for, by its name and the headers of the files: those of a profile on each
     * file with that profile, those across profiles on the files of each operator and on the merged model.
     * {@link Report#runs} has what ran, and {@link ValidateOptions#withScope} chooses instead.
     * <p>In an open edit it sees the dataset as it was before.
     */
    public Report validate(Shapes shapes, ValidateOptions options) {
        try (var arena = Arena.ofConfined()) {
            var out = arena.allocate(ADDRESS);
            Native.invoke(Native.validate, pointer(), shapes.pointer(), options.segment(arena, this), out);
            var report = out.get(ADDRESS, 0);
            try {
                return new Report(this, report);
            } finally {
                Native.raw(Native.report_free, report);
            }
        }
    }
    /** The same with default options. */
    public Report validate(Shapes shapes) {
        return validate(shapes, ValidateOptions.defaults());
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
            var made = new Checkpoint(this, out.get(ADDRESS, 0), label);
            shared.checkpoints.values().removeIf(c -> c.get() == null);
            shared.checkpoints.put(made.number, new WeakReference<>(made));
            return made;
        }
    }
    void released(Checkpoint c) {
        shared.checkpoints.remove(c.number);
    }
    record Held(long number, boolean isValid) {}
    /** Those the C library holds, oldest first. */
    List<Held> held() {
        try (var arena = Arena.ofConfined()) {
            var out = arena.allocate(16, 8);
            Native.invoke(Native.checkpoints, pointer(), out, out.asSlice(8, 8));
            return Native.structsAt(out, 0, Native.CHECKPOINT_INFO, c -> new Held(c.get(JAVA_LONG, 0), c.get(JAVA_BOOLEAN, 24)));
        }
    }
    /** The checkpoints that are not closed, oldest first. */
    public List<Checkpoint> checkpoints() {
        return held().stream().map(h -> shared.checkpoints.get(h.number())).filter(Objects::nonNull)
                .map(WeakReference::get).filter(Objects::nonNull).toList();
    }
    /** The oldest checkpoint that can be used; null if none. */
    private Checkpoint oldest() {
        return checkpoints().stream().filter(Checkpoint::isValid).findFirst().orElse(null);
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
    /** Commits since the oldest valid checkpoint, oldest first; empty if none is held. */
    public List<Commit> history() {
        var c = oldest();
        return c == null ? List.of() : c.history();
    }
    /** Net changes since the oldest valid checkpoint; empty if none is held. */
    public Changes changes() {
        var c = oldest();
        return c == null ? Changes.none(this) : c.changes();
    }
    /** Net changes since the checkpoint. */
    public Changes changes(Checkpoint checkpoint) {
        return checkpoint.changes();
    }

    /**
     * Calls the listener after each commit, undo and redo, on the thread that made it. Close the result to stop. An
     * exception in the listener is logged and does not undo anything.
     */
    public Subscription subscribe(Consumer<Event> listener) {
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
            String message = Native.textAt(e, 16); // before Changes.read makes calls
            var changes = Changes.read(target.dataset(), e.get(ADDRESS, 32), e.get(JAVA_LONG, 40));
            // an edit open on this thread has nothing to do with what the listener changes
            var edits = target.dataset().shared.edits;
            var open = edits.remove(Thread.currentThread());
            try {
                target.listener().accept(new Event(kind, number, message, changes));
            } finally {
                // unless the listener ended it
                var edit = open == null ? null : open.get();
                if (open != null && (edit == null || edit.isOpen())) edits.put(Thread.currentThread(), open);
            }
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
