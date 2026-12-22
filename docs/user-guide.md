# User guide

This guide shows the main features in Python, with the Java and C equivalents where they differ. The full API
is documented in the code: the type stubs `bindings/python/python/cimhare/__init__.pyi`, the Javadoc of
`io.github.jeandemanged.cimhare`, and the header `crates/cimhare-capi/include/cimhare.h`. The command line has
its own page, [cli.md](cli.md).

## Contents

1. [Profiles](#profiles)
2. [Reading](#reading)
3. [Objects and navigation](#objects-and-navigation)
4. [Columns and Arrow](#columns-and-arrow)
5. [Editing](#editing)
6. [Journal](#journal)
7. [Writing](#writing)
8. [Formats](#formats)
9. [Typed classes](#typed-classes)
10. [Java](#java)
11. [C](#c)

## Profiles

A **profile set** is what cimhare knows about the data: classes, properties, enumerations and the profiles
(EQ, SSH, …) they belong to. It comes from RDFS files, and optionally PROF files:

```python
import cimhare

cgmes = cimhare.load_profiles("CGMES-3.0/RDFS")
nc = cimhare.load_profiles("NCP/RDFS", "NCP/PROF")
both = cimhare.load_profiles("CGMES-3.0/RDFS", "NCP/RDFS", "NCP/PROF", name="CGMES 3.0 + NC")
```

Each argument is a file or a directory of `.rdf` files; together they form one set. The import is cached in the
user's cache directory, keyed by the content of the files, so loading again takes milliseconds
(`cache=False` to skip the cache). Problems in the RDFS files are in `profiles.diagnostics`.

The set can be explored:

```python
for p in cgmes.profiles:
    print(p.keyword, p.title, p.version, p.iri)       # EQ, "Core Equipment Vocabulary", …

line = cgmes.class_info("ACLineSegment")
print(line.documentation, [c.name for c in line.superclasses])
r = line.property("r")
print(r.type, r.unit, r.multiplicity(cgmes.profile("EQ")))
for lit in cgmes.enumeration("UnitSymbol").literals:
    print(lit.name, lit.documentation)
```

**PROF files.** From NC on, ENTSO-E describes each profile in a PROF file: its name as data files declare it
(`https://ap.cim4.eu/Contingency/2.3`), and its resources (vocabulary, constraints, specification). NC data
can only be matched to its profiles when the PROF files are loaded with the RDFS. CGMES 2.4.15 and 3.0 do
not need them. `profile.resources_with(cimhare.Role.CONSTRAINTS)` lists the SHACL files of a profile.

`profiles.classes` gives constants for names, checked when used: `C = cgmes.classes`, then
`C.ACLineSegment` and `C.ACLineSegment.r` wherever a class or property name is expected.

## Reading

```python
ds = cimhare.read("grid.zip", "boundary/", profiles=cgmes)
```

Inputs are files, zips (also nested), directories, or `bytes`. With several profile sets
(`profiles=[cgmes24, cgmes3]`), each file's header decides which set is used; with one, it is used whatever the
headers say. Files are read in parallel (`threads=`).

Mistakes in files are repaired and listed in `ds.warnings` (`kind`, `file`, `line`, `message`); with
`strict=True` the first one raises `ReadError` instead. Values that cannot be read are kept as `Invalid`, so
nothing is lost.

`ds.add(*inputs)` reads more files into the same dataset. `namespace_aliases` reads a namespace as another one;
the ENTSO-E namespaces of CGMES 3.0 in TriG (`https://cim.ucaiug.io/ns#`) are known already, and files are
written back with the namespace they were read with.

**Files of a dataset.** `ds.instances` lists the files (instances), each with its `name`, `profiles` and
`header` (`id`, `created`, `scenario_time`, `version`, `dependent_on`, `supersedes`, …).

## Objects and navigation

```python
line = ds["_c2ba6a8e-…"]          # by IRI or mRID; KeyError if unknown
line = ds.get("_c2ba6a8e-…")      # or None
print(line.class_name, line.name, line.r)

for region in ds.objects("GeographicalRegion"):
    for sub in region.Regions:
        for station in sub.Substations:
            print(region.name, sub.name, station.name)
```

Properties are attributes of the object, by their CIM name; `line["r"]` and `line["ACLineSegment.r"]` work too.

`line.iri` is the identifier as cimhare keeps it: `urn:uuid:…` for UUIDs, however the file writes
them (`rdf:ID="_…"`, `#_…` or `urn:uuid:…`). `line.mrid` (`mrid()` in Java) is the CIM mRID: the
`IdentifiedObject.mRID` value if a file gives one, as CGMES 3.0 files do, otherwise the identifier
without `urn:uuid:` and a leading `_`, which is where CGMES 2.4.15 files carry it.
An association gives its target, or for a "many" end a list of targets. Inverse ends work as well
(`station.VoltageLevels`), whether or not the files write them. `line.referrers()` lists what points to an
object.

An object can be described by several files (EQ and SSH): values are merged. `ds.conflicts` lists values on
which files disagree; `line.instances` lists the files that describe it.

**Unresolved and undefined objects.** A reference to an object that no loaded file describes gives an
*unresolved* object, which has an IRI and nothing else (`is_resolved` is false): typically a boundary set that
was not loaded. `ds.unresolved` lists them, and `ds.undefined` the objects that no file defines in a profile
that defines their class.

**Sets of objects.** `ds.objects(class_name)` returns an `Objects`, with subclasses included. It can be
indexed and sliced, and followed in one call:

```python
stations = ds.objects("Substation")
bays = stations.follow("VoltageLevels").follow("Bays")
```

## Columns and Arrow

For many objects at once, columns are much faster than objects:

```python
lines = ds.objects("ACLineSegment")
t = lines.columns("name", "r", "x", "BaseVoltage/nominalVoltage")
t["r"]            # NumPy float64 array; absent values are NaN
t["name"]         # NumPy object array; absent values are None
t.iris            # the IRIs, in the same order
```

Numbers are NumPy arrays with NaN for absent values, booleans and integers are masked arrays, text and
references are object arrays. A path follows single-valued associations (`"Region/Region/name"`); for "many"
ends use `follow`. Columns are copies: editing the dataset afterwards does not change them.

`lines.set("r", t["r"] * 1.1)` sets an attribute for all objects in one edit; NaN, None and masked values
leave the object as it is.

**Arrow.** `lines.to_arrow()` gives a `pyarrow.Table` (install `cimhare[arrow]`) with `iri`, `class`, and every
attribute and single-valued association of the class, typed by the profiles: `float64`, `int64`, `bool`,
`large_string`, and dictionaries for enumerations and references. Absent values are nulls. The data is handed
over without copying the numbers. `ds.to_arrow("out/")` (`toArrow(Path)` in Java) writes one `.arrow` file
per class, which DuckDB, Polars, R, Julia or Arrow Java read directly.

## Editing

Every change goes through an edit, which is checked against the profiles and applied as one commit:

```python
with ds.edit("New impedance of L1"):
    line.r = 0.12
    line.x = 0.31
    del line.description               # remove a value
    line.BaseVoltage = ds["_bv_110"]   # set a link
```

If the block raises, nothing is changed. Outside a block, setting a value is a one-change edit.

- **Values** are checked: type, enumeration literal, multiplicity. A value goes to the file that describes the
  property for that object, following the profiles (`r` to EQ, `p` of a load to SSH). `obj.set_in(instance,
  name, value)` chooses the file.
- **Links** are kept consistent in both directions: setting `terminal.ConductingEquipment` adds the terminal to
  `equipment.Terminals`. For "many" ends, `targets.add(obj)` and `targets.remove(obj)`.
- **Creating:** `ds.create("ACLineSegment", {"name": "L9", "r": 0.1}, iri="_L9")`; the file is chosen by the
  profiles, or given with `instance=`.
- **Deleting:** `ds.delete(obj)` removes the object and the optional references to it. If other objects need
  it through a mandatory reference, the deletion is refused (`DeleteRefused`); with `cascade=True` they are
  deleted too. `dry_run=True` returns what would happen (`Deletion.objects`, `.unlinked`, `.needed_by`)
  without changing anything. Containment is not followed: deleting a substation does not delete its equipment.
- **New files:** `ssh = ds.new_file("SSH", depends_on=[eq_model_id])` adds an empty file with a header. Then
  `ssh.describe(iri, "EnergyConsumer")` adds the object to that file, even if its EQ is not loaded, and its
  SSH values can be set.
- **Headers** are edited like objects: `ssh.header.description = "…"`.

## Journal

Editing records nothing until a **checkpoint** is held; then every commit is recorded:

```python
cp = ds.checkpoint("loaded")
with ds.edit("Raise loads"):
    ...
for c in ds.history(since=cp):
    print(c.number, c.time, c.message, len(c.changes))

net = ds.changes(since=cp)     # net effect: one change per value, creations then values then deletions
ds.undo()                      # takes back the last commit
ds.redo()
ds.undo_to(cp)                 # back to the checkpoint
cp.release()                   # or let it be garbage collected
```

Several checkpoints can be held; the oldest one held bounds what is kept. Undoing a deletion brings back the
same objects, and their `Object` handles work again.

**Listeners** are called after each commit, with its changes:

```python
sub = ds.subscribe(lambda changes: print(changes.message, len(changes)))
...
sub.close()
```

They are called with no lock held, one at a time, so they can read and edit the dataset; their own edits are
delivered after the current ones. An exception in a listener is logged and does not undo the commit.

Loading files with `ds.add(..., record=True)` while a checkpoint is held makes the load a commit, which `undo`
removes.

## Writing

```python
report = ds.write("out/")                          # every file, into a directory
report = ds.write("out.zip", profiles=["SSH", "SV"])
report = ds.write("out/", instances=[ds.instances[0]])
```

One file is written per instance; `profiles` (keywords) or `instances` choose which. Existing files are never
overwritten. Files look like their sources (prefixes, identifier style, order), and an unchanged file
keeps its content, though line ends and spaces can differ; `canonical=True` writes a normalised form where the same content always gives
the same bytes.

**Headers.** With `headers="auto"` (the default), each file that changed since it was read gets a new header:
a new model id, `created` now, `Supersedes` the old id, the version plus one, and `DependentOn` pointing to the
new ids of files written with it. Unchanged files keep their header. `"new"` renews every file written,
`"keep"` none. The new headers stay in the dataset, so writing again gives the same ids, and `undo` takes them
back.

**The report** (`WriteReport`) lists:

- `files`: each file written, with its old and new id;
- `missing`: references that neither the file nor a file it depends on defines;
- `not_loaded`: dependencies that are not in the dataset, so their references could not be checked (a
  boundary set, for example);
- `stale`: files not written that still name an old id in `DependentOn`, such as a TP when only its SSH was
  written. Write them too to keep the set consistent.

With `check="error"`, nothing is written if something is missing, and `WriteError.missing` lists it;
`check="off"` skips the check.

## Formats

| Format | Read | Write | Notes |
| --- | --- | --- | --- |
| CIM/XML (RDF/XML) | yes | yes | `md:FullModel` and DCAT headers; difference models are recognised and refused for now |
| Turtle, N-Triples | yes | Turtle | |
| TriG | yes | yes | one named graph per file, named by its model id |
| cimhare binary (`.chb`) | yes | yes | whole dataset, for caching |
| Arrow IPC (`.arrow`) | | export | one table per class, for analysis; cannot be read back |

The format of an input is recognised from its content. For writing, `format="cimxml" | "turtle" | "trig" |
"binary"` (`WriteOptions.Format` in Java); a path ending in `.chb` writes the binary format whatever the option.

**Binary format.** `ds.write("grid.chb")` (`ds.write(Path.of("grid.chb"))` in Java) saves the whole dataset in
one file, which reads back about ten times faster than CIM/XML: `cimhare.read("grid.chb", profiles=cgmes)`. It is a cache, not an exchange format: only
cimhare reads it, with the same profiles (checked by a fingerprint), and the file format may change between
beta versions. The journal is not saved.

## Typed classes

A generated package gives a class per CIM class, with typed accessors, and carries its profiles, so reading
needs no RDFS files. Ready-made packages exist for CGMES 2.4.15 (`cimhare_cgmes24`), CGMES 3.0
(`cimhare_cgmes3`) and NC 2.5 (`cimhare_nc25`).

```python
import cimhare_cgmes3 as cgmes3

ds = cgmes3.read("MicroGrid.zip")
for line in ds.ac_line_segments():           # subclasses included
    if line.has_r():
        print(line.name, line.r)             # float | None
    line.set_r(0.1)
    for t in line.terminals:
        print(t.connectivity_node)
equipment = ds.conducting_equipments()       # each object comes as its most specific class
line = ds.ac_line_segment("_L1")             # by IRI
print(cgmes3.ACLineSegment.info().documentation)
```

Everything is importable from the package (`cgmes3.ACLineSegment`, `cgmes3.UnitSymbol`); inside, each class
has its own module (`cimhare_cgmes3/classes/ac_line_segment.py`), with the enumerations in `enums.py` and the
dataset in `dataset.py`, so that editors read and complete them. Collections are typed for type checkers:
`ds.ac_line_segments()` is an `Objects[ACLineSegment]`.

Objects are created with one method per class, and setters join the `edit` block like any other change:

```python
with ds.edit("Add line L9"):
    line = ds.create_ac_line_segment()       # new urn:uuid:, or give iri= and instance=
    line.set_name("L9")
    line.set_r(0.12)
    ds.create_terminal().set_conducting_equipment(line)   # also fills line.terminals
```

Where the profiles make the mRID mandatory (CGMES 3.0, NC), it is filled in from the identifier.

The typed dataset is a `cimhare.Dataset`: editing, journal and writing are the same. `cgmes3.wrap(ds)` adds typed
access to a dataset read with the core API, and `cgmes3.check(ds)` verifies its profiles match the package.

**Your own profiles.** `cimhare codegen` generates a package for any profile set:

```
cimhare --profiles MyProfiles/RDFS codegen --name myprofiles --lang python,java \
    --java-package com.example.myprofiles --out generated/
```

Names follow each language's style; names that collide with reserved words or with other members get a
trailing underscore (`switch_()` in Java). Enumeration literals keep their case (`UnitSymbol.s` and
`UnitSymbol.S` both exist). `--no-docs` leaves the documentation of the RDFS files out, `--no-profiles` the
profiles themselves (then reading needs them given).

## Java

The Java API mirrors the Python one. Values are read without boxing: `hasR()` and `r()` (which throws when
absent) or `rOr(default)`; columns come as `double[]` plus a bitmap of present values.

```java
import io.github.jeandemanged.cimhare.*;

try (var profiles = ProfileSet.load(Path.of("CGMES-3.0/RDFS"));
     var ds = Dataset.read(profiles, Path.of("grid.zip"))) {
    var r = profiles.classInfo("ACLineSegment").property("r");
    for (CimObject line : ds.objects("ACLineSegment"))
        if (line.has(r)) System.out.println(line.iri() + " " + line.getDouble(r, Double.NaN));

    var cp = ds.checkpoint("loaded");
    try (var e = ds.edit("New impedance")) {
        ds.get("_L1").set("r", 0.12);
        e.commit();                       // closing without commit drops the edit
    }
    var report = ds.write(Path.of("out"), WriteOptions.defaults().withProfiles("SSH"));
}
```

With the generated classes (`io.github.jeandemanged:cimhare-cgmes3`):

```java
import io.github.jeandemanged.cimhare.cgmes3.*;

try (var ds = Cgmes3Dataset.read(Path.of("MicroGrid.zip"))) {
    for (ACLineSegment line : ds.acLineSegments())
        System.out.println(line.name() + " " + line.rOr(0.0));
}
```

Every change that a thread makes while it has an open `edit` is part of it, also through setters; without one, each
change is a commit of its own. Reads give the old values until the commit, and objects created in the edit can be
read after it:

```java
try (var e = ds.edit("Add line L9")) {
    ACLineSegment line = ds.createACLineSegment();   // new urn:uuid:, with its mRID
    line.setName("L9");
    line.setR(0.12);
    Terminal t = ds.createTerminal();
    t.setConductingEquipment(line);                  // the same as line.addTerminals(t)
    e.commit();
}
```

Collections are `CimObjects<T>`: read-only lists that also read or follow all their objects at once. Columns are
found by their path, and files are `Instance` objects:

```java
CimObjects<ACLineSegment> lines = ds.acLineSegments();
Table t = lines.columns("r", "BaseVoltage/nominalVoltage");
double[] r = t.doubles("r");                       // NaN where absent; t.isPresent("r", row) tells
CimObjects<CimObject> nodes = lines.follow("Terminals/ConnectivityNode");

for (Instance file : ds.instances()) System.out.println(file.name());
var report = ds.write(Path.of("out"));
for (var m : report.missing())                     // references that reach no object
    System.out.println(m.file().name() + ": " + m.object() + " " + m.property().name() + " " + m.target().iri());
```

Files know their profiles and header, and objects their files. Setting a header field is an edit like any other:

```java
Instance eq = ds.instances().get(0);
System.out.println(eq.profiles() + " " + eq.header().id() + " " + eq.header().scenarioTime());

Instance ssh = ds.newFile(NewFile.of("SSH").withDependentOn(eq.header().id()));
ssh.header().setDescription("Day ahead");
ssh.describe("_L1", "ACLineSegment");              // adds to an object that EQ defines

line.instances();                                  // the files that describe it
line.getAll("name");                               // every value, with its file
line.referrers();                                  // every reference to it
for (Conflict c : ds.conflicts()) System.out.println(c.object() + " " + c.property().name() + " " + c.files());
```

Attributes of many objects are set in one call, and one commit: `lines.set("r", 0.1)` gives all the same value,
`lines.setEach("r", values)` one each (NaN or null leaves an object as it is). After a write, `report.files()` lists
the files written, with their model ids.

Checkpoints, history and listeners tell what changed:

```java
try (var cp = ds.checkpoint("before the study")) {
    line.setR(0.2);
    for (Commit c : ds.history()) System.out.println(c.message() + ": " + c.changes().changed());
    if (ds.changes().touches("ACLineSegment", "r")) recompute();
    ds.undoTo(cp);                                 // cp.isValid() until a change after an undo drops what it needs
}
```

Files can also come from memory, and the headers choose among several profile sets:
`Dataset.read(List.of(cgmes3, nc), ReadOptions.defaults(), List.of(Input.of(path), Input.of("ssh.xml", bytes)))`.
`object.toMap()` gives everything the files say about an object.

Requirements: Java 25 or newer, run with `--enable-native-access=ALL-UNNAMED` (or the module name
`io.github.jeandemanged.cimhare`). The jar contains the C library for Linux x86_64 and aarch64, Windows x86_64
and macOS aarch64; `-Dcimhare.library=PATH` or `CIMHARE_LIBRARY` uses another build. `ProfileSet`, `Dataset`
and `Edit` are closeable; resources forgotten are freed by the garbage collector. Always open an edit in a `try`: until
it ends, the changes of its thread wait for its commit. If one is forgotten and collected, its changes are lost, and the
next change of that thread fails with an `IllegalStateException` that says so.

## C

The C library (`libcimhare_c.so`, `cimhare_c.dll`, `libcimhare_c.dylib`) and its header `cimhare.h` come in the
archives of the GitHub releases. `crates/cimhare-capi/examples/tour.c` walks through the API. Rules:

- Every function returns a status (`CIMHARE_OK`, …); `cimhare_last_error()` describes the last failure on the
  thread.
- Strings are `cimhare_str` (pointer and length, UTF-8, not null-terminated).
- A result that the library returns (a string, a list, a struct) is valid until the next call on the same
  thread: copy what you keep.
- Objects you get from `…_new`, `…_load` or `…_read` are freed with the matching `…_free`.
- The ABI version, `cimhare_abi_version()`, is 0 during the beta: it may change without notice.
