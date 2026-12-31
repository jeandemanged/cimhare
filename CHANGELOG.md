# Changelog

All notable changes are listed here. The format follows [Keep a Changelog](https://keepachangelog.com/), and
versions follow [Semantic Versioning](https://semver.org/); during the 0.x beta, any version may break the API,
the C ABI and the binary format.

## Unreleased

- SPARQL queries: `ds.query("SELECT …")` in Python and Java, `cimhare query` on the command line, `cimhare_query` in C,
  and the crate `cimhare-query`. `SELECT` and `ASK` of SPARQL 1.1 run on the dataset itself, with the types of the
  profiles, and give objects and numbers. A result warns about parts of the query that cannot match, and goes to Arrow
  in Python. With text values, queries written for stores that do not know the profiles run as they are.
  Named graphs are the models, or the files by name.
- SHACL validation: `ds.validate(shapes)` in Python and Java, with `load_shapes` and `Shapes.load`; `cimhare validate` on
  the command line; `cimhare_shapes_load` and `cimhare_validate` in C; and the crate `cimhare-shacl`. Shapes run on what
  they are for: one file, the model of an operator, or the merged model. Rules and targets in
  SPARQL run too, with an optional timeout. The report lists what could not be checked.
  All of SHACL Core is supported, tested with the suite of the W3C.
- The report as an `sh:ValidationReport` in Turtle, for other tools: `report.write_turtle(path)` in Python, `writeTurtle` in
  Java, `cimhare validate --report FILE`, and `cimhare_report_write_turtle` in C.
- `validate` can leave out shapes that are less serious (`severity`), and stop each shape after a number of results (`limit`).
- `cimhare-entsoe` contains ENTSO-E's shapes, so that `ds.validate()` needs no argument, and `shapes()` gives them.
  `cimhare codegen --shapes` puts shapes into your own packages.
- An object whose UUID has capital letters has the IRI `urn:uuid:…`, as others have. Before it was `_…`, which is not an
  absolute IRI, and shapes on the syntax of identifiers rejected it. The letters stay as in the file.
- Reading warns if a file gives more values than the profiles allow (`TooManyValues`), such as two `TieFlow.Terminal`, and
  if two files have the same model id (`SameModel`). With `strict`, both are errors.
- `get_all` (Java: `getAll`, C: `cimhare_get_all`) also gives the targets of an association, from both sides, each with the
  file that says it.
- Values of enumerations have their full IRI: in Python they are an `EnumValue`, a `str` with `iri`; in Java `Literal` has
  `iri()`; in C `object` is the id of the literal. An IRI that is not of an object is an `Iri`, in Python also a `str`.
- Written files have names that all systems allow: `:`, `?` and others become `_`, and `NUL.xml` becomes `_NUL.xml`. Before,
  a dataset read under a name with `:` was written as an empty file on Windows.
- Python on Windows: a file in a folder that does not exist raises `FileNotFoundError`, and one without access
  `PermissionError`. Before, they were other kinds of `OSError`.
- The attribute `IdentifiedObject.mRID` is `mRID` in Python, as in Java, with `has_mRID`, `set_mRID` and `unset_mRID`.
  Before, it was `m_rid`. The constant with its IRI is `MRID` in both languages, before `M_RID`.

## 0.2.0 – 2026-12-27

One typed package for all ENTSO-E profiles, difference models, typed creation of objects, and a Java API on a par with
Python. It breaks code written for 0.1.0, above all in Java.

- One typed package, `cimhare-entsoe`, replaces `cimhare-cgmes24`, `cimhare-cgmes3` and `cimhare-nc25`. In Python,
  `import cimhare_cgmes3 as cgmes3` becomes `from cimhare_entsoe import cgmes3`. In Java only the dependency changes:
  `io.github.jeandemanged:cimhare-entsoe`, with the same packages.
- `wrap` refuses a dataset that already has the classes of another typed package. Before, its objects lost their types in
  Python, or had the wrong ones in Java.
- `ds.remove(file)` takes a file out of a dataset with all that it says, for example to replace the SSH of one hour by
  the next. It is one commit, or part of an edit. `is_removed` (Java: `isRemoved`) tells whether a file still is in the
  dataset. In C: `cimhare_edit_remove`, `cimhare_instance_is_removed`, and `cimhare_instances` for the ids of the files,
  which are no longer `0` to the number minus 1.
- Files by profile: `ds.instance("EQ")` gives the only file with a profile, and `ds.instances_of("EQ")` (Java:
  `instancesOf`) all of them. In C: `cimhare_instance_of`, `cimhare_instances_of`. The typed packages have the
  keywords as constants, such as `Profiles.EQ`.
- Difference models (`dm:DifferenceModel`, and `dcatcim:DifferenceSet` of the Network Codes) can be read. `ds.apply(…)`
  applies them to a dataset as one commit, and `read` and `add` take them among the other files, in any order: they are
  put in the order of what they supersede and depend on. One that does not fit the model is refused with all conflicts
  (`DifferenceError`, `DifferenceException`), or applied as far as possible with `on_conflict="ignore"`. In C:
  `cimhare_apply`, `cimhare_difference_conflicts`, and new fields of `cimhare_read_options`.
- Difference models can be written: `ds.write_differences(path, since=checkpoint)` (Java: `writeDifferences`) for what
  changed since a checkpoint, also backwards after `undo_to`, and `new.write_differences(path, base=old)` for the way
  from one dataset to another, such as from one hour to the next. In C: `cimhare_write_differences`.
- The binary format also keeps the model ids that a file had before. Write `.chb` files of 0.1.0 again.
- A documentation site, <https://cimhare.readthedocs.io>, whose Python and Java examples are tests.
- The README and the guide said that an unchanged file is written back byte for byte. It is not: its content is the
  same, but line ends, spaces and the like can differ.
- Files with only SHACL constraints are no longer listed as profiles. CGMES 3.0 has ten of them next to the RDFS, with
  the keywords of the profiles, so a keyword such as `EQ` was refused as not unique. The typed packages leave them out.
- The CGMES 3.0 packages only have the 11 current profile files: no drafts, and one file header profile instead of two.
- When no single file can take a new object or value, the error names the files to choose from.
- Java: the API no longer shows internal numbers. This breaks code written for 0.1.0, and typed classes must be
  generated again:
  - no more ids of objects, classes, properties, enumerations and literals (`id()`, `classId()`, `ids()`,
    `objects(int)`, …); `CimObject.classInfo()` gives the class of an object;
  - files are `Instance` objects instead of numbers, in `Dataset.instances()`, `newFile`, `Edit`, `Change` and
    `WriteReport`; `WriteReport.Missing` holds the file, objects and property themselves;
  - `CimObjects<T>` replaces `Objects` and `TypedObjects`;
  - `Table` columns are found by path (`t.doubles("r")`), have a `ValueType`, and give objects instead of ids; the
    presence bitmap is gone, `isPresent(path, row)` stays;
  - `Dataset.subscribe` returns a `Subscription`, whose `close` throws no checked exception;
  - `has` replaces `hasTyped`; what only generated code needs is in `GeneratedCode`.
- Python: `ClassInfo`, `PropertyInfo`, `EnumInfo` and `LiteralInfo` have no `id` any more, as in Java;
  `Object.class_info` gives the class of an object.
- `ClassInfo.superclasses` gives all superclasses, nearest first, and `subclasses` all subclasses; they gave one
  level. `direct_superclasses` and `direct_subclasses` (`directSuperclasses()`, … in Java) give that. The same in C.
- Java: descriptions of classes, properties, enumerations and profiles are equal between a profile set and the
  datasets read with it.
- `Changes.created` and `deleted` are about whole objects: an SSH file that starts to describe a line of EQ does not
  create it. `touches` finds an object by the classes it had at the time, also when a file calls it just an `Equipment`.
- What a listener changes is no longer part of an edit that is open on its thread.
- Typed creation: `ds.createACLineSegment()` in Java, `ds.create_ac_line_segment()` in Python, for each class that a
  profile defines, with the mRID where the profiles of its file make it mandatory.
- Java: setters join the open `edit` of their thread, as in Python, and wait for its `commit()`; they were commits of
  their own. A thread can have one open edit per dataset. `Dataset.create` and `Dataset.delete` are new, and so are
  `addTerminals(…)` and `removeTerminals(…)` for associations with several targets.
- Java: what only Python had:
  - `Instance.profiles()`, `header()` and `describe(…)`; the fields of a `Header` can be set;
  - `Dataset.conflicts()`, `unresolved()` and `undefined()`; `CimObject.instances()`, `getAll(…)`, `referrers()`, and
    `set(…)` in a given file;
  - `CimObjects.set(…)` and `setEach(…)` for many objects at once;
  - `WriteReport` lists the files written, with their model ids, and the models not loaded; it replaces `fileCount`;
  - `Deletion` has the references that would be removed, and those that refuse, instead of the objects only;
  - `newFile` takes a `NewFile`, with every header field, or only profile keywords.
  - `Commit.changes()`, and `Changes` with `created()`, `deleted()`, `changed()` and `touches(…)`, also in `Event`;
    `Change` lists all values of an attribute with several; `Commit` is a class, without `changeCount`;
    `Event.Kind.LOAD` tells a load from an edit;
  - `Dataset.checkpoints()`, `Checkpoint.isValid()`, and `history()` and `changes()` without a checkpoint;
  - reading from memory (`Input`), with several profile sets, and with `ReadOptions.withNamespaceAliases`;
  - `CimObject.isA(…)` and `toMap()`; `Compound` has its class and parts instead of its owner; `LangString` keeps the
    language of a text, which `get` returned as a plain `String`;
  - `create(…)` with values; `CimObjects.followPairs`; `Table.objects()`, `iris()` and `invalid()`;
  - `ProfileSet.name()` and `diagnostics()`; `DeleteRefusedException` with the references that refuse.
- Fixed: Java and C left changes of file headers out of the history, the net changes and the listeners.
- C: the same, with `cimhare_instance_describe`, `cimhare_object_instances`, `cimhare_get_all`, `cimhare_referrers`,
  `cimhare_conflicts`, `cimhare_unresolved`, `cimhare_undefined` and `cimhare_edit_set_many`; `cimhare_deletion` and
  `cimhare_new_file` take structs, and `cimhare_write_report` lists the files. `cimhare_read` and `cimhare_dataset_add`
  take `cimhare_input`, a path or bytes; compounds have their parts; `cimhare_change` has all
  values before and after; `cimhare_checkpoints`, `cimhare_commit_changes`,
  `cimhare_object_values`, `cimhare_refused_by`, `cimhare_profiles_describe` and `cimhare_profiles_same` are new.

## 0.1.0 – 2026-12-21

First beta release.

- Profiles: import of RDFS and PROF files, cached; the profile model (profiles and their resources, classes,
  properties, enumerations, multiplicities per profile) in Rust, Python, Java and C.
- Reading CIM/XML, Turtle, N-Triples and TriG, from files, zips (also nested) and directories, in parallel;
  `md:FullModel` and DCAT headers; ENTSO-E namespace aliases; repairs reported as warnings, or a strict mode.
- A columnar dataset: objects merged across files, navigation in both directions, unresolved and undefined
  objects, conflicts between files.
- Columns as NumPy arrays; export to Arrow, as tables or one file per class.
- Editing: values, links, creation, deletion with cascade and dry run, new files, headers; checked against
  the profiles.
- Journal: checkpoints, history with messages, net changes, undo and redo, listeners.
- Writing by file or by profile, with new headers for changed files and a reference check; CIM/XML, Turtle
  and TriG; output that looks like the source, or canonical.
- A binary format for caching whole datasets.
- Typed classes generated for any profile set (`cimhare codegen`), in Python and Java; packages for CGMES
  2.4.15, CGMES 3.0 and NC 2.5.
- Object identity: `rdf:ID`, `rdf:about` and `urn:uuid:` spellings of one object merged; `mrid()` gives the
  mRID in CGMES 2.4.15 and 3.0 alike.
- Python, Java (25+) and C interfaces, and the program `cimhare` (`inspect`, `roundtrip`, `profiles`,
  `codegen`); docstrings and type hints throughout the Python packages.
- Builds for Linux (x86_64, aarch64), Windows (x86_64) and macOS (Apple silicon): Python wheels (abi3,
  3.11+), Java jars with the native library inside, and C archives; each with its third-party licences.
