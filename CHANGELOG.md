# Changelog

All notable changes are listed here. The format follows [Keep a Changelog](https://keepachangelog.com/), and
versions follow [Semantic Versioning](https://semver.org/); during the 0.x beta, any version may break the API,
the C ABI and the binary format.

## 0.3.0 – 2026-12-31

SPARQL queries and SHACL validation, in Python, Java, C and on the command line.

### New

- **SPARQL queries:** `ds.query("SELECT …")` in Python and Java, `cimhare query` on the command line, `cimhare_query` in C.
  - `SELECT` and `ASK` of SPARQL 1.1 run on the dataset itself, and give objects and numbers. In Python, a result also
    goes to Arrow.
  - Values have the types of the profiles. With text values, queries written for stores that do not know the profiles
    run as they are.
  - `GRAPH` takes one model by its id, or one file by its name. `graph_name` (Java: `graphName`) gives the graph of a file.
  - A result warns about parts of the query that can never match. A query can have a timeout.
- **SHACL validation:** `ds.validate()` in Python and Java, `cimhare validate` on the command line, `cimhare_validate` in C.
  - `cimhare-entsoe` contains the shapes that ENTSO-E publishes. `load_shapes` (Java: `Shapes.load`) reads others, and
    `cimhare codegen --shapes` puts them into your own packages.
  - All of SHACL Core, tested with the suite of the W3C, and rules and targets in SPARQL.
  - Shapes run on what they are for: one file, the model of an operator, or the merged model. The report lists what could
    not be checked.
  - `severity` leaves out what is less serious, `limit` stops each shape after a number of results, and `timeout` stops rules
    in SPARQL that take too long.
  - `report.write_turtle(path)` (Java: `writeTurtle`) writes an `sh:ValidationReport` for other tools.
- **Values that a file repeats:** `get_all` (Java: `getAll`, C: `cimhare_get_all`) also gives the targets of an association,
  from both sides, each with the file that says it.
- **IRIs of enumeration values:** in Python they are an `EnumValue`, a `str` with `iri`; in Java `Literal` has `iri()`; in C,
  `object` is the id of the literal.
- **Rust:** the crates `cimhare-query` and `cimhare-shacl`.

### Changed

- Reading warns if a file gives more values than the profiles allow (`TooManyValues`), such as two `TieFlow.Terminal`, and
  if two files have the same model id (`SameModel`). **With `strict`, both are errors.**
- An object whose UUID has capital letters has the IRI `urn:uuid:…`, as others have; it was `_…`, which is not an absolute
  IRI. The letters stay as in the file. Write `.chb` files of 0.2.0 again.
- An IRI in a property that the profiles do not declare is an `Iri`, no longer plain text. In Python an `Iri` is also a
  `str`; in C it has the type `CIMHARE_TYPE_IRI`.
- **Python:** the attribute `IdentifiedObject.mRID` is `mRID`, as in Java, with `has_mRID`, `set_mRID` and `unset_mRID`; it
  was `m_rid`. `mrid`, the identifier that every object has, does not change. In Python and Java, the constant with the IRI
  of the attribute is `MRID`; it was `M_RID`.
- `documentation` is clean HTML: no namespaces in the tags, and `<` in the text is escaped. Javadoc of generated classes
  shows that HTML, without warnings, and Python docstrings have it as plain text.

### Fixed

- Written files have names that all systems allow: `:`, `?` and others become `_`, and `NUL.xml` becomes `_NUL.xml`. Before,
  a dataset read under a name with `:` was written as an empty file on Windows.
- Python on Windows: a file in a folder that does not exist raises `FileNotFoundError`, and one without access
  `PermissionError`. Before, they were other kinds of `OSError`.

## 0.2.0 – 2026-12-27

One typed package for all ENTSO-E profiles, difference models, typed creation of objects, and a Java API on a par with
Python. It breaks code written for 0.1.0, above all in Java.

### New

- **Difference models:** `dm:DifferenceModel`, and `dcatcim:DifferenceSet` of the Network Codes.
  - `ds.apply(…)` applies them as one commit. `read` and `add` take them among the other files, in any order.
  - One that does not fit the model is refused with all conflicts (`DifferenceError`, Java: `DifferenceException`), or
    applied as far as possible with `on_conflict="ignore"`.
  - `ds.write_differences(path, since=checkpoint)` (Java: `writeDifferences`) writes what changed since a checkpoint, also
    backwards after `undo_to`, and `new.write_differences(path, base=old)` the way from one dataset to another.
- **Files of a dataset:**
  - `ds.instance("EQ")` gives the only file with a profile, `ds.instances_of("EQ")` (Java: `instancesOf`) all of them. The
    typed packages have the keywords as constants, such as `Profiles.EQ`.
  - `ds.remove(file)` takes a file out with all that it says, for example to replace the SSH of one hour by the next.
    `is_removed` (Java: `isRemoved`) tells whether that was done.
- **Typed creation:** `ds.create_ac_line_segment()` in Python, `ds.createACLineSegment()` in Java, for each class that a
  profile defines, with the mRID where the profiles make it mandatory.
- **Java has what only Python had:**
  - `Dataset`: `create`, `delete`, `conflicts`, `unresolved`, `undefined`, `checkpoints`, and `history` and `changes`
    without a checkpoint.
  - `CimObject`: `instances`, `getAll`, `referrers`, `isA`, `toMap`, and `set` in a given file. `CimObjects`: `set` and
    `setEach` for many objects at once, `followPairs`.
  - `Instance`: `profiles`, `header`, `describe`. The fields of a `Header` can be set.
  - `Changes` with `created`, `deleted`, `changed` and `touches`, from `Commit.changes()` and in `Event`. `Event.Kind.LOAD`
    tells a load from an edit.
  - Typed classes: `addTerminals(…)` and `removeTerminals(…)` for associations with several targets.
  - Reading from memory (`Input`), with several profile sets, and with `ReadOptions.withNamespaceAliases`.
  - `Table`: `objects`, `iris` and `invalid`. `ProfileSet`: `name` and `diagnostics`. `Checkpoint.isValid`.
- **C:** the same, with `cimhare_apply`, `cimhare_difference_conflicts`, `cimhare_write_differences`, `cimhare_instances`,
  `cimhare_instance_of`, `cimhare_instances_of`, `cimhare_edit_remove`, `cimhare_instance_is_removed`,
  `cimhare_instance_describe`, `cimhare_object_instances`, `cimhare_object_values`, `cimhare_get_all`, `cimhare_referrers`,
  `cimhare_conflicts`, `cimhare_unresolved`, `cimhare_undefined`, `cimhare_edit_set_many`, `cimhare_checkpoints`,
  `cimhare_commit_changes`, `cimhare_refused_by`, `cimhare_profiles_describe` and `cimhare_profiles_same`.
- **Documentation:** <https://cimhare.readthedocs.io>. Its Python and Java examples are tests.

### Changed

- **Packages:** `cimhare-entsoe` replaces `cimhare-cgmes24`, `cimhare-cgmes3` and `cimhare-nc25`. In Python,
  `import cimhare_cgmes3 as cgmes3` becomes `from cimhare_entsoe import cgmes3`. In Java only the dependency changes, to
  `io.github.jeandemanged:cimhare-entsoe`.
- **Superclasses:** `ClassInfo.superclasses` gives all of them, nearest first, and `subclasses` all subclasses; they gave one
  level. `direct_superclasses` and `direct_subclasses` (Java: `directSuperclasses`, `directSubclasses`) give that.
- **No internal numbers:** in Python, `ClassInfo`, `PropertyInfo`, `EnumInfo` and `LiteralInfo` have no `id` any more, and
  `Object.class_info` gives the class of an object. For Java, see below.
- **Changes:** `created` and `deleted` of `Changes` are about whole objects: an SSH file that starts to describe a line of EQ
  does not create it. `touches` finds an object by the classes it had at the time.
- **Listeners:** what a listener changes is no longer part of an edit that is open on its thread.
- **CGMES 3.0** only has its 11 current profiles: no drafts, and one file header profile instead of two.
- **Binary format:** it also keeps the model ids that a file had before. Write `.chb` files of 0.1.0 again.
- `wrap` refuses a dataset that already has the classes of another typed package.
- **Java.** Typed classes must be generated again:
  - Setters join the open `edit` of their thread and wait for its `commit()`, as in Python; they were commits of their own.
    A thread can have one open edit per dataset.
  - No more ids of objects, classes, properties, enumerations and literals (`id()`, `classId()`, `ids()`,
    `objects(int)`, …). `CimObject.classInfo()` gives the class of an object.
  - Files are `Instance` objects instead of numbers, and `newFile` takes a `NewFile` or profile keywords.
  - `CimObjects<T>` replaces `Objects` and `TypedObjects`, and `has` replaces `hasTyped`.
  - `Table` finds columns by path (`t.doubles("r")`) and gives objects instead of ids. `isPresent(path, row)` replaces the
    presence bitmap.
  - `get` returns a text with a language as a `LangString`. `Compound` has its class and parts instead of its owner, and
    `Change` all values of an attribute.
  - `WriteReport` lists the files written instead of `fileCount`. `Deletion` and `DeleteRefusedException` have the
    references that would be removed, or that refuse. `Commit` is a class, without `changeCount`.
  - `Dataset.subscribe` returns a `Subscription`, whose `close` throws no checked exception.
  - Descriptions of classes, properties, enumerations and profiles are equal between a profile set and its datasets.
- **C:** the ids of files are no longer `0` to the number minus 1. `cimhare_read` and `cimhare_dataset_add` take
  `cimhare_input`, a path or bytes. `cimhare_deletion` and `cimhare_new_file` take structs, `cimhare_write_report` lists the
  files, compounds have their parts, `cimhare_change` has all values, and `cimhare_read_options` has new fields.

### Fixed

- Files with only SHACL constraints are no longer listed as profiles. In CGMES 3.0, a keyword such as `EQ` was refused as
  not unique because of them.
- Java and C left changes of file headers out of the history, the net changes and the listeners.
- When no single file can take a new object or value, the error names the files to choose from.
- The documentation said that an unchanged file is written back byte for byte. Its content is the same, but line ends,
  spaces and the like can differ.

## 0.1.0 – 2026-12-21

First beta release, for Python, Java (25+), C and the command line.

- **Profiles:** import of RDFS and PROF files, and a model of them: classes, properties, enumerations, and multiplicities
  per profile.
- **Reading:** CIM/XML, Turtle, N-Triples and TriG, from files, zips (also nested) and directories, in parallel. Repairs are
  reported as warnings, or are errors with `strict`.
- **Dataset:** objects merged across files, navigation in both directions, unresolved and undefined objects, conflicts
  between files. All spellings of an identifier (`rdf:ID`, `rdf:about`, `urn:uuid:`) are one object, and `mrid()` works alike
  in CGMES 2.4.15 and 3.0.
- **Columns:** as NumPy arrays, or exported to Arrow.
- **Editing:** values, links, creation, deletion with cascade and dry run, new files and headers, checked against the
  profiles.
- **Journal:** checkpoints, history with messages, net changes, undo and redo, listeners.
- **Writing:** by file or by profile, with new headers for changed files and a check of references. CIM/XML, Turtle and TriG,
  close to the source or canonical.
- **Binary format:** a cache for whole datasets.
- **Typed classes:** for any profile set with `cimhare codegen`, in Python and Java, and packages for CGMES 2.4.15, CGMES 3.0
  and NC 2.5.
- **Command line:** `cimhare` with `inspect`, `roundtrip`, `profiles` and `codegen`.
- **Builds:** Linux (x86_64, aarch64), Windows (x86_64) and macOS (Apple silicon), as Python wheels (3.11+), Java jars with
  the native library inside, and C archives.
