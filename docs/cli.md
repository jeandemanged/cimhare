# Command line

Build it with `cargo build --release -p cimhare-cli`; the program is `target/release/cimhare`.

```
cimhare <command> [options] <input>...
```

An input is a model file, a zip (also nested) or a directory, as everywhere in cimhare.

## Options of all commands

| Option | Meaning |
| --- | --- |
| `--profiles [NAME=]PATH` | RDFS file or directory. Can be repeated: each one is a profile set, and the headers of the files decide which is used. Paths joined by `+` form one set, such as `CGMES/RDFS+NCP/RDFS`. Default: the variable `CIMHARE_PROFILES`. Both take several sets with `;` between them. |
| `--no-cache` | Do not use the cache of imported profiles. |
| `--strict` | The first mistake in a file is an error. |
| `--threads N` | Default: one per core. |
| `--json` | Print one JSON document instead of text. Its fields are stable within a minor version. |

Results go to standard output, warnings and errors to standard error.

| Exit code | Meaning |
| --- | --- |
| 0 | Success. Warnings do not change it. |
| 1 | The command worked and found a difference (`roundtrip`), or a result worse than a warning (`validate`). |
| 2 | It could not run: wrong arguments, or a file that cannot be read or written. |

## `cimhare inspect`

Shows what is in a model.

```
$ cimhare inspect MicroGrid/
Profile set   CGMES/RDFS
Files         14
  MicroGrid/20171002T0930Z_1D_BE_SSH_2.xml  SSH  version 2  2017-10-02T09:30:00Z   70 objects
  MicroGrid/20171002T0930Z_BE_EQ_2.xml      EQ   version 2  2017-10-02T09:30:00Z  256 objects
  …
Objects       1,192   (0 unresolved, 0 values on which files disagree)
Classes
  DiagramObjectPoint                       346
  …
Warnings      2
  MicroGrid/20171002T0930Z_1D_ENTSO-E_SV_2.xml:3: identifiers with an underscore after urn:uuid:, such as …
```

The time of each file is the scenario time. Objects count for their most specific class. With the options below,
the warnings go to standard error. They exclude each other.

| Option | Meaning |
| --- | --- |
| `--header` | Only the headers. Fast, as it does not read the objects. Needs no profiles and also works for difference models. |
| `--object ID` | One object: its values by file, its associations, and what refers to it. |
| `--class NAME` | The objects of a class, one per line: identifier and name. With `--columns "name,r,BaseVoltage/nominalVoltage"`, a table as CSV, with the identifier in the column `object`. |
| `--unresolved` | Objects that are referred to but missing, with how many refer to each. |
| `--conflicts` | Values on which files disagree, with the value in each file. |

## `cimhare query`

Runs a SPARQL query, `SELECT` or `ASK`.

```
$ cimhare query MicroGrid/ -e 'SELECT ?name ?r { ?l cim:ACLineSegment.r ?r ; cim:IdentifiedObject.name ?name } LIMIT 2'
  name           r
  BE-Line_6  5.203
  BE-Line_1    2.2
2 rows
```

The prefixes of the profiles are declared, and `rdf`, `rdfs`, `xsd`, `md`, `dcat` and `dct`. Parts of the query that
probably do not mean what they should are listed on standard error. An `ASK` prints `true` or `false`; the exit code is 0
for both.

| Option | Meaning |
| --- | --- |
| `--query FILE` | The file with the query; `-` for standard input. |
| `--expression SPARQL` | The query itself. |
| `--csv` | Print rows as CSV, with the names in the first line. |
| `--text` | See all values as text, for queries written for stores that do not know the profiles. |
| `--graphs-of-files` | `GRAPH ?g { … }` takes one file, by its name as an IRI (`file:EQ.xml`), not one model by its id. |
| `--timeout SECONDS` | Give up after this time, with exit code 2. |

## `cimhare validate`

Checks a model with SHACL shapes, such as those that ENTSO-E publishes with its profiles.

```
$ cimhare validate MicroGrid/ --shapes CGMES/SHACL --examples 1
Violation: C:456:SSH:NA:singleActivePowerSlack (1)
  Either there is no highest value among GeneratingUnit.normalPF or there are multiple maximum values which are the same.
  in 61970-456_SteadyStateHypothesis-AP-Con-Complex-NotSolvedMAS-SHACL.ttl
  http://iec.ch/TC57/CIM100#AllGeneratingUnit  rdf:type   must not be a solution of the query of the shape

Violation: IdentifiedObject.mRID-cardinality (27)
  Missing required property (attribute).
  in 61970-600-2_SteadyStateHypothesis-AP-Con-Simple-SHACL.ttl
  BusbarSection urn:uuid:5caf27ed-d2f8-458a-834a-6b3193a982e6  IdentifiedObject.mRID  at least 1 needed, has 0  20210325T1530Z_1D_BE_SSH_001.xml
  … and 26 more
…

Not checked:
  1  sh:length is not a constraint of SHACL

35 results; 59 of 74 shape files are for these files
```

Each shape file runs on what it is for: those of a profile on each file with that profile, those across profiles on the
files of each operator, and on the merged model.

`--report FILE` also writes the report in the format of the standard, `sh:ValidationReport` in Turtle, into a new file.

Exit code 1 if there is a result that is worse than a warning. What could not be checked does not change the exit code.

| Option | Meaning |
| --- | --- |
| `--shapes PATH` | SHACL files in Turtle, or directories and zips with them. Can be repeated. |
| `--scope instance` | Run all shapes on each file alone, whatever they are for. |
| `--scope together` | Run all shapes on all files as one model. |
| `--severity warning` | Leave out shapes that are only for information. With `violation`, also those for warnings. |
| `--limit N` | Stop each shape after that many results. Those with more are listed as not checked. |
| `--timeout SECONDS` | Longest time for each query in a shape, for all objects together. One that takes longer is listed as not checked. |
| `--examples N` | Objects to list for each shape. Default: 3. |

## `cimhare roundtrip`

Checks that cimhare can read a model and write it back without loss. It writes each
file in memory, reads it again and compares it. By default it does so for 4 files at a time. With more
`--threads` it is faster, but needs more memory; with one, it needs the least.

```
$ cimhare roundtrip MicroGrid/
14 files, 8,223 statements: the same after writing and reading again
```

Everything counts: the headers, undeclared properties and invalid values too. Only the order does not. What
reading repaired with a warning stays repaired, and is no difference.

Exit code 1 if something differs; the first differences are listed.

| Option | Meaning |
| --- | --- |
| `--out PATH` | Keep the written files: a directory, or a zip if it ends in `.zip`. Never overwrites. |
| `--canonical` | Write in canonical style: the same bytes for the same content. With `--out`, this is the way to normalize files before comparing them with `diff`. |

This checks cimhare with itself. The test suite also compares with an independent RDF parser.

## `cimhare profiles`

Shows what was imported from the RDFS files, and their quirks. `--json` gives the full description of all
classes and properties.

```
$ cimhare profiles --profiles CGMES/RDFS
CGMES/RDFS: 401 classes, 3,157 attributes, 191 associations, 48 enumerations
  DL  DiagramLayoutProfile  -
  EQ  EquipmentProfile      -
  …
```

The columns are the keyword, the title and the version, if the RDFS files give them.

## `cimhare codegen`

Generates typed classes for one profile set, in Python and Java. The profiles are copied into the package, so it
reads models without them.

```
$ cimhare --profiles CGMES-3.0/RDFS codegen --name cgmes3 --lang python,java \
      --java-package com.example.cgmes3 --out generated/
python: 438 classes, 51 enumerations in generated/python/cgmes3
java: 438 classes, 51 enumerations in generated/java
```

| Option | Meaning |
| --- | --- |
| `--name NAME` | Name of the package; also the name of the Python package directory |
| `--lang LIST` | `python`, `java`, or both separated by a comma. Default: `python` |
| `--out DIR` | Output directory: `DIR/python/NAME`, and a Maven layout in `DIR/java` |
| `--java-package PACKAGE` | Root package of the Java code; required for Java |
| `--no-docs` | Leave out the text of the RDFS files |
| `--no-profiles` | Leave out the profiles; reading then needs them given |
| `--shapes PATH` | SHACL shapes to put into the package, so that `validate` needs none given; join several with `+` |

## JSON

Lists in text output stop after 20 warnings, differences or referrers; JSON has all. The fields are:

| Command | Fields |
| --- | --- |
| `inspect` | `profile_set`, `files` (`name`, `profiles`, `header`, `objects`), `objects`, `unresolved`, `conflicts`, `classes` (`name`, `iri`, `objects`), `warnings` (`kind`, `file`, `line`, `message`, `count`) |
| `inspect --header` | `files` (`name`, `header`) |
| `inspect --object` | `object`, `class`, `files` (`name`, `values`), `referrers` (`property`, `object`, `class`) |
| `inspect --class` | `class`, `objects` (`object`, and each column under its path) |
| `inspect --unresolved` | `objects` (`object`, `referrers`, `properties`) |
| `inspect --conflicts` | `conflicts` (`object`, `class`, `property`, `values` (`file`, `value`)) |
| `query` | `columns`, `rows` (one list per row, `null` for no value) and `warnings`; for an `ASK`, `answer` and `warnings` |
| `validate` | `conforms` (no results of the severities asked for, and nothing in `not_run`), `results` (`severity`, `shape`, `shape_file`, `name`, `message`, `constraint`, `expected`, `object`, `class`, `property`, `value`, `file`), `runs` (`shape_file`, `scope`, `files`, `results`), `not_run` (`shape_file`, `shape`, `file`, `reason`) |
| `roundtrip` | `files`, `statements`, `differences` (`file`, `object`, `lost`, `added`) |
| `profiles` | `profile_sets` (`name`, `diagnostics`, `description`) |

A value is a number, text or `true`/`false`. These are objects: a reference `{"object", "class"}`, text with a
language `{"text", "language"}`, invalid text `{"invalid"}`, and a compound with its parts. Several values
form a list.
