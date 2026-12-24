<p align="center"><img src="assets/brand/logo/cimhare-logo.svg" alt="cimhare" width="240"></p>

<p align="center">
  <a href="https://github.com/jeandemanged/cimhare/actions/workflows/ci.yml"><img src="https://github.com/jeandemanged/cimhare/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI"></a>
  <a href="https://github.com/jeandemanged/cimhare/releases"><img src="https://img.shields.io/github/v/release/jeandemanged/cimhare?sort=semver&amp;color=EA6B1F" alt="Release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-blue" alt="Licence: Apache-2.0"></a>
</p>
<p align="center">
  <img src="https://img.shields.io/badge/Rust-1.88%2B-17364F?logo=rust" alt="Rust 1.88+">
  <img src="https://img.shields.io/badge/Python-3.11%2B-17364F?logo=python&amp;logoColor=white" alt="Python 3.11+">
  <img src="https://img.shields.io/badge/Java-25%2B-17364F?logo=openjdk&amp;logoColor=white" alt="Java 25+">
  <img src="https://img.shields.io/badge/platforms-Linux%20%7C%20Windows%20%7C%20macOS-EA6B1F" alt="Linux, Windows, macOS">
  <img src="https://img.shields.io/badge/CGMES-2.4.15%20%7C%203.0-EA6B1F" alt="CGMES 2.4.15 and 3.0">
  <img src="https://img.shields.io/badge/NC-2.5-EA6B1F" alt="NC 2.5">
</p>

<table align="center">
  <tr><th rowspan="2">Package</th><th colspan="2">Released</th><th colspan="2"><a href="#development-builds">Development</a></th></tr>
  <tr><th>Python</th><th>Java</th><th>Python</th><th>Java</th></tr>
  <tr>
    <th align="left" nowrap><code>cimhare</code></th>
    <td><a href="https://pypi.org/project/cimhare/"><img src="https://img.shields.io/pypi/v/cimhare?color=17364F&amp;label=PyPI" alt="cimhare on PyPI"></a></td>
    <td><a href="https://central.sonatype.com/artifact/io.github.jeandemanged/cimhare"><img src="https://img.shields.io/maven-central/v/io.github.jeandemanged/cimhare?color=17364F&amp;label=Maven%20Central" alt="cimhare on Maven Central"></a></td>
    <td><a href="https://test.pypi.org/project/cimhare/"><img src="https://img.shields.io/pypi/v/cimhare?pypiBaseUrl=https%3A%2F%2Ftest.pypi.org&amp;color=EA6B1F&amp;label=TestPyPI" alt="cimhare on TestPyPI"></a></td>
    <td><a href="https://central.sonatype.com/repository/maven-snapshots/io/github/jeandemanged/cimhare/"><img src="https://img.shields.io/maven-metadata/v?metadataUrl=https%3A%2F%2Fcentral.sonatype.com%2Frepository%2Fmaven-snapshots%2Fio%2Fgithub%2Fjeandemanged%2Fcimhare%2Fmaven-metadata.xml&amp;color=EA6B1F&amp;label=Snapshots" alt="cimhare in the Maven Central snapshots"></a></td>
  </tr>
  <tr>
    <th align="left" nowrap><code>cimhare-entsoe</code></th>
    <td><a href="https://pypi.org/project/cimhare-entsoe/"><img src="https://img.shields.io/pypi/v/cimhare-entsoe?color=17364F&amp;label=PyPI" alt="cimhare-entsoe on PyPI"></a></td>
    <td><a href="https://central.sonatype.com/artifact/io.github.jeandemanged/cimhare-entsoe"><img src="https://img.shields.io/maven-central/v/io.github.jeandemanged/cimhare-entsoe?color=17364F&amp;label=Maven%20Central" alt="cimhare-entsoe on Maven Central"></a></td>
    <td><a href="https://test.pypi.org/project/cimhare-entsoe/"><img src="https://img.shields.io/pypi/v/cimhare-entsoe?pypiBaseUrl=https%3A%2F%2Ftest.pypi.org&amp;color=EA6B1F&amp;label=TestPyPI" alt="cimhare-entsoe on TestPyPI"></a></td>
    <td><a href="https://central.sonatype.com/repository/maven-snapshots/io/github/jeandemanged/cimhare-entsoe/"><img src="https://img.shields.io/maven-metadata/v?metadataUrl=https%3A%2F%2Fcentral.sonatype.com%2Frepository%2Fmaven-snapshots%2Fio%2Fgithub%2Fjeandemanged%2Fcimhare-entsoe%2Fmaven-metadata.xml&amp;color=EA6B1F&amp;label=Snapshots" alt="cimhare-entsoe in the Maven Central snapshots"></a></td>
  </tr>
</table>

Read, edit and write IEC CIM models: CGMES 2.4.15 and 3.0, the ENTSO-E Network Codes profiles (NC), and any
other profile published as RDFS. One engine written in Rust, with Python, Java and C interfaces.

> **Beta.** The API, the C ABI and the binary format can still change between 0.x versions.

## Why cimhare

- **Any profile, no hard-coded CIM.** Many CIM libraries ship classes written or generated for one CIM
  version and must be rebuilt for the next. cimhare reads the profiles themselves (RDFS, and PROF when
  published) at run time: CGMES 2.4.15, CGMES 3.0, NC and your own extensions are handled by the same code,
  side by side in one process, and every value and link is checked against them.
- **Built for grid-size models.** Data sits in a compact columnar store, not in a general RDF graph or one
  object per triple: whole models load in parallel, use little memory, and give columns of a class to
  NumPy or Arrow without walking objects.
- **Faithful.** Unknown content, invalid values and the prefixes and identifier style of files are kept: a
  file read and written again has the same content. Every published ENTSO-E conformity model is checked, triple
  by triple, against a plain RDF parser after reading and after writing in each format.
- **Model exchange built in.** Files keep their identity: writing renews the headers of changed files only
  (`Supersedes`, `DependentOn`, version), reports references that no file resolves, and points out the files
  left stale. NC and DCAT headers are understood as well as `md:FullModel`.
- **Editing you can trust.** Edits are transactions, checked against the profiles; deletions show their
  cascade before they happen; a journal gives history with messages, net changes, undo and redo, and change
  listeners.
- **One engine, several languages.** Python, Java and C share the same Rust core and the same API, so
  results do not depend on the language. Typed classes are generated for any profile set, with absent values
  that cost no allocation in Java.

## Features

- **Profiles as data.** cimhare knows no CIM class by heart: it imports the RDFS files of the profiles (and
  their PROF descriptions, when there are some) and builds its model from them. CGMES, NC or your own
  profiles all work the same way.
- **Fast, compact reading.** Files, zips (also nested) and directories are read in parallel into a columnar
  store: the CGMES 3.0 RealGrid test model, 120 MB of CIM/XML, loads in about 0.4 s and under 70 MB.
  Mistakes in files are repaired and reported as warnings, or refused in strict mode.
- **Navigation both ways.** Follow associations from either end, by object or for a whole set at once.
- **Columns.** Any attribute or path of a class as NumPy arrays, or as an Arrow table for pandas, Polars,
  DuckDB and the like.
- **Editing.** Set values and links, create and delete objects (with a dry run showing the cascade), add new
  files such as an SSH without its EQ. Every edit is checked against the profiles.
- **Journal.** Checkpoints, history with commit messages, net changes since a checkpoint, undo and redo,
  and listeners notified of every commit.
- **Writing.** One file per instance, by profile or by file, with new headers for the files that changed
  (`Supersedes`, `DependentOn`, version) and a check that every reference can be resolved. Files
  look like their sources, or have a canonical form.
- **Formats.** CIM/XML, Turtle, N-Triples and TriG; `md:FullModel` and DCAT headers; a binary format of
  cimhare, about ten times faster than CIM/XML, for caching.
- **Difference models.** Read them with the models they change, or write them: for your edits since a checkpoint, or
  from one dataset to another.
- **Typed classes.** Generated per profile set: `line.r`, `line.has_r()`, `line.set_r(0.1)`, `ds.ac_line_segments()` in Python,
  `line.r()`, `line.hasR()`, `ds.acLineSegments()` in Java. One ready-made package for CGMES 2.4.15,
  CGMES 3.0 and NC 2.5.

## Install

| Language | Core | Typed classes |
| --- | --- | --- |
| Python 3.11+ | `cimhare` | `cimhare-entsoe` |
| Java 25+ | `io.github.jeandemanged:cimhare` | `io.github.jeandemanged:cimhare-entsoe` |
| C, command line | archives of the [GitHub releases](https://github.com/jeandemanged/cimhare/releases) | |

The Python wheels and the Java jar include the compiled library for Linux (x86_64, aarch64), Windows
(x86_64) and macOS (Apple silicon). `cimhare-entsoe` has the classes and profiles of CGMES 2.4.15, CGMES 3.0
and NC 2.5, and brings the core with it.

### Stable releases

Releases (`X.Y.Z`) are on PyPI and Maven Central, with nothing to configure.

```sh
pip install cimhare-entsoe            # or cimhare alone, for the core
pip install "cimhare[arrow]"          # with pyarrow, for the Arrow export
```

```xml
<dependency>
  <groupId>io.github.jeandemanged</groupId>
  <artifactId>cimhare-entsoe</artifactId>
  <version>X.Y.Z</version>
</dependency>
```

### Development builds

Development builds of the next version are published from time to time, to try changes before a release.
They can change or break at any time.

**Python**, on TestPyPI, as `X.Y.Z.devN`. The other dependencies (numpy, pyarrow) come from PyPI. The
`.dev0` in the version asks for development builds of cimhare only, so they are not taken for the
dependencies too (as `--pre` would):

```sh
pip install --index-url https://test.pypi.org/simple/ --extra-index-url https://pypi.org/simple/ "cimhare-entsoe>=0.0.0.dev0"
```

With uv:

```sh
uv pip install --index https://test.pypi.org/simple/ --index-strategy unsafe-best-match "cimhare-entsoe>=0.0.0.dev0"
```

Give a version instead to pin one build: `"cimhare-entsoe==0.1.0.dev4"`.

**Java**, on the Maven Central snapshots, as `X.Y.Z-SNAPSHOT`. Add the repository to the project's
`pom.xml`, or to a profile of `~/.m2/settings.xml` for every project:

```xml
<repositories>
  <repository>
    <id>central-snapshots</id>
    <url>https://central.sonatype.com/repository/maven-snapshots/</url>
    <releases><enabled>false</enabled></releases>
    <snapshots><enabled>true</enabled></snapshots>
  </repository>
</repositories>

<dependency>
  <groupId>io.github.jeandemanged</groupId>
  <artifactId>cimhare-entsoe</artifactId>
  <version>X.Y.Z-SNAPSHOT</version>
</dependency>
```

Gradle: `maven { url = uri("https://central.sonatype.com/repository/maven-snapshots/") }` in `repositories`.
Snapshots are kept about 90 days.

## Python

```python
from cimhare_entsoe import cgmes3

ds = cgmes3.read("MicroGrid.zip")          # the CGMES 3.0 profiles come with the package
for line in ds.ac_line_segments():
    print(line.name, line.r, [t.connectivity_node for t in line.terminals])

with ds.edit("New impedance"):
    ds.ac_line_segment("17086487-56ba-4979-b8de-064025a6b4da").set_r(2.5)

report = ds.write("out/", profiles=["EQ"])  # the edited EQ, with a new header
```

## Java

```java
import io.github.jeandemanged.cimhare.cgmes3.*;

try (var ds = Cgmes3Dataset.read(Path.of("MicroGrid.zip"))) {
    for (ACLineSegment line : ds.acLineSegments())
        if (line.hasR()) System.out.println(line.name() + " " + line.r());
}
```

Run with `--enable-native-access=ALL-UNNAMED`.

## Documentation

- **[cimhare.readthedocs.io](https://cimhare.readthedocs.io):** a tutorial in Python and Java, how-to pages, and the
  reference of both APIs.
- [C API](docs/c.md) and [command line](docs/cli.md)
- [Development guide](docs/development.md): building, testing, test data, releasing.
- [Changelog](CHANGELOG.md)

## Future plans

In rough order; nothing here is promised for a date.

- **Merging:** assemble individual grid models with their boundary into a common grid model, with a conflict report;
  `cimhare merge`, and `cimhare diff` for the difference models that the library already writes.
- **More languages:** a Julia binding, and typed classes for Julia, C++ and Rust.
- **Conversion between profile versions:** compare profile sets, a mapping format and engine, and a curated
  CGMES 2.4.15 to 3.0 conversion; `cimhare convert`.
- **Validation:** the SHACL constraints that ENTSO-E publishes with its profiles (found through PROF), checked
  directly on the dataset; `cimhare validate`.
- **Possibly later:** JSON-LD, if CIM data starts being exchanged in it, and packages on crates.io.

## Licence

Copyright 2026 Damien Jeandemange. Apache License 2.0 (see [LICENSE](LICENSE) and [NOTICE](NOTICE)).
`cimhare-entsoe` also contains the ENTSO-E profiles, under the Apache License 2.0, © ENTSO-E. The ENTSO-E test data
that the tests use is fetched, not part of this repository.

cimhare is not made or endorsed by ENTSO-E.
